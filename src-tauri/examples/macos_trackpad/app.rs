use super::trial::{Target, Totals, Trial};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSTextField, NSTouchType,
    NSTouchTypeMask, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize,
    NSString,
};
use std::cell::RefCell;

struct Session {
    name: String,
    target: Target,
    trial: RefCell<Option<Trial>>,
    totals: RefCell<Totals>,
    label: Retained<NSTextField>,
}

define_class!(
    // SAFETY: AppKit owns view callbacks on the main thread. Selectors match NSResponder and NSWindowDelegate.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Session]
    struct Pad;

    unsafe impl NSObjectProtocol for Pad {}

    unsafe impl NSWindowDelegate for Pad {
        #[unsafe(method(windowDidResignKey:))]
        fn lost_focus(&self, _: &NSNotification) {
            self.cancel();
        }

        #[unsafe(method(windowWillClose:))]
        fn close(&self, _: &NSNotification) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }

    impl Pad {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool { true }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.isARepeat() {
                return;
            }
            match event.keyCode() {
                49 => self.toggle(), // Space
                53 => NSApplication::sharedApplication(self.mtm()).terminate(None), // Escape
                _ => {}
            }
        }

        #[unsafe(method(touchesBeganWithEvent:))]
        fn began(&self, event: &NSEvent) { self.observe(event); }

        #[unsafe(method(touchesMovedWithEvent:))]
        fn moved(&self, event: &NSEvent) { self.observe(event); }

        #[unsafe(method(touchesEndedWithEvent:))]
        fn ended(&self, event: &NSEvent) { self.observe(event); }

        #[unsafe(method(touchesCancelledWithEvent:))]
        fn cancelled(&self, _: &NSEvent) { self.cancel(); }
    }
);

impl Pad {
    fn toggle(&self) {
        let session = self.ivars();
        let mut active = session.trial.borrow_mut();
        if let Some(trial) = active.take() {
            let mut totals = session.totals.borrow_mut();
            totals.record(session.target, &trial);
            println!("{} · {}", session.name, totals.summary());
        } else {
            *active = Some(Trial::new());
        }
        drop(active);
        self.refresh();
    }

    fn cancel(&self) {
        if let Some(trial) = self.ivars().trial.borrow_mut().as_mut() {
            trial.cancel();
        }
        self.refresh();
    }

    fn observe(&self, event: &NSEvent) {
        if !self.window().is_some_and(|window| window.isKeyWindow()) {
            return;
        }
        let mut active = self.ivars().trial.borrow_mut();
        let Some(trial) = active.as_mut() else { return };
        let touches = event.touchesForView(self);
        let single = touches.anyObject().filter(|touch| {
            touches.count() == 1 && touch.r#type() == NSTouchType::Indirect && !touch.isResting()
        });
        if let Some(touch) = single {
            let point = touch.normalizedPosition();
            match touch.identity().downcast::<NSObject>() {
                Ok(id) => trial.touch(event.timestamp(), id, touch.phase(), point.x, point.y),
                Err(_) => trial.cancel(),
            }
        } else {
            trial.cancel();
        }
        drop(active);
        self.refresh();
    }

    fn refresh(&self) {
        let session = self.ivars();
        let prompt = match session.trial.borrow().as_ref() {
            None => "Return the pointer here, lift all fingers, then press Space to start.".into(),
            Some(trial) => format!("{}\nPress Space after lift to count this trial.", trial.status()),
        };
        let text = format!(
            "Focused · {}\n\n{prompt}\n\n{}\n\nEsc to quit",
            session.name,
            session.totals.borrow().summary()
        );
        session.label.setStringValue(&NSString::from_str(&text));
    }
}

pub fn run() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_default();
    let Some(target) = Target::parse(&name).filter(|_| args.next().is_none()) else {
        eprintln!("Usage: macos_trackpad left-up|left-down|right-up|right-down|center|crossing");
        std::process::exit(2);
    };
    let mtm = MainThreadMarker::new().expect("AppKit requires the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let frame = NSRect::new(NSPoint::default(), NSSize::new(580.0, 230.0));
    // SAFETY: Keep the window owned by Rust through the event loop, including close.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(ns_string!("Gliscor · Trackpad Preview"));
    let content = window.contentView().expect("window content view");
    let label = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
    label.setFrame(NSRect::new(NSPoint::new(24.0, 20.0), NSSize::new(532.0, 190.0)));
    content.addSubview(&label);
    let session = Session { name, target, label, trial: RefCell::default(), totals: RefCell::default() };
    let pad = Pad::alloc(mtm).set_ivars(session);
    // SAFETY: NSView's designated initializer takes a frame and returns the initialized subclass.
    let pad: Retained<Pad> = unsafe { msg_send![super(pad), initWithFrame: frame] };
    pad.setAllowedTouchTypes(NSTouchTypeMask::Indirect);
    pad.setWantsRestingTouches(true);
    content.addSubview(&pad);
    window.setDelegate(Some(ProtocolObject::from_ref(&*pad)));
    window.makeFirstResponder(Some(&pad));
    window.center();
    pad.refresh();
    window.makeKeyAndOrderFront(None);
    app.activate();
    app.run();
}
