//! The card of an answer: its text scrolls, and can be selected and copied.

use std::rc::Rc;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSEvent, NSEventModifierFlags, NSGraphicsContext, NSTextView, NSView,
    NSWindowOrderingMode,
};
use objc2_core_graphics::CGContext;
use objc2_foundation::{NSRect, NSSize, NSString};
#[cfg(any(test, feature = "testing"))]
use objc2_quartz_core::CALayer;

use super::button::{Button, Face, HEIGHT};
use super::scroll::Scroll;
use crate::answer::is_one_line;
use crate::blur::Blur;
use crate::brand::NAME;
use crate::drawing::Drawing;
use crate::geometry::{Size, moved};
use crate::layout::{self, Row};
#[cfg(any(test, feature = "testing"))]
use crate::paint::cut;
use crate::paint::{Canvas, Capped, Glass, page, rect, sign};
use crate::taken::Taken;
use crate::touch::Touch;

const WIDTH: f64 = 380.0;
/// A longer answer scrolls.
const HIGHEST: f64 = 420.0;
/// To its buttons, whose corners go along with its own.
const TOP: f64 = layout::CARD - HEIGHT / 2.0;
const SIDE: f64 = 18.0;
/// Over its text, and what there is over and under that.
const HEADER: f64 = TOP + HEIGHT;
const AROUND: f64 = 12.0;

pub(crate) struct Card {
    pub view: Retained<NSView>,
    pub size: Size,
}

impl Card {
    /// `tell` hears what the user does with it.
    pub fn new(main: MainThreadMarker, canvas: Canvas, number: u64, answer: &Drawing, tell: Rc<dyn Fn(Touch)>) -> Card {
        let text = text_view(main, canvas, answer);
        let longest = HIGHEST - HEADER;
        let height = text.frame().size.height;
        let size = Size::new(WIDTH, HEADER + height.min(longest));

        let view = Sheet::new(main, size);
        view.addSubview(&painted(main, canvas, answer, size));
        let area = Rect::new(0.0, HEADER, WIDTH, size.h - HEADER);
        view.addSubview(&Scroll::new(main, canvas, area, &text));

        let mut right = WIDTH - TOP;
        for button in buttons(main, canvas, number, &answer.words, tell) {
            let width = button.frame().size.width;
            button.setFrame(rect(Rect::new(right - width, TOP, width, HEIGHT)));
            right -= width + 7.0;
            view.addSubview(&button);
        }
        view.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view.setAccessibilityLabel(Some(&NSString::from_str(&format!("{NAME}'s answer"))));
        Card {
            view: view.into_super(),
            size,
        }
    }

    /// The screen behind it is blurred.
    pub fn blur(&self, main: MainThreadMarker) {
        let blur = Blur::new(main);
        blur.fit(self.size.at(0.0, 0.0), layout::CARD);
        self.view
            .addSubview_positioned_relativeTo(&blur.view, NSWindowOrderingMode::Below, None);
    }

    /// On a display, where it hides the least of what is `taken`.
    pub fn place(&self, about: Option<Rect>, display: Rect, taken: &Taken) -> Rect {
        let room = display.grown(-16.0);
        let under_menus = Rect::new(room.x, room.y + 24.0, room.w, room.h - 24.0);
        let places = layout::card(self.size, about, under_menus, taken).into_iter();
        // A window is on whole points.
        let places = places.map(|place| self.size.at(place.x.round(), place.y.round()));
        taken.best(places).expect("there is a place for everything")
    }

    /// For a picture: a layer that shows it. `above`: how much of a long text is
    /// above what shows.
    #[cfg(any(test, feature = "testing"))]
    pub fn picture(&self, main: MainThreadMarker, canvas: Canvas, above: f64) -> Retained<CALayer> {
        use objc2_app_kit::{NSBackingStoreType, NSWindow, NSWindowStyleMask};

        // SAFETY: a window that is not released when it closes belongs to who
        // holds it.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                rect(self.size.at(0.0, 0.0)),
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setContentView(Some(&self.view));
        let parts = self.view.subviews();
        let text = parts.iter().find_map(|part| part.downcast::<Scroll>().ok());
        let text = text.expect("each has its text");
        text.scroll(above);
        // A picture of a view knows nothing of what its layer hides.
        text.setHidden(true);
        let card = pictured(&self.view, canvas);
        text.setHidden(false);
        let words = pictured(&text, canvas);
        words.setGeometryFlipped(true);
        cut(&words, text.seen());
        card.addSublayer(&words);
        card
    }
}

/// A layer with a picture of a view, at the bottom of whatever it is put on.
#[cfg(any(test, feature = "testing"))]
fn pictured(view: &NSView, canvas: Canvas) -> Retained<CALayer> {
    use objc2::AnyThread;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace};

    let area = view.bounds();
    let [wide, high] = [area.size.width, area.size.height].map(|points| (canvas.scale * points) as isize);
    // SAFETY: a bitmap is made with these.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), wide, high, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
        )
    };
    let bitmap = bitmap.expect("no memory for a picture");
    bitmap.setSize(area.size);
    view.cacheDisplayInRect_toBitmapImageRep(area, &bitmap);
    let image = bitmap.CGImage().expect("a picture that is no picture");
    let layer = canvas.group();
    layer.setFrame(rect(Rect::new(0.0, 0.0, area.size.width, area.size.height)));
    let image: &AnyObject = (*image).as_ref();
    // SAFETY: an image can be the contents of a layer.
    unsafe { layer.setContents(Some(image)) };
    layer
}

/// The glass, and the sign of who says it.
fn painted(main: MainThreadMarker, canvas: Canvas, answer: &Drawing, size: Size) -> Retained<Sheet> {
    let view = Sheet::new(main, size);
    view.setWantsLayer(true);
    let layer = view.layer().expect("it has just got one");
    // What is around it does not fit into its window.
    let glass = Glass::alone(canvas, canvas.look.glass());
    glass.fit(size, layout::CARD);
    layer.addSublayer(&glass.layer);
    let mut row = Row::new(SIDE - 1.0, HEIGHT);
    let at_sign = moved(row.put(Size::new(18.0, 18.0)), 0.0, TOP);
    layer.addSublayer(&sign(canvas, at_sign, answer.colour));
    row.skip(7.0);
    if let Some(icon) = &answer.icon {
        let area = moved(row.put(Size::new(16.0, 16.0)), 0.0, TOP);
        let icon = canvas.symbol(icon, canvas.look.pen(answer.colour)[1], 13.0, area);
        icon.iter().for_each(|icon| layer.addSublayer(icon));
    }
    view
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
    close.show(Face::Symbol("xmark"));
    let copy = telling(Touch::Copy(text.clone()));
    let copy = Button::new(main, canvas, "Copy the answer", move |button| {
        copy();
        button.show(Face::Symbol("checkmark"));
    });
    copy.show(Face::Symbol("doc.on.doc"));
    let mut buttons = vec![close, copy];
    if is_one_line(&text) {
        let insert = telling(Touch::Insert(text));
        let insert = Button::new(main, canvas, "Type the answer where you are", move |_| insert());
        insert.show(Face::Title("Insert"));
        buttons.push(insert);
    }
    buttons
}

/// As high as it is with all its lines.
fn text_view(_: MainThreadMarker, canvas: Canvas, answer: &Drawing) -> Retained<NSTextView> {
    // SAFETY: it makes one of the class that it is sent to, here on the main
    // thread.
    let view: Retained<Text> = unsafe { msg_send![Text::class(), textViewUsingTextLayoutManager: false] };
    view.setEditable(false);
    view.setDrawsBackground(false);
    view.setFrame(rect(Rect::new(0.0, 0.0, WIDTH, 0.0)));
    view.setTextContainerInset(NSSize::new(SIDE, AROUND));
    // SAFETY: the view keeps its parts as long as it lives.
    let parts = unsafe { (view.textStorage(), view.textContainer()) };
    if let (Some(storage), Some(container)) = parts {
        let lines = Capped::new(canvas);
        container.replaceLayoutManager(&lines);
        container.setLineFragmentPadding(0.0);
        let accent = answer.colour.unwrap_or(canvas.look.accent());
        storage.setAttributedString(&page(&answer.words, canvas, accent));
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

        /// Its letters are as strong as the font has them, as all of ours.
        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            if let Some(context) = NSGraphicsContext::currentContext() {
                CGContext::set_should_smooth_fonts(Some(&context.CGContext()), false);
            }
            // SAFETY: with what it was called with.
            unsafe { msg_send![super(self), drawRect: dirty] }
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
