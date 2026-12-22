//! What the user changes: settings, keys, models, and what is kept of them.

use std::sync::Arc;

use freefall_data::Notes;
use freefall_kernel::Job;
use freefall_kernel::job::off_thread;
use futures_util::StreamExt;
use futures_util::stream::{once, poll_fn};
use tokio::sync::mpsc::unbounded_channel;

use super::{App, Errand, choices, memory_file, settings_file, tasks_file, then};
use crate::memory::Memory;
use crate::notice::Notice;
use crate::settings::Settings;
use crate::view::{Download, NewKey};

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
        if settings.speaks != before.speaks {
            self.end_live();
        }
        if settings.microphone != before.microphone {
            self.microphone.take_if(|microphone| microphone.is_live());
        }
    }

    pub(super) fn show_as_chosen(&mut self) {
        let settings = self.view.settings.clone();
        self.show.stage.choose(choices(&settings));
        self.show.pause(!settings.drawing);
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

    /// An empty key is none.
    pub(super) fn keep_key(&mut self, name: String, key: Option<String>) {
        let key = key.map(|key| key.trim().to_owned()).filter(|key| !key.is_empty());
        let (brains, secrets) = (self.ports.brains.clone(), self.ports.secrets.clone());
        self.view.new_key = Some(NewKey {
            name: name.clone(),
            came: None,
        });
        let news = async move {
            if let Some(key) = &key
                && let Err(why) = brains.try_key(&name, key).await
            {
                return then(move |app| app.key_came(name, None, Err(why)));
            }
            let (its_name, new) = (name.clone(), key.clone());
            let done = off_thread(move || match new {
                Some(key) => secrets.set(&its_name, &key),
                None => secrets.remove(&its_name),
            });
            let done = done.await;
            then(move |app| app.key_came(name, key, done))
        };
        self.errands.start(Errand::Key, once(news));
    }

    fn key_came(&mut self, name: String, key: Option<String>, done: Result<(), String>) {
        if done.is_ok() {
            match key {
                Some(_) => self.view.keys.insert(name.clone()),
                None => self.view.keys.remove(&name),
            };
            self.mind.key(&name, key);
        }
        self.view.new_key = Some(NewKey { name, came: Some(done) });
    }

    pub(super) fn download(&mut self, spec: String) {
        let (told, mut shares) = unbounded_channel();
        let tell = move |share| {
            let _ = told.send(share);
        };
        // What it told is heard before its end, which closes the channel.
        let download = Job::spawn(self.ports.brains.download(&spec, Box::new(tell)));
        self.view.download = Some(Download {
            spec: spec.clone(),
            share: Ok(0.0),
        });
        let shares = poll_fn(move |cx| shares.poll_recv(cx));
        let shares = shares.map(|share| {
            then(move |app| {
                if let Some(download) = &mut app.view.download {
                    download.share = Ok(share);
                }
            })
        });
        let end = async move {
            let done = download.await;
            then(move |app| app.downloaded(spec, done))
        };
        self.errands.start(Errand::Download, shares.chain(once(end)));
    }

    fn downloaded(&mut self, spec: String, done: Result<(), String>) {
        self.speech_changed(&spec);
        self.view.download = done.err().map(|why| Download { spec, share: Err(why) });
    }

    pub(super) fn cancel_download(&mut self) {
        self.errands.cancel(&Errand::Download);
        self.view.download = None;
    }

    pub(super) fn delete(&mut self, spec: &str) {
        if let Err(why) = self.ports.brains.delete(spec) {
            let notice = Notice::new(
                "Could not delete it",
                format!("Freefall could not delete {spec}: {why}."),
            );
            self.notify(&notice);
        }
        self.speech_changed(spec);
    }

    fn speech_changed(&mut self, spec: &str) {
        self.view.speech = self.ports.brains.speech_models();
        let config = self.thinker.as_ref().map(|thinker| &thinker.config);
        self.is_stale |= config.is_some_and(|config| config.stt == spec || config.local_stt == spec);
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

    /// Only what still goes on stays.
    pub(super) fn forget(&mut self) {
        self.tasks.forget();
        self.save_tasks();
        self.memory = Memory::default();
        self.save_memory();
        if let Some(Err(why)) = self.notes().map(|notes| notes.clear()) {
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

    pub(super) fn save_tasks(&mut self) {
        self.saved("the list of tasks", self.tasks.save(&tasks_file(&self.ports.places)));
    }
}
