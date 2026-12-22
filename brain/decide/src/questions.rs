//! Questions as an object by their names, the way Gemini and TypeSafe take
//! them: the other side of [`Shape::ByName`](crate::answers::Shape).

use freefall_kernel::decider::{Kind, Question};
use serde::{Serialize, Serializer};

use crate::answers::option_ids;

/// `own`: how an option that is its own id is described.
pub fn by_name<'a>(questions: &'a [Question], own: fn(&'a str) -> &'a str) -> InOrder<&'a str, Item<'a>> {
    let item = |question: &'a Question| {
        let (r#type, criteria) = match &question.kind {
            Kind::Predicate => ("noul", None),
            Kind::Choice(options) => {
                let described = option_ids(options).into_iter().zip(options).map(|(id, option)| {
                    let description = if id == *option { own(option) } else { option };
                    (id, description)
                });
                ("choice", Some(Criteria::Options(InOrder(described.collect()))))
            }
            Kind::Score { levels } => ("score", Some(Criteria::Levels(level_names(*levels).collect()))),
        };
        let item = Item {
            r#type,
            instructions: &question.instructions,
            criteria,
        };
        (&*question.name, item)
    };
    InOrder(questions.iter().map(item).collect())
}

#[derive(Serialize)]
pub struct Item<'a> {
    r#type: &'static str,
    instructions: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    criteria: Option<Criteria<'a>>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Criteria<'a> {
    Options(InOrder<String, &'a str>),
    Levels(Vec<String>),
}

/// What each level of a score is called, from 0 up.
pub fn level_names(levels: u32) -> impl Iterator<Item = String> {
    (0..levels).map(move |level| format!("Level {level} on a scale from 0 to {}", levels - 1))
}

/// An object whose entries keep their order: sorted, a numbered option "10."
/// would come before "2.".
pub struct InOrder<K, V>(pub Vec<(K, V)>);

impl<K: Serialize, V: Serialize> Serialize for InOrder<K, V> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(self.0.iter().map(|(key, value)| (key, value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{choice, predicate, score};

    #[test]
    fn writes_each_kind_in_order() {
        let questions = [
            score("risk", 2),
            choice("target", &["2. Save", "10. Send", " padded "]),
            predicate("done"),
        ];
        let written = |own| serde_json::to_string(&by_name(&questions, own)).unwrap();
        let expected = concat!(
            r#"{"risk":{"type":"score","instructions":"Which one?","criteria":"#,
            r#"["Level 0 on a scale from 0 to 1","Level 1 on a scale from 0 to 1"]},"#,
            r#""target":{"type":"choice","instructions":"Which one?","criteria":"#,
            r#"{"2. Save":"2. Save","10. Send":"10. Send","option 3":" padded "}},"#,
            r#""done":{"type":"noul","instructions":"Which one?"}}"#
        );
        assert_eq!(written(|option| option), expected);
        let undescribed = expected
            .replace(r#":"2. Save""#, r#":"""#)
            .replace(r#":"10. Send""#, r#":"""#);
        assert_eq!(written(|_| ""), undescribed);
    }
}
