use super::trial::{Target, Totals, Trial};
use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBackingStoreType, NSEvent,
    NSEventMask, NSTextField, NSTouchType, NSTouchTypeMask, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRunLoop,
    NSRunLoopCommonModes, NSSize, NSString, NSTimer,
};
use std::cell::RefCell;
use std::ptr::NonNull;

const OBSERVATION_SECONDS: f64 = 15.0;

fn schedule_timeout(timer: &NSTimer) {
    // Common modes keep the deadline active while AppKit tracks a window drag.
    // SAFETY: The timer is registered on its owning thread with Foundation's common modes.
    unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(timer, NSRunLoopCommonModes) };
}

struct Observer {
    start: f64,
    token: Retained<AnyObject>,
    timer: Retained<NSTimer>,
}

impl Drop for Observer {
    fn drop(&mut self) {
        self.timer.invalidate();
        // SAFETY: Each token comes from AppKit and has exactly one owner.
        unsafe { NSEvent::removeMonitor(&self.token) };
    }
}

struct Active {
    trial: Trial,
    observer: Option<Observer>,
}

struct Session {
    name: String,
    target: Target,
    active: RefCell<Option<Active>>,
    background: Option<RefCell<Totals>>,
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

    unsafe impl NSApplicationDelegate for Pad {
        #[unsafe(method(applicationWillTerminate:))]
        fn quitting(&self, _: &NSNotification) {
            self.ivars().active.take();
        }
    }

    unsafe impl NSWindowDelegate for Pad {
        #[unsafe(method(windowDidBecomeKey:))]
        fn regained_focus(&self, _: &NSNotification) {
            if self.observing() {
                self.finish();
            }
        }

        #[unsafe(method(windowDidResignKey:))]
        fn lost_focus(&self, _: &NSNotification) {
            self.cancel_focused();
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
                49 => self.toggle(false, event.timestamp()), // Space
                36 if self.ivars().background.is_some() => self.toggle(true, event.timestamp()), // Return
                53 => NSApplication::sharedApplication(self.mtm()).terminate(None), // Escape
                _ => {}
            }
        }

        #[unsafe(method(expire:))]
        fn expire(&self, timer: &NSTimer) {
            if self.is_current_timer(timer) {
                self.finish();
            }
        }

        #[unsafe(method(touchesBeganWithEvent:))]
        fn began(&self, event: &NSEvent) { self.observe(event, None); }

        #[unsafe(method(touchesMovedWithEvent:))]
        fn moved(&self, event: &NSEvent) { self.observe(event, None); }

        #[unsafe(method(touchesEndedWithEvent:))]
        fn ended(&self, event: &NSEvent) { self.observe(event, None); }

        #[unsafe(method(touchesCancelledWithEvent:))]
        fn cancelled(&self, _: &NSEvent) { self.cancel_focused(); }
    }
);

impl Pad {
    fn observing(&self) -> bool {
        self.ivars().active.borrow().as_ref().is_some_and(|active| active.observer.is_some())
    }

    fn is_current_timer(&self, timer: &NSTimer) -> bool {
        let current = self.ivars().active.borrow();
        let observer = current.as_ref().and_then(|active| active.observer.as_ref());
        observer.is_some_and(|o| std::ptr::eq(&*o.timer, timer))
    }

    fn monitor(&self, start: f64) -> Option<Observer> {
        let view = Weak::new(self);
        let callback = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit supplies a valid event on the main thread for this callback.
            let event = unsafe { event.as_ref() };
            if let Some(pad) = view.load() {
                pad.observe(event, Some(start));
            }
        });
        let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::Gesture, &callback)?;
        // SAFETY: expire: accepts one NSTimer and runs on this view's main run loop.
        let timer = unsafe {
            NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                OBSERVATION_SECONDS,
                self,
                objc2::sel!(expire:),
                None,
                false,
            )
        };
        schedule_timeout(&timer);
        Some(Observer { start, token, timer })
    }

    fn toggle(&self, background: bool, time: f64) {
        let session = self.ivars();
        if session.active.borrow().is_some() {
            return self.finish();
        }
        let observer = if background {
            let Some(monitor) = self.monitor(time) else {
                session.label.setStringValue(ns_string!("Observer unavailable. Esc to quit."));
                return;
            };
            Some(monitor)
        } else {
            None
        };
        session.active.replace(Some(Active { trial: Trial::new(), observer }));
        self.refresh();
    }

    fn finish(&self) {
        let session = self.ivars();
        let Some(Active { trial, observer }) = session.active.take() else { return };
        let (mode, totals) = if observer.is_some() {
            ("Background", session.background.as_ref().expect("comparison enabled"))
        } else {
            ("Focused", &session.totals)
        };
        drop(observer);
        totals.borrow_mut().record(session.target, &trial);
        println!("{mode} · {} · {}", session.name, totals.borrow().summary());
        self.refresh();
    }

    fn cancel_focused(&self) {
        if let Some(Active { trial, observer: None }) = self.ivars().active.borrow_mut().as_mut() {
            trial.cancel();
        }
        self.refresh();
    }

    fn observe(&self, event: &NSEvent, start: Option<f64>) {
        if start.is_none() && !self.window().is_some_and(|window| window.isKeyWindow()) {
            return;
        }
        let mut current = self.ivars().active.borrow_mut();
        let Some(Active { trial, observer }) = current.as_mut() else { return };
        // A queued event must still belong to the observation that installed its callback.
        if start != observer.as_ref().map(|o| o.start) || trial.finished() {
            return;
        }
        let touches = if let Some(start) = start {
            if !(start..start + OBSERVATION_SECONDS).contains(&event.timestamp()) {
                return;
            }
            event.allTouches()
        } else {
            event.touchesForView(self)
        };
        if let Some(touch) = touches.anyObject() {
            if touch.r#type() != NSTouchType::Indirect {
                trial.cancel();
            } else if trial.accepts(touches.count(), touch.isResting()) {
                let point = touch.normalizedPosition();
                match touch.identity().downcast::<NSObject>() {
                    Ok(id) => trial.touch(event.timestamp(), id, touch.phase(), point.x, point.y),
                    Err(_) => trial.cancel(),
                }
            }
        } else {
            trial.cancel();
        }
        let done = trial.finished();
        drop(current);
        if start.is_none() {
            self.refresh();
        } else if done {
            // The background prompt and totals stay unchanged until the trial ends.
            self.finish();
        }
    }

    fn refresh(&self) {
        let session = self.ivars();
        let prompt = match session.active.borrow().as_ref() {
            None if session.background.is_some() => {
                "Space for focused · Return for a 15-second background trial".into()
            }
            None => "Return the pointer here, lift all fingers, then press Space to start.".into(),
            Some(Active { observer: Some(_), .. }) => {
                "Switch apps and swipe once. Returning stops observation automatically.".into()
            }
            Some(active) => format!("{}\nPress Space after lift to count this trial.", active.trial.status()),
        };
        let mut text = format!(
            "{} · Esc to quit\n\n{prompt}\n\nFocused\n{}",
            session.name,
            session.totals.borrow().summary()
        );
        if let Some(background) = &session.background {
            text.push_str(&format!("\n\nBackground\n{}", background.borrow().summary()));
        }
        session.label.setStringValue(&NSString::from_str(&text));
    }
}

pub fn run() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_default();
    let mode = args.next();
    let compare = mode.as_deref() == Some("--compare");
    let Some(target) = Target::parse(&name).filter(|_| (mode.is_none() || compare) && args.next().is_none())
    else {
        eprintln!("Usage: macos_trackpad left-up|left-down|right-up|right-down|center|crossing [--compare]");
        std::process::exit(2);
    };
    let mtm = MainThreadMarker::new().expect("AppKit requires the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let frame = NSRect::new(NSPoint::default(), NSSize::new(620.0, 288.0));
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
    label.setFrame(NSRect::new(NSPoint::new(24.0, 20.0), NSSize::new(572.0, 248.0)));
    content.addSubview(&label);
    let session = Session {
        name,
        target,
        label,
        active: RefCell::default(),
        background: compare.then(RefCell::default),
        totals: RefCell::default(),
    };
    let pad = Pad::alloc(mtm).set_ivars(session);
    // SAFETY: NSView's designated initializer takes a frame and returns the initialized subclass.
    let pad: Retained<Pad> = unsafe { msg_send![super(pad), initWithFrame: frame] };
    pad.setAllowedTouchTypes(NSTouchTypeMask::Indirect);
    pad.setWantsRestingTouches(true);
    content.addSubview(&pad);
    app.setDelegate(Some(ProtocolObject::from_ref(&*pad)));
    window.setDelegate(Some(ProtocolObject::from_ref(&*pad)));
    window.makeFirstResponder(Some(&pad));
    window.center();
    pad.refresh();
    window.makeKeyAndOrderFront(None);
    app.activate();
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_is_scheduled_in_tracking_mode_and_removed_on_stop() {
        // Cargo runs tests off the main thread. Give this run loop a tracking mode
        // in its common set, as AppKit does for the application's main run loop.
        let run_loop = NSRunLoop::currentRunLoop().getCFRunLoop();
        let tracking = ns_string!("GliscorTestTrackingMode");
        run_loop.add_common_mode(Some(tracking.as_ref()));
        let callback = RcBlock::new(|_: NonNull<NSTimer>| {});
        // SAFETY: The empty callback captures no state and can run on any thread.
        let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(15.0, false, &callback) };
        schedule_timeout(&timer);
        let scheduled = || run_loop.contains_timer(Some((*timer).as_ref()), Some(tracking.as_ref()));
        assert!(scheduled());
        timer.invalidate();
        assert!(!scheduled());
    }
}
