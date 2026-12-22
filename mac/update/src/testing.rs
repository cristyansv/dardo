//! Newer versions without GitHub: a test says what there is.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use futures_util::stream::{LocalBoxStream, unfold};
use futures_util::{FutureExt, StreamExt};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::sleep;

use crate::release::{REPOSITORY, Release};
use crate::version::Version;
use crate::{Update, Updates};

#[derive(Default)]
pub struct FakeUpdates {
    /// The version that has just taken the place of another.
    pub arrived: Cell<Option<Version>>,
    listens: RefCell<Option<UnboundedSender<Update>>>,
    /// The newer one can take the place of this one.
    pub is_here: Cell<bool>,
    /// How many times somebody wanted that.
    pub installs: Cell<usize>,
    /// How many times it had to look at once.
    pub looks: Cell<usize>,
}

/// One of this app.
pub fn release(version: &str) -> Release {
    let page = format!("{REPOSITORY}/releases/tag/v{version}");
    Release {
        version: Version::read(version).expect("a version"),
        page: page.parse().expect("an address"),
    }
}

impl FakeUpdates {
    pub fn is_looking(&self) -> bool {
        let listens = self.listens.borrow();
        listens.as_ref().is_some_and(|listens| !listens.is_closed())
    }

    /// To whoever listens.
    pub fn tell(&self, update: Update) {
        if let Some(listens) = &*self.listens.borrow() {
            let _ = listens.send(update);
        }
    }
}

impl Updates for FakeUpdates {
    fn arrived(&self) -> Option<Version> {
        self.arrived.take()
    }

    fn news(&self) -> LocalBoxStream<'static, Update> {
        let (tell, told) = unbounded_channel();
        self.listens.replace(Some(tell));
        unfold(told, |mut told| async {
            told.recv().await.map(|update| (update, told))
        })
        .boxed_local()
    }

    fn look_now(&self) {
        self.looks.set(self.looks.get() + 1);
    }

    fn install(&self) -> LocalBoxFuture<'static, bool> {
        self.installs.set(self.installs.get() + 1);
        let is_here = self.is_here.get();
        // Whoever tries again and again moves the clock.
        sleep(Duration::from_millis(1)).map(move |()| is_here).boxed_local()
    }
}
