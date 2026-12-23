//! Whether this Mac has a way to the internet. macOS says it by itself each
//! time that something changes: nobody there is asked, and nobody looks again.

use std::ptr::NonNull;

use block2::{Block, RcBlock};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;

/// Of a network that leads nowhere, or of none. One that macOS only has to
/// wake up is a way.
const UNSATISFIED: u32 = 2;

/// macOS tells of it for as long as somebody holds this.
pub struct Internet(Retained<AnyObject>);

impl Internet {
    /// `tell` hears whether there is a way: at once, and then each time that
    /// something changes about it, on a thread of its own.
    pub fn watch(tell: impl Fn(bool) + Send + 'static) -> Internet {
        let told = RcBlock::new(move |path: NonNull<AnyObject>| {
            // SAFETY: the monitor lends it for this call.
            tell(unsafe { nw_path_get_status(path.as_ref()) } != UNSATISFIED);
        });
        // SAFETY: it is documented that the caller releases it.
        let monitor = unsafe { Retained::from_raw(nw_path_monitor_create()) };
        let monitor = monitor.expect("it fails only for what it is given");
        let queue = DispatchQueue::new("freefall.internet", None);
        // SAFETY: it holds the queue and the block until it is cancelled, and
        // calls the block there, once at a time.
        unsafe {
            nw_path_monitor_set_queue(&monitor, &queue);
            nw_path_monitor_set_update_handler(&monitor, &told);
            nw_path_monitor_start(&monitor);
        }
        Internet(monitor)
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        // SAFETY: it has been running since it was made.
        unsafe { nw_path_monitor_cancel(&self.0) };
    }
}

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut AnyObject;
    fn nw_path_monitor_set_queue(monitor: &AnyObject, queue: &DispatchQueue);
    fn nw_path_monitor_set_update_handler(monitor: &AnyObject, tell: &Block<dyn Fn(NonNull<AnyObject>)>);
    fn nw_path_monitor_start(monitor: &AnyObject);
    fn nw_path_monitor_cancel(monitor: &AnyObject);
    fn nw_path_get_status(path: &AnyObject) -> u32;
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn it_says_at_once_how_it_is_and_nothing_once_it_is_let_go() {
        let (told, news) = channel();
        let internet = Internet::watch(move |is_there| {
            let _ = told.send(is_there);
        });
        news.recv().expect("this Mac has a way there, or it has none");
        drop(internet);
        // This ends only when what tells is gone too.
        while news.recv().is_ok() {}
    }
}
