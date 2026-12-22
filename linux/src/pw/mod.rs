//! Frames of a portal ScreenCast stream from PipeWire (Linux, `pipewire`
//! feature). The PipeWire loop runs on its own thread and keeps the newest
//! frame for whoever looks at it.
//!
//! If the compositor takes none of the offered formats, the stream's error
//! stops capture at once.
//!
//! Building this feature requires libpipewire-0.3 and clang.

mod dmabuf;
mod format;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};

use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::spa::pod::Pod;

use self::dmabuf::read_dmabuf;
use self::format::{Negotiated, format_pods, is_linear, layout};
use crate::portal::{
    FIRST_FRAME_TIMEOUT, Link, RemoteNode, Stream, link_target, publish_frame, stream_failed, wait_for_first_frame,
};
use crate::portal_dbus::{FrameSource, RawFrame};

type Latest = Arc<Mutex<Option<Arc<RawFrame>>>>;

// Spelled out: the `pw::keys` constants for these sit behind newer
// pipewire-rs version features than this crate enables.
const OBJECT_SERIAL: &str = "object.serial";

const TARGET_OBJECT: &str = "target.object";

/// WirePlumber links a stream whose target is missing to the default
/// source (a camera, for video) unless told not to.
const DONT_FALLBACK: &str = "node.dont-fallback";

const DONT_RECONNECT: &str = "node.dont-reconnect";

pub struct PipeWireFrames {
    latest: Latest,
    stop: pw::channel::Sender<()>,
}

impl FrameSource for PipeWireFrames {
    fn latest(&self) -> Option<Arc<RawFrame>> {
        self.latest.lock().ok()?.clone()
    }
}

impl Drop for PipeWireFrames {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

impl PipeWireFrames {
    pub fn start(fd: zbus::zvariant::OwnedFd, portal_stream: &Stream) -> Result<PipeWireFrames, String> {
        let portal_stream = portal_stream.clone();
        let fd: std::os::fd::OwnedFd = fd.into();
        let latest: Latest = Arc::new(Mutex::new(None));
        let (stop, stop_rx) = pw::channel::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel();
        let shared = latest.clone();
        std::thread::Builder::new()
            .name("freefall-pipewire".into())
            .spawn(move || {
                let fail = |tx: &mpsc::Sender<Result<(), String>>, e: pw::Error| {
                    let _ = tx.send(Err(format!("pipewire: {e}")));
                };
                pw::init();
                let mainloop = match pw::main_loop::MainLoopRc::new(None) {
                    Ok(m) => m,
                    Err(e) => return fail(&ready_tx, e),
                };
                let context = match pw::context::ContextRc::new(&mainloop, None) {
                    Ok(c) => c,
                    Err(e) => return fail(&ready_tx, e),
                };
                let core = match context.connect_fd_rc(fd, None) {
                    Ok(c) => c,
                    Err(e) => return fail(&ready_tx, e),
                };
                // Stop works from here on, the registry roundtrip included.
                let quit = mainloop.clone();
                let _stop = stop_rx.attach(mainloop.loop_(), move |_| quit.quit());
                let link = match remote_nodes(&mainloop, &core) {
                    Ok(Some(remote)) => link_target(&portal_stream, &remote),
                    Ok(None) => return,
                    Err(e) => Err(format!("pipewire: {e}")),
                };
                let link = match link {
                    Ok(l) => l,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let mut props = properties! {
                    *pw::keys::MEDIA_TYPE => "Video",
                    *pw::keys::MEDIA_CATEGORY => "Capture",
                    *pw::keys::MEDIA_ROLE => "Screen",
                    DONT_FALLBACK => "true",
                    DONT_RECONNECT => "true",
                };
                let target = match link {
                    Link::Serial(serial) => {
                        props.insert(TARGET_OBJECT, serial.to_string());
                        None
                    }
                    Link::Node(node) => Some(node),
                };
                let stream = match pw::stream::StreamBox::new(&core, "freefall-capture", props) {
                    Ok(s) => s,
                    Err(e) => return fail(&ready_tx, e),
                };
                let first_frame = ready_tx.clone();
                let failed = ready_tx.clone();
                let listener = stream
                    .add_local_listener_with_user_data(Negotiated {
                        format: None,
                        size: [0, 0],
                        linear: false,
                    })
                    .state_changed(move |_, _, _, new| {
                        // Format negotiation failing ("no more input formats")
                        // ends here; no frame would ever come.
                        if let pw::stream::StreamState::Error(e) = new {
                            let _ = failed.send(Err(stream_failed(&e)));
                        }
                    })
                    .param_changed(|_, n, id, param| {
                        let Some(param) = param else { return };
                        if id != spa::param::ParamType::Format.as_raw() {
                            return;
                        }
                        let mut info = spa::param::video::VideoInfoRaw::default();
                        if info.parse(param).is_ok() {
                            n.format = layout(info.format());
                            n.size = [info.size().width, info.size().height];
                            n.linear = is_linear(info);
                        }
                    })
                    .process(move |stream, n| {
                        let Some(format) = n.format else { return };
                        let Some(mut buffer) = stream.dequeue_buffer() else {
                            return;
                        };
                        let datas = buffer.datas_mut();
                        let Some(d) = datas.first_mut() else { return };
                        let (offset, size, stride) = {
                            let c = d.chunk();
                            (c.offset() as usize, c.size() as usize, c.stride())
                        };
                        let [w, h] = n.size;
                        if w == 0 || h == 0 {
                            return;
                        }
                        let stride = if stride > 0 { stride as usize } else { w as usize * 4 };
                        let needed = stride * (h as usize - 1) + w as usize * 4;
                        let data = if let Some(bytes) = d.data() {
                            let end = offset.saturating_add(size).min(bytes.len());
                            if end <= offset || end - offset < needed {
                                return;
                            }
                            bytes[offset..end].to_vec()
                        } else if n.linear && d.type_() == spa::buffer::DataType::DmaBuf {
                            let max = d.as_raw().maxsize as usize;
                            let Some(bytes) = read_dmabuf(d.fd(), offset, needed, max) else {
                                return;
                            };
                            bytes
                        } else {
                            return;
                        };
                        let frame = RawFrame {
                            width: w,
                            height: h,
                            stride,
                            format,
                            data,
                        };
                        publish_frame(&shared, Arc::new(frame), &first_frame);
                    })
                    .register();
                let _listener = match listener {
                    Ok(l) => l,
                    Err(e) => return fail(&ready_tx, e),
                };
                let pods = match format_pods() {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let (Some(plain), Some(linear)) = (Pod::from_bytes(&pods[0]), Pod::from_bytes(&pods[1])) else {
                    let _ = ready_tx.send(Err("pipewire: format pod".into()));
                    return;
                };
                let mut params = [plain, linear];
                if let Err(e) = stream.connect(
                    spa::utils::Direction::Input,
                    target,
                    pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
                    &mut params,
                ) {
                    return fail(&ready_tx, e);
                }
                mainloop.run();
            })
            .map_err(|e| format!("pipewire thread: {e}"))?;
        // Construct before waiting so Drop also stops the loop on timeout.
        let frames = PipeWireFrames { latest, stop };
        wait_for_first_frame(&ready_rx, FIRST_FRAME_TIMEOUT)?;
        Ok(frames)
    }
}

/// The nodes the portal's PipeWire remote lists, after one core roundtrip.
/// `None` when the loop was stopped first.
fn remote_nodes(
    mainloop: &pw::main_loop::MainLoopRc,
    core: &pw::core::CoreRc,
) -> Result<Option<Vec<RemoteNode>>, pw::Error> {
    let registry = core.get_registry_rc()?;
    let nodes = Rc::new(RefCell::new(Vec::new()));
    let seen = nodes.clone();
    let _registry_listener = registry
        .add_listener_local()
        .global(move |g| {
            if g.type_ == pw::types::ObjectType::Node {
                let serial = g.props.and_then(|p| p.get(OBJECT_SERIAL)).and_then(|s| s.parse().ok());
                seen.borrow_mut().push(RemoteNode { id: g.id, serial });
            }
        })
        .register();
    let done = Rc::new(RefCell::new(false));
    let pending = core.sync(0)?;
    let (flag, quit) = (done.clone(), mainloop.clone());
    let _core_listener = core
        .add_listener_local()
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending {
                *flag.borrow_mut() = true;
                quit.quit();
            }
        })
        .register();
    mainloop.run();
    if !*done.borrow() {
        return Ok(None);
    }
    Ok(Some(nodes.take()))
}
