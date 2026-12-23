//! What the user changes: the settings, and what is kept of them.

use std::sync::Arc;

use freefall_data::{Notes, Record};
use freefall_kernel::job::off_thread;
use freefall_kernel::private::{self, reason};
use futures_util::stream::once;

use super::{App, Errand, choices, memory_file, settings_file, tasks_file, then};
use crate::memory::Memory;
use crate::notice::Notice;
use crate::orders::Orders;
use crate::settings::Settings;

impl App {
    pub(super) fn change(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.view.settings.clone();
        let settings = Arc::make_mut(&mut self.view.settings);
        change(settings);
        settings.tidy();
        if self.view.settings == before {
            return;
        }
        self.saved(
            "your settings",
            self.view.settings.save(&settings_file(&self.ports.places)),
        );
        self.show_as_chosen();
        let settings = self.view.settings.clone();
        if let Some(open) = &self.open {
            open.tolerate(settings.tolerance);
        }
        if settings.memory != before.memory {
            self.tell_memory();
        }
        if settings.record != before.record {
            // With the record goes what came from it.
            if !settings.record {
                self.forget_orders();
            }
            self.tell_record();
        }
        if settings.speaks != before.speaks {
            self.end_live();
        }
        if settings.microphone != before.microphone {
            self.microphone.take_if(|microphone| microphone.is_live());
        }
    }

    pub(super) fn show_as_chosen(&mut self) {
        self.show.stage.choose(choices(&self.view.settings));
        self.show.stage.mute(!self.view.settings.live);
    }

    /// Which of them work now.
    pub(super) fn look_at_models(&mut self) {
        self.view.speech = self.ports.brains.speech_models();
        let Some(thinker) = &self.thinker else { return };
        let providers = self.ports.brains.providers(thinker.config.clone());
        let news = async move {
            let providers = providers.await;
            then(move |app| app.view.providers = providers)
        };
        self.errands.start(Errand::Providers, once(news));
    }

    /// Without them where they cannot be read, as a task goes on.
    pub(super) fn read_notes(&mut self) {
        let notes = self.notes().and_then(|notes| notes.all().ok());
        self.view.notes = notes.unwrap_or_default();
    }

    /// `None`: nobody knows yet where they are.
    fn notes(&self) -> Option<Notes> {
        let thinker = self.thinker.as_ref()?;
        Some(Notes::in_folder(&thinker.config.data_dir))
    }

    /// What they asked for before the app began, when they want a record of it.
    /// It may be long. Without them where it cannot be read.
    pub(super) fn read_orders(&mut self) {
        let Some(thinker) = self.thinker.as_ref().filter(|_| self.view.settings.record) else {
            return;
        };
        let folder = thinker.config.data_dir.clone();
        let kept = async move {
            let kept = off_thread(move || Orders::of(&Record::in_folder(&folder))).await;
            then(move |app| {
                app.orders.join(kept.unwrap_or_default());
                app.hears_of_before();
            })
        };
        self.errands.start(Errand::Orders, once(kept));
    }

    /// They go on in the language that they asked for most of the last ones in.
    fn hears_of_before(&mut self) {
        let orders = self.orders.all();
        let said: Vec<&str> = orders.iter().take(20).map(|order| &*order.said).collect();
        self.tongue.hears(&said.join(" "));
    }

    /// Those too that are on their way from the record.
    fn forget_orders(&mut self) {
        self.errands.cancel(&Errand::Orders);
        self.orders = Orders::default();
    }

    /// Also when no session is there that could do it.
    fn delete_record(&self) -> Result<(), String> {
        let Some(thinker) = &self.thinker else { return Ok(()) };
        let deleted = Record::in_folder(&thinker.config.data_dir).delete();
        deleted.map_err(|why| format!("cannot delete the record: {}", reason(&why)))
    }

    pub(super) fn tell_record(&mut self) {
        let on = self.view.settings.record;
        if let Some(open) = &self.open {
            open.session.record(on);
        }
        if !on && let Err(why) = self.delete_record() {
            self.notify(&Notice::new("Could not delete the record", format!("Freefall {why}.")));
        }
    }

    /// An older version of the app kept them in a file.
    fn delete_old_tasks(&mut self) -> Result<(), String> {
        let deleted = private::delete(&tasks_file(&self.ports.places));
        self.view.has_old_tasks = deleted.is_err();
        deleted.map_err(|why| format!("cannot delete the old list of tasks: {}", reason(&why)))
    }

    pub(super) fn forget(&mut self) {
        self.forget_orders();
        self.memory = Memory::default();
        self.save_memory();
        self.delete_recordings();
        let notes = self.notes().map_or(Ok(()), |notes| notes.clear());
        let diary = self.ports.diary.delete();
        let diary = diary.map_err(|why| format!("cannot delete the diary: {}", reason(&why)));
        let (record, tasks) = (self.delete_record(), self.delete_old_tasks());
        let notes = notes.map_err(|why| why.to_string());
        if let Err(why) = notes.and(diary).and(record).and(tasks) {
            let why = format!("Freefall {why}.");
            self.notify(&Notice::new("Could not delete all", why));
        }
        self.read_notes();
    }

    pub(super) fn remember(&mut self, task: &str) {
        if self.view.settings.memory {
            self.memory.remember(task);
            self.save_memory();
        }
    }

    fn save_memory(&mut self) {
        self.saved("what it remembers", self.memory.save(&memory_file(&self.ports.places)));
        self.tell_memory();
    }

    pub(super) fn tell_memory(&mut self) {
        self.view.memory = self.memory.lines();
        let known = match self.view.settings.memory {
            true => self.memory.context(),
            false => String::new(),
        };
        if let Some(open) = &self.open {
            open.session.remember(known);
        }
    }
}
