//! A window that nobody ever sees, and a picture of it.

use std::path::Path;

use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSApplicationActivationPolicy, NSBackingStoreType, NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// Points are drawn with so many pixels, as on the screen of a Mac today.
const SCALE: f64 = 2.0;

define_class!(
    /// It says that the user is at it, so its controls have their colours.
    // SAFETY: nothing else of what NSWindow does is changed.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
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
    }
);

pub struct OffScreen {
    pub window: Retained<NSWindow>,
    /// With its title bar.
    is_whole: bool,
}

impl OffScreen {
    /// Around this view, as large as it is.
    pub fn new(view: &NSView, size: NSSize, mtm: MainThreadMarker) -> OffScreen {
        let window = watched(size, NSWindowStyleMask::Titled, mtm);
        window.setContentView(Some(view));
        OffScreen {
            window,
            is_whole: false,
        }
    }

    /// Takes what is in this window, and looks like it.
    pub fn instead_of(window: &NSWindow, mtm: MainThreadMarker) -> OffScreen {
        // It changes with what is in it.
        let frame = window.frame();
        let other = watched(frame.size, window.styleMask(), mtm);
        other.setTitle(&window.title());
        other.setTitleVisibility(window.titleVisibility());
        other.setTitlebarAppearsTransparent(window.titlebarAppearsTransparent());
        other.setToolbarStyle(window.toolbarStyle());
        match window.contentViewController() {
            Some(holder) => {
                window.setContentViewController(None);
                other.setContentViewController(Some(&holder));
            }
            None => {
                let view = window.contentView();
                window.setContentView(None);
                other.setContentView(view.as_deref());
            }
        }
        other.setFrame_display(frame, false);
        OffScreen {
            window: other,
            is_whole: true,
        }
    }

    pub fn is_dark(&self, dark: bool) {
        // SAFETY: constants of AppKit.
        let (light, darker) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
        let appearance = NSAppearance::appearanceNamed(if dark { darker } else { light });
        self.window.setAppearance(appearance.as_deref());
    }

    /// As a PNG file.
    pub fn save(&self, file: &Path) {
        let view = self.window.contentView().expect("a window has one");
        // The frame of the window draws what is behind the view.
        // SAFETY: nobody takes it away meanwhile.
        let behind = unsafe { view.superview() }.unwrap_or(view.clone());
        behind.layoutSubtreeIfNeeded();
        let area = match self.is_whole {
            true => behind.bounds(),
            false => view.convertRect_toView(view.bounds(), Some(&behind)),
        };
        let picture = bitmap(area.size);
        // A list marks what is chosen only once it was drawn.
        for _ in 0..2 {
            behind.cacheDisplayInRect_toBitmapImageRep(area, &picture);
        }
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

fn watched(size: NSSize, style: NSWindowStyleMask, mtm: MainThreadMarker) -> Retained<NSWindow> {
    // No icon in the Dock, and nothing that could come to the front.
    NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    // SAFETY: the initializer of an ordinary window, released once by
    // `Retained`.
    let window: Retained<Watched> = unsafe {
        let window: Retained<Watched> = msg_send![
            Watched::alloc(mtm),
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

fn bitmap(size: NSSize) -> Retained<NSBitmapImageRep> {
    let pixels = |points: f64| (points * SCALE) as isize;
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
    picture.setSize(size);
    picture
}
