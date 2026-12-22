//! Pictures of the stream that the user picked in the compositor's dialog.

use std::rc::Rc;
use std::sync::Arc;

use freefall_console::backend::{Capture, Frame};
use freefall_console::canvas::Canvas;
use freefall_console::privacy::{CapturePlan, TargetBinding, WindowInfo};

use super::PortalSession;
use crate::pixels::PixelFormat;
use crate::portal;

/// A frame as PipeWire delivers it.
#[derive(Debug)]
pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub format: PixelFormat,
    pub data: Vec<u8>,
}

pub trait FrameSource {
    fn latest(&self) -> Option<Arc<RawFrame>>;
}

/// Capture over a portal stream.
pub struct PortalCapture {
    session: Rc<PortalSession>,
    frames: Box<dyn FrameSource>,
    /// Private mode: the app instance the user picked the window for.
    target: Option<TargetBinding>,
}

impl PortalCapture {
    pub fn new(session: Rc<PortalSession>, frames: Box<dyn FrameSource>, target: Option<TargetBinding>) -> Self {
        PortalCapture {
            session,
            frames,
            target,
        }
    }

    fn frame_size(&self) -> Option<[u32; 2]> {
        self.frames.latest().map(|f| [f.width, f.height])
    }

    fn bounds(&self) -> Option<[f64; 4]> {
        let b = self.session.stream.bounds(self.frame_size())?;
        // A window stream is its own display: origin at 0,0.
        Some(if self.target.is_some() {
            [0.0, 0.0, b[2], b[3]]
        } else {
            b
        })
    }
}

impl Capture for PortalCapture {
    fn displays(&self) -> Vec<[f64; 4]> {
        self.bounds().into_iter().collect()
    }

    fn windows(&self) -> Vec<WindowInfo> {
        match self.target {
            Some(t) => portal::private_window(&self.session.stream, t, self.frame_size()),
            None => Vec::new(),
        }
    }

    fn grab(&mut self, _display: u32, plan: &CapturePlan) -> Result<Option<Frame>, String> {
        // Of the window the user picked, the compositor sends nothing else.
        if plan.keep.is_some() && self.session.stream.source_type != Some(portal::SOURCE_WINDOW) {
            return Err("Private mode without a window stream".into());
        }
        let frame = self.frames.latest().ok_or("no frame from the compositor yet")?;
        let bounds = self.bounds().ok_or("unknown stream size")?;
        let size = [frame.width, frame.height];
        let picture = frame.format.read(size, frame.stride, &frame.data)?;
        // On a display with more pixels than points it has them all.
        let [_, _, width, height] = bounds;
        let mut canvas = Canvas::new(plan, [f64::from(size[0]) / width, f64::from(size[1]) / height]);
        canvas.show(&picture, bounds);
        Ok(canvas.frame(self.target))
    }
}
