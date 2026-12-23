//! One request, answered as Live answers: the model writes the whole way to
//! what the user wants, and sees the screen again only where it has to.

use freefall_kernel::Conversation;
use freefall_kernel::online::Online;
use freefall_text::tongue::Tongue;
use tokio::sync::SetOnce;
use tokio::sync::mpsc::unbounded_channel;

use crate::finder::Finder;
use crate::mind::{Answer, Mind};
use crate::targets::Targets;
use crate::tools::Tools;

pub struct Errand {
    /// It was told the [`crate::instructions`].
    pub model: Box<dyn Conversation>,
    pub finder: Finder,
    /// Whether the model can be reached.
    pub online: Online,
    /// Replies that it may write.
    pub steps: usize,
}

impl Errand {
    /// Dropping it stops what runs. `about`: what the model should know,
    /// before what the user asks.
    pub async fn run(self, mut about: Vec<String>, asked: &str) -> Answer {
        let (desk, eyes) = (self.finder.desk.clone(), self.finder.eyes.clone());
        // Nobody waits for a task that it hands over.
        let tools = Tools::new(desk, Targets::new(self.finder), unbounded_channel().0);
        let mut mind = Mind::new(self.model, tools, eyes, self.online, self.steps);
        mind.tongue = Tongue::of(asked);
        about.push(format!("[the user asks] {asked}"));
        mind.history.tell(about.join("\n\n"));
        let answer = mind.answer(Some(asked), true, &SetOnce::new_with(Some(()))).await;
        // Whoever goes on with it has a list of their own.
        mind.tools.end_plan();
        answer
    }
}

#[cfg(test)]
mod tests {
    use freefall_kernel::testing::ScriptedModel;

    use super::*;
    use crate::testing::{World, button};

    #[tokio::test(start_paused = true)]
    async fn goes_the_whole_way_in_one_reply() {
        let world = World::new();
        world
            .desk
            .shows([button("Appearance", 20, 40), button("Dark", 200, 40)]);
        let model = ScriptedModel::new(["click @\"Appearance|Apariencia\"\nclick @\"Dark|Oscuro\"\nDONE Listo."]);
        let errand = Errand {
            model: Box::new(model.clone()),
            finder: world.finder(),
            online: world.online.clone(),
            steps: 8,
        };
        let ended = errand
            .run(vec!["The user speaks Spanish.".into()], "ponlo oscuro")
            .await;
        assert!(matches!(ended, Answer::Given(words) if words == "Listo."));
        assert_eq!(*world.desk.lines.borrow(), ["click 40 50", "click 220 50"]);
        assert_eq!((model.turns(), model.sent.borrow()[0].images), (1, 1));
        let told = model.prompt(0);
        assert!(told.starts_with("The user speaks Spanish.\n\n[the user asks] ponlo oscuro\n\n[A screenshot"));
    }
}
