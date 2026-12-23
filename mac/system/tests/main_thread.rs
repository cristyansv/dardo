//! What runs on the main thread beside its loop. libtest runs no test there,
//! so this is a program of its own.

#[cfg(target_os = "macos")]
fn main() {
    use std::thread;
    use std::time::{Duration, Instant};

    use freefall_system::{ask_on_main, spawn_on_main};
    use objc2::MainThreadMarker;
    use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};
    use tokio::sync::mpsc::unbounded_channel;

    let mtm = MainThreadMarker::new().expect("a program begins on its main thread");
    let (tell, mut told) = unbounded_channel();
    let (back, mut heard) = unbounded_channel();
    spawn_on_main(mtm, async move {
        while let Some(number) = told.recv().await {
            assert!(MainThreadMarker::new().is_some());
            let back = back.clone();
            // One starts another.
            spawn_on_main(mtm, async move { back.send(number * 2).unwrap() });
        }
    });
    thread::spawn(move || {
        for number in 1..=3 {
            tell.send(number).unwrap();
            thread::sleep(Duration::from_millis(5));
        }
    });
    let mut got = vec![];
    let end = Instant::now() + Duration::from_secs(5);
    while !heard.is_closed() && Instant::now() < end {
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.05, true);
        got.extend(std::iter::from_fn(|| heard.try_recv().ok()));
    }
    // It ended with whoever told it, and let go of what it had.
    assert_eq!((got, heard.is_closed()), (vec![2, 4, 6], true));

    let asks = |within| thread::spawn(move || ask_on_main(within, |_| thread::current().id()));
    let in_time = asks(Duration::from_secs(5));
    while !in_time.is_finished() {
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.05, true);
    }
    assert_eq!(in_time.join().unwrap(), Some(thread::current().id()));
    // This one waits for the answer, so it does not come to it.
    assert_eq!(asks(Duration::from_millis(20)).join().unwrap(), None);
    println!("what runs on the main thread: ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
