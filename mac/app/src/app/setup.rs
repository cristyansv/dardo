//! What the user changes: settings, permissions, keys, models, notes.

use std::sync::Arc;
use std::time::Duration;

use freefall_data::{Lack, Notes, NotesError};
use freefall_kernel::Job;
use freefall_kernel::job::off_thread;
use freefall_voice::{Access, Permission};
use futures_util::StreamExt;
use futures_util::stream::{once, poll_fn, unfold};
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::sleep;

use super::{App, Errand, choices, memory_file, permission, settings_file, tasks_file, then};
use crate::memory::Memory;
use crate::notice::Notice;
use crate::settings::Settings;
use crate::view::{Download, NewKey};

/// How long the user may take in the settings of macOS, in seconds.
const PATIENCE: u32 = 120;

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

    pub(super) fn look_at_permissions(&mut self) {
        let mac = &self.ports.mac;
        let lacks = |lack: &Lack| mac.access(permission(*lack)) != Access::Allowed;
        self.view.lacks = Lack::ALL.into_iter().filter(lacks).collect();
        self.deaf &= self.view.lacks.contains(&Lack::Microphone);
    }

    /// macOS does not say when the user has done it.
    pub(super) fn allow(&mut self, permission: Permission) {
        self.ports.mac.allow(permission);
        let looks = unfold(PATIENCE, |left| async move {
            sleep(Duration::from_secs(1)).await;
            (left > 0).then(|| (then(App::look_at_permissions), left - 1))
        });
        self.errands.start(Errand::Permissions, looks);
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

    pub(super) fn note(&mut self, change: impl FnOnce(&Notes) -> Result<(), NotesError>) {
        let Some(thinker) = &self.thinker else { return };
        let done = change(&Notes::in_folder(&thinker.config.data_dir));
        self.view.note_problem = done.err().map(|why| why.to_string());
        self.read_notes();
    }

    pub(super) fn read_notes(&mut self) {
        let Some(thinker) = &self.thinker else { return };
        match Notes::in_folder(&thinker.config.data_dir).all() {
            Ok(notes) => self.view.notes = notes,
            Err(why) => self.view.note_problem = Some(why.to_string()),
        }
    }

    pub(super) fn remember(&mut self, task: &str) {
        if self.view.settings.memory {
            self.memory.remember(task);
            self.save_memory();
        }
    }

    pub(super) fn forget_memory(&mut self) {
        self.memory = Memory::default();
        self.save_memory();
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

    pub(super) fn forget_tasks(&mut self) {
        self.tasks.forget();
        self.save_tasks();
    }

    pub(super) fn save_tasks(&mut self) {
        self.saved("the list of tasks", self.tasks.save(&tasks_file(&self.ports.places)));
    }
}
