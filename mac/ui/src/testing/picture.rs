//! A window that nobody ever sees, and a picture of it.

use std::cell::Cell;
use std::path::Path;

use freefall_stage::Scroll;
use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation,
    NSDeviceRGBColorSpace, NSGlassEffectView, NSGraphicsContext, NSView, NSVisualEffectView, NSWindow, NSWindowButton,
    NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

define_class!(
    /// It says that the user is at it, so its controls have their colours, and
    /// how many pixels a point has.
    // SAFETY: nothing else of what NSWindow does is changed.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<f64>]
    struct Watched;

    impl Watched {
        #[unsafe(method(isKeyWindow))]
        fn is_key(&self) -> bool {
            true
        }

        // What AppKit itself asks before it draws a control.
        #[unsafe(method(hasKeyAppearance))]
        fn has_key_appearance(&self) -> bool {
            true
        }

        #[unsafe(method(_hasActiveAppearance))]
        fn has_active_appearance(&self) -> bool {
            true
        }

        #[unsafe(method(backingScaleFactor))]
        fn scale(&self) -> f64 {
            self.ivars().get()
        }
    }
);

pub struct OffScreen {
    pub window: Retained<NSWindow>,
    scale: Cell<f64>,
}

impl OffScreen {
    /// Around this view, as large as it is.
    pub fn new(view: &NSView, size: NSSize, mtm: MainThreadMarker) -> OffScreen {
        let window = watched(size, NSWindowStyleMask::Borderless, mtm);
        window.setContentView(Some(view));
        OffScreen {
            window,
            scale: Cell::new(2.0),
        }
    }

    /// Takes what is in this window, and looks like it. What is behind it can
    /// be seen through it, and nobody blurs that here.
    pub fn instead_of(window: &NSWindow, mtm: MainThreadMarker) -> OffScreen {
        // It changes with what is in it.
        let frame = window.frame();
        let other = watched(frame.size, window.styleMask(), mtm);
        other.setTitle(&window.title());
        other.setTitleVisibility(window.titleVisibility());
        other.setTitlebarAppearsTransparent(window.titlebarAppearsTransparent());
        other.setOpaque(window.isOpaque());
        other.setBackgroundColor(Some(&window.backgroundColor()));
        // Whoever looks after a window has its editor.
        other.setDelegate(window.delegate().as_deref());
        for name in [NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
            let [from, to] = [window, &*other].map(|window| window.standardWindowButton(name));
            if let (Some(from), Some(to)) = (from, to) {
                to.setHidden(from.isHidden());
            }
        }
        let (view, bar) = (window.contentView(), window.toolbar());
        window.setContentView(None);
        window.setToolbar(None);
        other.setContentView(view.as_deref());
        other.setToolbar(bar.as_deref());
        other.setToolbarStyle(window.toolbarStyle());
        other.setFrame_display(frame, false);
        OffScreen {
            window: other,
            scale: Cell::new(2.0),
        }
    }

    pub fn is_dark(&self, dark: bool) {
        // SAFETY: constants of AppKit.
        let (light, darker) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
        let appearance = NSAppearance::appearanceNamed(if dark { darker } else { light });
        self.window.setAppearance(appearance.as_deref());
    }

    /// So many pixels to a point: 2 on the screen of a Mac today, and 1 on
    /// many others.
    pub fn has_pixels(&self, scale: f64) {
        self.scale.set(scale);
        let window = self.window.downcast_ref::<Watched>().expect("it is made here");
        window.ivars().set(scale);
        if let Some(view) = self.window.contentView() {
            changes_display(&view);
        }
    }

    /// As a PNG file.
    pub fn save(&self, file: &Path) {
        let view = self.window.contentView().expect("a window has one");
        // The frame of the window draws what is behind the view.
        // SAFETY: nobody takes it away meanwhile.
        let behind = unsafe { view.superview() }.unwrap_or(view.clone());
        behind.layoutSubtreeIfNeeded();
        let blurs = parts(&behind, &|view| {
            view.downcast_ref::<NSVisualEffectView>().is_some() || view.downcast_ref::<NSGlassEffectView>().is_some()
        });
        // Glass that is only hidden draws a ground of its own here.
        blurs.iter().for_each(|blur| blur.removeFromSuperview());
        let writer = self.window.firstResponder();
        let picture = picture(&behind, self.scale.get());
        // What was hidden for a moment has lost the keyboard.
        self.window.makeFirstResponder(writer.as_deref());
        // SAFETY: a PNG needs no properties.
        let data =
            unsafe { picture.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
        let path = NSString::from_str(&file.to_string_lossy());
        assert!(
            data.is_some_and(|data| data.writeToFile_atomically(&path, true)),
            "{}",
            file.display()
        );
    }
}

/// The outermost ones in it that are so.
fn parts(view: &NSView, is_so: &dyn Fn(&NSView) -> bool) -> Vec<Retained<NSView>> {
    let inside = view.subviews();
    let found = inside
        .iter()
        .map(|part| if is_so(&part) { vec![part] } else { parts(&part, is_so) });
    found.flatten().collect()
}

fn changes_display(view: &NSView) {
    view.viewDidChangeBackingProperties();
    view.subviews().iter().for_each(|part| changes_display(&part));
}

/// AppKit draws all but the edges at which a text dissolves.
fn picture(view: &NSView, scale: f64) -> Retained<NSBitmapImageRep> {
    let area = view.bounds();
    let texts = parts(view, &|part| part.downcast_ref::<Scroll>().is_some());
    // An empty page has no height.
    let is_seen = |text: &&Retained<NSView>| !text.isHiddenOrHasHiddenAncestor() && text.bounds().size.height > 0.0;
    let texts: Vec<_> = texts.iter().filter(is_seen).collect();
    let dissolved = texts.iter().map(|text| {
        let part = picture(text, scale);
        dissolve(&part, text.downcast_ref().expect("only those"), scale);
        let mut place = text.convertRect_toView(text.bounds(), Some(view));
        if view.isFlipped() {
            place.origin.y = area.size.height - place.max().y;
        }
        (part, place)
    });
    let dissolved: Vec<_> = dissolved.collect();
    texts.iter().for_each(|text| text.setHidden(true));
    let drawn = || {
        let all = bitmap(area.size, scale);
        view.cacheDisplayInRect_toBitmapImageRep(area, &all);
        all
    };
    // A list marks what is chosen only once it was drawn.
    drawn();
    let all = drawn();
    texts.iter().for_each(|text| text.setHidden(false));
    view.layoutSubtreeIfNeeded();
    NSGraphicsContext::saveGraphicsState_class();
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&all).expect("one can draw in it");
    NSGraphicsContext::setCurrentContext(Some(&context));
    for (part, place) in dissolved {
        // What is under it stays there.
        // SAFETY: it needs no hints.
        unsafe {
            part.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                place,
                NSRect::ZERO,
                NSCompositingOperation::SourceOver,
                1.0,
                true,
                None,
            )
        };
    }
    NSGraphicsContext::restoreGraphicsState_class();
    all
}

fn dissolve(picture: &NSBitmapImageRep, text: &Scroll, scale: f64) {
    let (high, long) = (picture.pixelsHigh() as usize, picture.bytesPerRow() as usize);
    // SAFETY: the picture is as large as it says, and nobody else has it.
    let pixels = unsafe { std::slice::from_raw_parts_mut(picture.bitmapData(), high * long) };
    for (row, line) in pixels.chunks_mut(long).enumerate() {
        let seen = text.seen_at((row as f64 + 0.5) / scale);
        // Its colours have their share in them.
        line.iter_mut()
            .for_each(|part| *part = (f64::from(*part) * seen).round() as u8);
    }
}

fn watched(size: NSSize, style: NSWindowStyleMask, mtm: MainThreadMarker) -> Retained<NSWindow> {
    // No icon in the Dock, and nothing that could come to the front.
    NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let window = Watched::alloc(mtm).set_ivars(Cell::new(2.0));
    // SAFETY: the initializer of an ordinary window, released once by
    // `Retained`.
    let window: Retained<Watched> = unsafe {
        let window: Retained<Watched> = msg_send![
            super(window),
            initWithContentRect: NSRect::new(NSPoint::ZERO, size),
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: true,
        ];
        window.setReleasedWhenClosed(false);
        window
    };
    Retained::into_super(window)
}

fn bitmap(size: NSSize, scale: f64) -> Retained<NSBitmapImageRep> {
    let pixels = |points: f64| (points * scale).round() as isize;
    // SAFETY: no planes of ours, and AppKit works out how long a line is.
    let picture = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            pixels(size.width),
            pixels(size.height),
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    };
    let picture = picture.expect("there is memory for it");
    // What was there before can be in it still.
    // SAFETY: it is as large as it says, and nobody else has it yet.
    unsafe {
        let all = picture.pixelsHigh() as usize * picture.bytesPerRow() as usize;
        picture.bitmapData().write_bytes(0, all);
    }
    picture.setSize(size);
    picture
}
