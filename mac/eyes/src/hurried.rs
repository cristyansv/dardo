//! Threads for what the user waits for. On a busy Mac everybody else is late
//! by a multiple of what the work takes.

use std::io;
use std::thread::{Builder, JoinHandle};

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<JoinHandle<()>> {
    Builder::new().name(name.into()).spawn(|| {
        // SAFETY: it changes this thread only.
        unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0) };
        work();
    })
}

#[cfg(test)]
pub(crate) mod testing {
    /// Whether whoever asks goes before ordinary work.
    pub(crate) fn is_hurried() -> bool {
        let mut class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
        // SAFETY: it only reads what this thread has.
        unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut 0) };
        class as u32 >= libc::qos_class_t::QOS_CLASS_USER_INITIATED as u32
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn it_goes_before_ordinary_work() {
        let (tell, told) = channel();
        spawn("test", move || tell.send(testing::is_hurried()).unwrap()).unwrap();
        assert!(told.recv().unwrap() && !testing::is_hurried());
    }
}
