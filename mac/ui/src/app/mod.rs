//! What the windows know and do. All that the app says comes in here, and all
//! that the user does.

mod finding;
mod keys;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use freefall_app::{Shortcut, View, Wish};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenu;
use objc2_foundation::NSTimer;
use tokio::sync::mpsc::UnboundedSender;

use crate::draw::Act;
use crate::host::Host;
use crate::own::{Own, Todo, Window};
use crate::place::Display;
use crate::shell::{Icon, menu};
use crate::shortcuts::Key;
use crate::shown::Shown;
use crate::windows::Windows;

/// AppKit calls back while it shows something: nothing is borrowed then.
pub struct App {
    me: Weak<App>,
    mtm: MainThreadMarker,
    host: Rc<dyn Host>,
    view: RefCell<View>,
    own: RefCell<Own>,
    /// `None`: the user has quit.
    wishes: RefCell<Option<UnboundedSender<Wish>>>,
    /// The shortcuts that are ours now.
    ours: RefCell<Vec<(Key, Shortcut)>>,
    /// They hold the one to talk.
    talks: Cell<bool>,
    /// What the user saw a moment ago.
    seen: RefCell<Vec<Shown>>,
    /// There while the user sees what macOS allows.
    each_second: RefCell<Option<Retained<NSTimer>>>,
    act: Act,
    icon: Option<Icon>,
    windows: Windows,
}

impl App {
    pub fn new(host: Rc<dyn Host>, wishes: UnboundedSender<Wish>, mtm: MainThreadMarker) -> Rc<App> {
        let app = Rc::new_cyclic(|me: &Weak<App>| {
            let app = me.clone();
            let act: Act = Rc::new(move |what| {
                if let Some(app) = app.upgrade() {
                    app.act(what);
                }
            });
            let app = me.clone();
            let moved = Rc::new(move || {
                if let Some(app) = app.upgrade() {
                    app.moved();
                }
            });
            let mut own = Own {
                machine: host.machine(),
                ..Own::default()
            };
            own.keyboard.changes = host.keyboard();
            App {
                me: me.clone(),
                mtm,
                view: RefCell::default(),
                own: RefCell::new(own),
                wishes: RefCell::new(Some(wishes)),
                ours: RefCell::default(),
                talks: Cell::new(false),
                seen: RefCell::default(),
                each_second: RefCell::default(),
                icon: host.status_item().and_then(|item| Icon::new(item, &act, mtm)),
                windows: Windows::new(act.clone(), moved, mtm),
                act,
                host,
            }
        });
        // The first layout, drawing and field take AppKit its time: now, and
        // not when the user waits for the box.
        if let Some(display) = app.host.displays().first() {
            app.draw(Shown::Box, true);
            app.windows.command_box.place(*display);
        }
        app
    }

    /// The app says how things are now.
    pub fn hear(&self, view: View) {
        self.own.borrow_mut().hear(&view);
        self.view.replace(view);
        self.follow(true);
    }

    /// The user did something with a control.
    fn act(&self, what: Box<dyn FnOnce(&mut Own)>) {
        what(&mut self.own.borrow_mut());
        self.follow(false);
    }

    /// Another pane shows, or a window has closed.
    fn moved(&self) {
        if !self.windows.command_box.is_open() {
            self.own.borrow_mut().let_go();
        }
        self.follow(true);
    }

    /// Does what comes of it, and shows how things are then.
    fn follow(&self, is_news: bool) {
        loop {
            self.look();
            self.grab();
            let todo = std::mem::take(&mut self.own.borrow_mut().todo);
            if todo.is_empty() {
                break;
            }
            todo.into_iter().for_each(|one| self.does(one));
        }
        self.show(is_news);
    }

    fn does(&self, todo: Todo) {
        match todo {
            Todo::Wish(wish) => self.wish(wish),
            Todo::Toggle => self.clicked(),
            Todo::Open(window) => self.open(window),
            Todo::Copy(text) => {
                self.host.copy(&text);
                self.own.borrow_mut().copied = text;
            }
            Todo::Insert => {
                self.windows.command_box.close();
                let me = self.me.clone();
                self.host.step_back(Box::new(move || {
                    if let Some(app) = me.upgrade() {
                        app.wish(Wish::Insert);
                    }
                }));
            }
            Todo::OpenAtLogin(on) => self.later(self.host.open_at_login(on), |own, login| own.login = login),
            Todo::CloseSteps => self.windows.frame(Window::FirstSteps).close(),
            Todo::Quit => self.host.quit(),
        }
    }

    fn wish(&self, wish: Wish) {
        if let Some(wishes) = &*self.wishes.borrow() {
            // An app that is gone has nothing to do any more.
            let _ = wishes.send(wish);
        }
    }

    /// The user quits: nobody wishes for anything any more, and the app puts
    /// everything back.
    pub fn end(&self) {
        self.wishes.take();
    }

    /// Of the program, for the keys of its menus.
    pub fn menu(&self) -> Retained<NSMenu> {
        menu::main(&self.act, self.mtm)
    }

    /// Freefall was opened while it runs.
    pub fn open_again(&self) {
        if !self.view.borrow().settings.welcomed {
            self.open(Window::FirstSteps);
            self.follow(true);
        } else if !self.windows.command_box.is_open() {
            self.open_box();
        }
    }

    fn toggle(&self) {
        if self.windows.command_box.is_open() {
            self.windows.command_box.close();
        } else {
            self.open_box();
        }
    }

    /// On the icon.
    pub fn clicked(&self) {
        match &self.icon {
            Some(icon) if icon.is_menu_wanted() => icon.show_menu(),
            _ if self.windows.command_box.has_just_closed() => {}
            _ => self.toggle(),
        }
    }

    fn open_box(&self) {
        let displays = self.host.displays();
        let Some(under_the_pointer) = Display::at(self.host.pointer(), &displays) else {
            return;
        };
        let icon = self
            .icon
            .as_ref()
            .and_then(|icon| Some((icon, icon.display(&displays)?)));
        let command_box = &self.windows.command_box;
        // It has all it shows, and its size, before anybody sees it.
        self.draw(Shown::Box, true);
        let hangs = icon.is_some_and(|(icon, display)| {
            self.host.activate();
            command_box.hang(icon.view(), display)
        });
        if !hangs {
            self.host.front(command_box.float(*under_the_pointer));
        }
        self.follow(true);
    }

    fn open(&self, window: Window) {
        self.windows.command_box.close();
        let frame = self.windows.frame(window);
        self.own
            .borrow_mut()
            .begin(window, &self.view.borrow(), frame.is_open());
        frame.opens();
        self.show(true);
        self.host.front(&frame.window);
    }

    pub fn shown(&self) -> Vec<Shown> {
        self.windows.shown(self.own.borrow().step)
    }

    /// Only what is open: nobody sees the rest.
    fn show(&self, is_news: bool) {
        for shown in self.shown() {
            self.draw(shown, is_news);
        }
        if let Some(icon) = &self.icon {
            icon.show(self.view.borrow().status());
        }
    }

    fn draw(&self, shown: Shown, is_news: bool) {
        self.own.borrow_mut().clock = self.host.clock();
        let content = shown.content(&self.view.borrow(), &self.own.borrow());
        self.windows.show(content, is_news);
    }
}
