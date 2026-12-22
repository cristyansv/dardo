//! The card of an answer: its text scrolls, and can be selected and copied.

use std::rc::Rc;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSBorderType, NSEvent, NSEventModifierFlags, NSScrollView,
    NSScrollerStyle, NSTextView, NSView,
};
use objc2_foundation::{NSSize, ns_string};
use objc2_quartz_core::CALayer;

use super::button::{Button, HEIGHT};
use crate::answer::is_one_line;
use crate::colour::Colour;
use crate::drawing::Drawing;
use crate::geometry::{Size, moved};
use crate::layout::{self, Row};
use crate::paint::{Canvas, Style, Words, colour, page, rect};
use crate::touch::Touch;

const WIDTH: f64 = 380.0;
/// A longer answer scrolls.
const HIGHEST: f64 = 420.0;
const SIDE: f64 = 14.0;
/// Over its first line, and then to its text.
const TOP: f64 = 10.0;
const HEADER: f64 = TOP + HEIGHT;
/// Over and under its text.
const AROUND: f64 = 10.0;

pub(crate) struct Card {
    pub view: Retained<NSView>,
    pub size: Size,
}

impl Card {
    /// `tell` hears what the user does with it.
    pub fn new(main: MainThreadMarker, canvas: Canvas, number: u64, answer: &Drawing, tell: Rc<dyn Fn(Touch)>) -> Card {
        let accent = answer.colour.unwrap_or(canvas.look.accent());
        let text = text_view(main, canvas, &answer.words, accent);
        let longest = HIGHEST - HEADER;
        let height = text.frame().size.height;
        let size = Size::new(WIDTH, HEADER + height.min(longest));

        let view = Sheet::new(main, size);
        view.setWantsLayer(true);
        let layer = view.layer().expect("it has just got one");
        let (edge, width) = canvas.look.edge();
        layer.setBackgroundColor(Some(&colour(canvas.look.surface())));
        layer.setCornerRadius(14.0);
        layer.setMasksToBounds(true);
        layer.setBorderColor(Some(&colour(edge)));
        layer.setBorderWidth(width);

        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(main),
            rect(Rect::new(0.0, HEADER, WIDTH, size.h - HEADER)),
        );
        scroll.setDrawsBackground(false);
        scroll.setBorderType(NSBorderType::NoBorder);
        scroll.setHasVerticalScroller(height > longest);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setDocumentView(Some(&text));
        view.addSubview(&scroll);

        for part in header(canvas, answer, accent) {
            layer.addSublayer(&part);
        }
        let mut right = WIDTH - SIDE;
        for button in buttons(main, canvas, number, &answer.words, tell) {
            let width = button.frame().size.width;
            button.setFrame(rect(Rect::new(right - width, TOP, width, HEIGHT)));
            right -= width + 6.0;
            view.addSubview(&button);
        }
        view.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view.setAccessibilityLabel(Some(ns_string!("Freefall's answer")));
        Card {
            view: view.into_super(),
            size,
        }
    }

    /// On a display.
    pub fn place(&self, about: Option<Rect>, display: Rect) -> Rect {
        let room = display.grown(-16.0);
        let under_menus = Rect::new(room.x, room.y + 24.0, room.w, room.h - 24.0);
        let area = layout::card(self.size, about, under_menus);
        // A window is on whole points.
        self.size.at(area.x.round(), area.y.round())
    }

    /// For a picture: a layer that shows it, at two pixels to a point.
    #[cfg(any(test, feature = "testing"))]
    pub fn picture(&self, main: MainThreadMarker) -> Retained<CALayer> {
        use objc2::AnyThread;
        use objc2::runtime::AnyObject;
        use objc2_app_kit::{NSBackingStoreType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSWindow, NSWindowStyleMask};

        let area = rect(self.size.at(0.0, 0.0));
        let (w, h) = (2 * self.size.w as isize, 2 * self.size.h as isize);
        // SAFETY: a window and a bitmap are made with these. A window that is
        // not released when it closes belongs to who holds it.
        let (window, bitmap) = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                area,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), w, h, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
            );
            (window, bitmap.expect("no memory for a picture"))
        };
        bitmap.setSize(area.size);
        window.setContentView(Some(&self.view));
        self.view.cacheDisplayInRect_toBitmapImageRep(area, &bitmap);
        let image = bitmap.CGImage().expect("a picture that is no picture");
        let layer = CALayer::layer();
        let image: &AnyObject = (*image).as_ref();
        // SAFETY: an image can be the contents of a layer.
        unsafe { layer.setContents(Some(image)) };
        layer
    }
}

/// Who says it, so that nobody takes it for a window of another app.
fn header(canvas: Canvas, answer: &Drawing, accent: Colour) -> Vec<Retained<CALayer>> {
    let mut row = Row::new(SIDE, HEIGHT);
    let icon = moved(row.put(Size::new(14.0, 14.0)), 0.0, TOP);
    row.skip(6.0);
    let name = Words::new("Freefall", Style::Label, canvas.look.pale_ink());
    let name = canvas.line(&name, moved(row.put(name.line(WIDTH)), 0.0, TOP));
    let icon = canvas.icon(answer.icon.as_deref(), accent, 12.0, icon);
    icon.into_iter().chain([name.into_super()]).collect()
}

/// From the right to the left.
fn buttons(
    main: MainThreadMarker,
    canvas: Canvas,
    number: u64,
    text: &str,
    tell: Rc<dyn Fn(Touch)>,
) -> Vec<Retained<Button>> {
    let text = text.trim().to_owned();
    let telling = |touch: Touch| {
        let tell = tell.clone();
        move || tell(touch.clone())
    };
    let close = telling(Touch::Dismiss(number));
    let close = Button::new(main, canvas, "Dismiss the answer (Esc)", move |_| close());
    close.show("xmark", None);
    let copy = telling(Touch::Copy(text.clone()));
    let copy = Button::new(main, canvas, "Copy the answer", move |button| {
        copy();
        button.show("checkmark", Some("Copy"));
    });
    copy.show("doc.on.doc", Some("Copy"));
    let mut buttons = vec![close, copy];
    if is_one_line(&text) {
        let insert = telling(Touch::Insert(text));
        let insert = Button::new(main, canvas, "Type the answer where you are", move |_| insert());
        insert.show("text.insert", Some("Insert"));
        buttons.push(insert);
    }
    buttons
}

/// As high as it is with all its lines.
fn text_view(_: MainThreadMarker, canvas: Canvas, text: &str, accent: Colour) -> Retained<NSTextView> {
    // SAFETY: it makes one of the class that it is sent to, here on the main
    // thread.
    let view: Retained<Text> = unsafe { msg_send![Text::class(), textViewUsingTextLayoutManager: false] };
    view.setEditable(false);
    view.setDrawsBackground(false);
    view.setFrame(rect(Rect::new(0.0, 0.0, WIDTH, 0.0)));
    view.setTextContainerInset(NSSize::new(SIDE, AROUND));
    // SAFETY: the view keeps its parts as long as it lives.
    let parts = unsafe { (view.textStorage(), view.textContainer(), view.layoutManager()) };
    if let (Some(storage), Some(container), Some(lines)) = parts {
        container.setLineFragmentPadding(0.0);
        storage.setAttributedString(&page(text, canvas.look, accent));
        lines.ensureLayoutForTextContainer(&container);
        let height = lines.usedRectForTextContainer(&container).size.height.ceil();
        view.setFrame(rect(Rect::new(0.0, 0.0, WIDTH, height + 2.0 * AROUND)));
    }
    view.into_super()
}

define_class!(
    // SAFETY: a view may have subclasses, and this one keeps nothing.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    /// It counts from its top, as everything here does.
    struct Sheet;

    impl Sheet {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Sheet {
    fn new(main: MainThreadMarker, size: Size) -> Retained<Sheet> {
        let sheet = Sheet::alloc(main).set_ivars(());
        // SAFETY: a view is made with its frame.
        unsafe { msg_send![super(sheet), initWithFrame: rect(size.at(0.0, 0.0))] }
    }
}

define_class!(
    // SAFETY: a text view may have subclasses, and this one keeps nothing.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    /// Words can be selected at once, although its window has not the
    /// keyboard yet.
    struct Text;

    impl Text {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            self.does(event)
        }
    }
);

impl Text {
    /// The menu bar may be that of another app, or have no such item.
    fn does(&self, shortcut: &NSEvent) -> bool {
        type Held = NSEventModifierFlags;
        let any = Held::Command | Held::Shift | Held::Option | Held::Control;
        if shortcut.modifierFlags() & any != Held::Command {
            return false;
        }
        let key = shortcut.charactersIgnoringModifiers().map(|key| key.to_string());
        // SAFETY: nobody in particular asks for it.
        match key.as_deref() {
            Some("c") => unsafe { self.copy(None) },
            Some("a") => unsafe { self.selectAll(None) },
            _ => return false,
        }
        true
    }
}
