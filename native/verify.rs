//! The fixture never calls load(), starts a device worker, or registers a tray icon.
use crate::editor::Editing;
use crate::gesture::{Frame, Touch};
use crate::{refresh, AppWindow, Desk, PhysicalPosition, PhysicalSize};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, LogicalSize, Timer, TimerMode};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

fn stroke(editor: &Editing, x: f32) {
    swipe(editor, x, 0.85, 0.35);
}

fn swipe(editor: &Editing, x: f32, start: f32, end: f32) {
    let mut state = editor.state.lock().unwrap();
    for y in [start, (start + end) / 2.0, end] {
        let frame = Frame { touches: vec![Touch { id: 1, x, y }], blocked: false };
        state.receive(Ok(frame), Instant::now());
    }
    state.receive(Ok(Frame::default()), Instant::now());
}

fn fixture(page: &str) -> Editing {
    let mut e = Editing { focused: true, ..Default::default() };
    e.state.lock().unwrap().view.status = "Touchpad connected";
    match page {
        "calibration" | "trial" => {
            e.act("calibrate", 0).unwrap();
            swipe(&e, 0.07, 0.78, 0.36);
            swipe(&e, 0.09, 0.25, 0.65);
            swipe(&e, 0.065, 0.58, 0.15);
            assert_eq!(e.snapshot().calibration.unwrap().samples.len(), 3);
            if page == "trial" {
                e.act("keep", 0).unwrap();
            }
        }
        "zones" | "shortcut" => {
            e.act("zones", 0).unwrap();
            e.act("binding", 3).unwrap();
            e.act("binding", 16).unwrap();
            e.act("corners", 0).unwrap();
            if page == "shortcut" {
                e.act("binding", 7).unwrap();
                e.act("key", 26).unwrap();
                e.act("shift", 0).unwrap();
            }
        }
        "settings" | "cursor" => {
            e.act("settings", 0).unwrap();
            if page == "cursor" {
                e.act("hold", 0).unwrap();
            }
        }
        "tray-keys" => e.modal = "tray-keys",
        "swipe" => {
            stroke(&e, 0.05);
            assert_eq!(e.snapshot().volume, Some(80));
        }
        "contact" | "multitouch" => {
            let mut state = e.state.lock().unwrap();
            let mut touches = vec![Touch { id: 1, x: 0.05, y: 0.37 }];
            if page == "multitouch" {
                touches.push(Touch { id: 2, x: 0.48, y: 0.69 });
            }
            state.receive(Ok(Frame { touches, blocked: false }), Instant::now());
        }
        "live" => {
            e.act("mode", 1).unwrap();
            let mut state = e.state.lock().unwrap();
            state.view.volume = Some(0);
            state.view.brightness = Some(70);
            state.view.muted = true;
        }
        "preview" | "contrast" | "help" => {
            if page == "help" {
                e.act("help", 0).unwrap();
            }
        }
        _ => unreachable!(),
    }
    e
}

fn click_at(ui: &AppWindow, x: f32, y: f32) {
    use slint::platform::{PointerEventButton, WindowEvent};
    let position = slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn test_controls(ui: &AppWindow, editor: &RefCell<Editing>, compact: bool, page: &str) {
    use slint::platform::{Key, WindowEvent};
    let click = |x, y| click_at(ui, x, y);
    if page == "tray-keys" {
        let (cx, cy) = if compact { (320.0, 245.0) } else { (460.0, 315.0) };
        let desk = ui.global::<Desk>();
        click(cx + 80.0, cy - 42.0);
        assert_eq!(desk.get_menu_slot(), 7);
        press_key(ui, Key::End);
        press_key(ui, Key::Return);
        assert_eq!((desk.get_show_key(), desk.get_pause_key()), (51, 16));
        click(cx - 110.0, cy + 41.0);
        assert_eq!(desk.get_menu_slot(), 8);
        press_key(ui, Key::End);
        press_key(ui, Key::Return);
        assert_eq!((desk.get_show_modifier(), desk.get_pause_modifier()), (1, 3));
        click(cx + 20.0, cy + 160.0);
        assert!(editor.borrow().modal.is_empty());
        assert_eq!(editor.borrow().background, crate::background::Mode::default());
        ui.window().dispatch_event(WindowEvent::PointerExited);
        return;
    }
    if page == "shortcut" {
        let (x, y) = if compact { (462.0, 266.0) } else { (602.0, 336.0) };
        for expected in ["Ctrl + Z", "Ctrl + Shift + Z"] {
            click(x, y);
            assert_eq!(ui.global::<Desk>().get_data().key_chord.as_str(), expected);
        }
        let field = if compact { 320.0 } else { 460.0 };
        click(field, y);
        assert_eq!(ui.global::<Desk>().get_menu_slot(), 5);
        press_key(ui, Key::End);
        press_key(ui, Key::Return);
        assert_eq!(editor.borrow().chord.unwrap().key, 0x7b);
        click(field - 130.0, y);
        assert_eq!(ui.global::<Desk>().get_menu_slot(), 4);
        press_key(ui, Key::End);
        press_key(ui, Key::Escape);
        assert!(editor.borrow().chord.unwrap().ctrl);
        assert_eq!(editor.borrow().modal, "top-key");
        assert!(editor.borrow().pending.is_none());
        ui.window().dispatch_event(WindowEvent::PointerExited);
        return;
    }
    let (x, y) = if compact { (560.0, 32.0) } else { (818.0, 38.0) };
    click(x, y);
    assert_eq!(editor.borrow().modal, "settings");
    // Use the text, not the small switch on its right.
    let (label_x, label_y) = if compact { (155.0, 158.0) } else { (300.0, 183.0) };
    click(label_x, label_y);
    assert!(editor.borrow().pending.unwrap().hold);
    click(10.0, 10.0);
    assert!(editor.borrow().modal.is_empty());
    assert!(editor.borrow().pending.is_none());
    let (label_x, label_y) = if compact { (540.0, 381.0) } else { (810.0, 504.0) };
    click(label_x, label_y);
    assert!(editor.borrow().pending.unwrap().left.reverse);
    click(label_x, label_y);
    assert!(editor.borrow().pending.is_none());
    let y = if compact { 347.0 } else { 462.0 };
    click(if compact { 170.0 } else { 195.0 }, y);
    assert!(editor.borrow().right);
    click(84.0, y);
    assert!(!editor.borrow().right);
    assert!(editor.borrow().pending.is_none());
    ui.window().dispatch_event(WindowEvent::PointerExited);
}

fn save_frame(ui: &AppWindow, page: &str, width: u32, height: u32) {
    let image = ui.window().take_snapshot().unwrap();
    assert_eq!((image.width(), image.height()), (width, height));
    let file = std::fs::File::create(format!("captures/{page}-{width}.png")).unwrap();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(image.as_bytes()).unwrap();
}

fn press_key(ui: &AppWindow, text: impl Into<slint::SharedString>) {
    use slint::platform::WindowEvent;
    let text = text.into();
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text });
}

fn exercise_picker(ui: &AppWindow, editor: &RefCell<Editing>, width: u32, height: u32, step: usize) {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    let desk = ui.global::<Desk>();
    let (x, y) = if width == 640 { (77.0, 257.0) } else { (104.0, 336.0) };
    let button = PointerEventButton::Left;
    let capture = |name| save_frame(ui, name, width, height);
    match step {
        0 => {
            ui.window().set_size(LogicalSize::new(width as f32, height as f32));
            desk.set_contrast(false);
            desk.set_still(true);
            let e = fixture("preview");
            {
                let mut state = e.state.lock().unwrap();
                state.view.volume = Some(28);
                state.view.brightness = Some(82);
            }
            *editor.borrow_mut() = e;
            refresh(ui, &editor.borrow());
        }
        1 => {
            let position = slint::LogicalPosition::new(x, y);
            assert_eq!(desk.get_left_level(), 28);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            capture("picker-hover");
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
            capture("picker-pressed");
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
            capture("picker-open");
            assert!(editor.borrow().modal.is_empty());
            press_key(ui, Key::DownArrow);
            capture("picker-highlight");
            assert!(editor.borrow().pending.is_none());
            assert_eq!(desk.get_left_level(), 28);
            press_key(ui, Key::Escape);
            assert!(!ui.invoke_dismiss_picker());
            assert!(editor.borrow().pending.is_none());

            // Escape must restore focus. Confirming Volume again is a no-op.
            press_key(ui, Key::Return);
            press_key(ui, Key::Return);
            assert!(editor.borrow().pending.is_none());
            assert_eq!(desk.get_left_level(), 28);
        }
        2 => {
            // Start on a fresh event-loop tick, after encoding the menu images.
            // Winit also reads the Windows animation setting. Override only the
            // verifier's Slint context, never the desktop or the host setting.
            let context = i_slint_core::SlintContext::current().unwrap();
            println!("Picker {width}x{height}, starting motion {:?}", context.motion_preference());
            context.set_motion_preference(i_slint_core::MotionPreference::NoPreference);
            desk.set_still(false);
            // The second row changes the meter immediately and animates only the wave.
            press_key(ui, Key::Return);
            press_key(ui, Key::DownArrow);
            assert!(editor.borrow().pending.is_none());
            let selected = Instant::now();
            press_key(ui, Key::Return);
            let first_ms = selected.elapsed().as_millis();
            assert_eq!(desk.get_left_level(), 82);
            assert!(editor.borrow().pending.is_some());
            let weak = ui.as_weak();
            Timer::single_shot(Duration::from_millis(80), move || {
                let moving_ms = selected.elapsed().as_millis();
                save_frame(&weak.upgrade().unwrap(), "picker-moving", width, height);
                std::fs::write(
                    format!("captures/picker-{width}.csv"),
                    format!("frame,ms_after_key\nstart,{first_ms}\nmoving,{moving_ms}\n"),
                )
                .unwrap();
            });
            capture("picker-start");
        }
        3 => {} // Leave more than one animation duration before checking the endpoint.
        4 => {
            capture("picker-settled");
            desk.set_still(true);
            press_key(ui, "v");
            assert_eq!(desk.get_left_level(), 28);
            assert!(editor.borrow().pending.is_none());
            capture("picker-reduced");
            press_key(ui, "d");
            assert_eq!(desk.get_left_level(), -1);
            press_key(ui, Key::Home);
            assert!(editor.borrow().pending.is_none());

            let position = slint::LogicalPosition::new(width as f32 - x, y);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
            capture("picker-right");
            assert!(editor.borrow().right);
            assert!(editor.borrow().modal.is_empty());
            assert!(ui.invoke_dismiss_picker());
            assert!(editor.borrow().pending.is_none());

            // Click Volume in the first row of the right menu. A wrong
            // anchor or row hit box must not silently edit the other edge.
            press_key(ui, Key::Return);
            let position = slint::LogicalPosition::new(width as f32 - x, y + 34.0);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            capture("picker-point");
            assert!(editor.borrow().pending.is_none());
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
            assert_eq!((desk.get_left_level(), desk.get_right_level()), (28, 28));
            assert!(editor.borrow().pending.is_some());
            assert!(!ui.invoke_dismiss_picker());

            // Drag directly into the second row without releasing on the field.
            let position = slint::LogicalPosition::new(width as f32 - x, y);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
            let position = slint::LogicalPosition::new(width as f32 - x, y + 62.0);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            assert_eq!(desk.get_right_level(), 28);
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
            assert_eq!((desk.get_left_level(), desk.get_right_level()), (28, 82));
            assert!(editor.borrow().pending.is_none());
            assert!(!ui.invoke_dismiss_picker());
            ui.window().dispatch_event(WindowEvent::PointerExited);
        }
        _ => unreachable!(),
    }
}

// Drive actual hit boxes through saving and switching mode. No storage or
// device workers exist in capture mode. Let popup focus settle between steps.
fn exercise_zones(ui: &AppWindow, editor: &RefCell<Editing>, compact: bool, step: usize) {
    use crate::gesture::zones::{Binding, Media};
    let desk = ui.global::<Desk>();
    let click = |x, y| click_at(ui, x, y);
    let play = Binding::Media(Media::PlayPause);
    match step {
        0 => {
            let (w, h) = if compact { (640.0, 490.0) } else { (920.0, 630.0) };
            ui.window().set_size(LogicalSize::new(w, h));
            *editor.borrow_mut() = fixture("preview");
            refresh(ui, &editor.borrow());
        }
        1 => {
            if compact {
                click(450.0, 465.0)
            } else {
                click(715.0, 600.0)
            }
            assert!(editor.borrow().snapshot().zones.is_some());
            if compact {
                click(86.0, 412.0)
            } else {
                click(110.0, 536.0)
            }
            assert_eq!(desk.get_menu_slot(), 0);
        }
        2 => {
            // Fifth row in the Top popup, anchored above its field.
            if compact {
                click(86.0, 302.0)
            } else {
                click(110.0, 420.0)
            }
            assert_eq!(editor.borrow().snapshot().zones.unwrap().options.top, play);
            if compact {
                click(236.0, 412.0)
            } else {
                click(340.0, 536.0)
            }
            assert_eq!(desk.get_menu_slot(), 1);
        }
        3 => {
            press_key(ui, slint::platform::Key::End);
            // The same outer Escape handler as the Winit window.
            assert!(ui.invoke_dismiss_picker());
        }
        4 => {
            assert!(!ui.invoke_dismiss_picker());
            let z = editor.borrow().snapshot().zones.unwrap().options;
            assert_eq!(z.top, play);
            assert_eq!(z.bottom, Binding::default());
            if compact {
                click(320.0, 349.0)
            } else {
                click(480.0, 464.0)
            }
            assert!(editor.borrow().snapshot().zones.unwrap().options.corners);
            if compact {
                click(565.0, 349.0)
            } else {
                click(830.0, 464.0)
            }
            assert_eq!(editor.borrow().pending.unwrap().zones.top, play);
            assert!(!editor.borrow().snapshot().live);
        }
        5 => {
            if compact {
                click(560.0, 465.0)
            } else {
                click(830.0, 600.0)
            }
            assert_eq!(editor.borrow().snapshot().settings.zones.top, play);
            if compact {
                click(490.0, 32.0)
            } else {
                click(740.0, 38.0)
            }
            let v = editor.borrow().snapshot();
            assert!(v.live);
            assert_eq!(v.layout.unwrap().options.top, play);
            assert_eq!((desk.get_left_level(), desk.get_right_level()), (-2, -2));
            assert!(desk.get_note().as_str().contains("corner"));
            // The boundary handle follows a draft. Live rails describe the
            // applied settings until Apply, even on the next input sample.
            {
                let mut e = editor.borrow_mut();
                e.act("width", 20).unwrap();
                e.act("reverse", 0).unwrap();
            }
            ui.invoke_sample(true);
            let data = desk.get_data();
            assert_eq!((data.left.width_pct, data.left.applied_width), (20, 12));
            assert!(data.reverse && !data.left.reversed);

            // Drive the shared recognizer without launching an output worker.
            let state = editor.borrow().state.clone();
            for x in [0.30, 0.50] {
                let frame = Frame { touches: vec![Touch { id: 1, x, y: 0.05 }], blocked: false };
                state.lock().unwrap().receive(Ok(frame), Instant::now());
            }
            {
                let rt = state.lock().unwrap();
                let map = rt.view.layout.as_ref().unwrap();
                assert_eq!(map.media.unwrap().command, crate::gesture::zones::Command::PlayPause);
                assert_eq!(rt.view.command_error, Some("No active window for this action."));
            }
            ui.invoke_sample(true);
            assert_eq!(desk.get_error().as_str(), "No active window for this action.");
            assert!(desk.get_zone_note().is_empty());

            // Exercise the same dispatch and presentation callbacks as the tray
            // and toolbar. Pausing restores the draft without saving it.
            desk.invoke_act("pause".into(), 0);
            assert!(!desk.get_data().live && desk.get_data().changed);
            assert!(desk.get_error().is_empty());
            assert_eq!((desk.get_left_level(), desk.get_right_level()), (50, 50));
            desk.invoke_act("discard".into(), 0);
            desk.invoke_act("left-action".into(), 2);
            desk.invoke_act("right-action".into(), 2);
            desk.invoke_act("apply".into(), 0);
            desk.invoke_act("mode".into(), 1);
            assert!(desk.get_data().live && desk.get_data().corners);
            assert!(desk.get_note().as_str().contains("16%"));
            assert_eq!((desk.get_left_level(), desk.get_right_level()), (-1, -1));
            ui.window().dispatch_event(slint::platform::WindowEvent::PointerExited);
        }
        _ => unreachable!(),
    }
}

type WindowFrame = (PhysicalPosition<i32>, PhysicalSize<u32>);
const PLACEMENT_TIMEOUT: Duration = Duration::from_secs(5);

fn placement_ready(elapsed: Duration, actual: Option<WindowFrame>, expected: Option<WindowFrame>) -> bool {
    if elapsed < PLACEMENT_TIMEOUT && (actual.is_none() || actual != expected) {
        return false;
    }
    let (outer, inner) = actual.expect("native window position before capture");
    let (position, size) = expected.expect("startup monitor work area");
    assert_eq!(outer, position, "initial window position");
    assert_eq!(inner, size, "initial window size");
    true
}

pub fn capture(ui: AppWindow, editor: Rc<RefCell<Editing>>) -> Result<(), Box<dyn std::error::Error>> {
    let pages = [
        "preview",
        "swipe",
        "calibration",
        "zones",
        "settings",
        "cursor",
        "live",
        "help",
        "trial",
        "shortcut",
        "tray-keys",
        "contact",
        "multitouch",
        "contrast",
    ];
    std::fs::create_dir_all("captures")?;
    // Start away from the target position. A coincidentally centered Windows
    // cascade must not hide a missing first-draw placement.
    ui.window().set_position(slint::PhysicalPosition::new(0, 0));
    ui.show()?;
    let shown = Instant::now();
    ui.global::<Desk>().set_still(true);
    let weak = ui.as_weak();
    let timer = Timer::default();
    let mut index = 0;
    let mut checking = false;
    timer.start(TimerMode::Repeated, Duration::from_millis(220), move || {
        let ui = weak.upgrade().unwrap();
        if index == 0 && !checking {
            // The first timer tick can precede the redraw that places the window.
            // Leave the frame and fixture untouched until Windows reports the exact fit.
            let (actual, expected) = ui
                .window()
                .with_winit_window(|window| {
                    let actual = window.outer_position().ok().map(|pos| (pos, window.inner_size()));
                    (actual, crate::initial_frame(window))
                })
                .unwrap_or_default();
            if !placement_ready(shown.elapsed(), actual, expected) {
                return;
            }
        }
        if index >= pages.len() * 2 {
            let frame = index - pages.len() * 2;
            const PICKER: usize = 5;
            const ZONES: usize = 6;
            if frame < PICKER * 2 {
                let (width, height) = if frame < PICKER { (920, 630) } else { (640, 490) };
                exercise_picker(&ui, &editor, width, height, frame % PICKER);
            } else {
                let step = frame - PICKER * 2;
                exercise_zones(&ui, &editor, step >= ZONES, step % ZONES);
                if step + 1 == ZONES * 2 {
                    slint::quit_event_loop().unwrap();
                }
            }
            index += 1;
            return;
        }
        // Exercise focus last. A focused toolbar control remains focused
        // across resizes and must not appear in ordinary Preview references.
        let normal = pages.len() - 1;
        let contrast = index >= normal * 2;
        let page = if contrast { "contrast" } else { pages[index % normal] };
        let (width, height) = if index < normal || index == normal * 2 { (920, 630) } else { (640, 490) };
        if !checking {
            ui.window().set_size(LogicalSize::new(width as f32, height as f32));
            ui.global::<Desk>().set_contrast(page == "contrast");
            if matches!(page, "settings" | "cursor" | "help" | "shortcut" | "tray-keys") {
                let background = fixture(if page == "shortcut" { "zones" } else { "preview" });
                refresh(&ui, &background);
            }
            if page == "tray-keys" {
                crate::desktop::draft(&ui, crate::background::Mode::default());
            }
            *editor.borrow_mut() = fixture(page);
            refresh(&ui, &editor.borrow());
            checking = true;
            return;
        }
        if page == "contrast" {
            ui.invoke_focus_settings();
        }
        if page == "trial" {
            assert_eq!(ui.global::<Desk>().get_note().as_str(), "Previewing unsaved changes.");
        }
        save_frame(&ui, page, width, height);
        if matches!(page, "preview" | "shortcut" | "tray-keys") {
            test_controls(&ui, &editor, width == 640, page);
        }
        checking = false;
        index += 1;
    });
    slint::run_event_loop()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::{
        zones::{Binding, Media, Shortcut},
        Action, Settings,
    };
    use crate::ContactWake;

    fn frame(x: i32, y: i32, width: u32, height: u32) -> WindowFrame {
        (PhysicalPosition::new(x, y), PhysicalSize::new(width, height))
    }

    #[test]
    fn capture_waits_for_the_first_redraw_and_exact_size() {
        let target = Some(frame(44, 25, 920, 630));
        let tick = Duration::from_millis(220);
        assert!(!placement_ready(tick, Some(frame(0, 0, 920, 630)), target));
        assert!(!placement_ready(tick * 2, Some(frame(44, 25, 920, 629)), target));
        assert!(placement_ready(tick * 3, target, target));
        assert!(placement_ready(tick, target, target));
    }

    #[test]
    fn missing_frame_or_monitor_is_never_a_match() {
        let target = Some(frame(0, 0, 640, 490));
        assert!(!placement_ready(Duration::ZERO, None, None));
        assert!(!placement_ready(Duration::ZERO, target, None));
        assert!(!placement_ready(PLACEMENT_TIMEOUT - Duration::from_millis(1), None, target));
        assert!(placement_ready(PLACEMENT_TIMEOUT, target, target));
    }

    #[test]
    #[should_panic(expected = "initial window position")]
    fn capture_rejects_a_one_pixel_offset_at_the_deadline() {
        placement_ready(PLACEMENT_TIMEOUT, Some(frame(44, 24, 920, 630)), Some(frame(44, 25, 920, 630)));
    }

    #[test]
    #[should_panic(expected = "initial window size")]
    fn capture_rejects_a_one_pixel_size_error_after_the_deadline() {
        let late = PLACEMENT_TIMEOUT + Duration::from_millis(1);
        placement_ready(late, Some(frame(44, 25, 919, 630)), Some(frame(44, 25, 920, 630)));
    }

    #[test]
    #[should_panic(expected = "native window position before capture")]
    fn capture_times_out_if_the_frame_never_appears() {
        placement_ready(PLACEMENT_TIMEOUT, None, None);
    }

    #[test]
    #[should_panic(expected = "startup monitor work area")]
    fn capture_times_out_if_the_work_area_is_unavailable() {
        placement_ready(PLACEMENT_TIMEOUT, Some(frame(0, 0, 640, 490)), None);
    }

    #[test]
    fn contact_wakes_once_per_transition_and_first_level() {
        let mut wake = ContactWake::default();
        assert!(!wake.observe(0, None, None));
        assert!(wake.observe(1, None, Some(0)));
        assert!(!wake.observe(1, None, Some(0)));
        assert!(wake.observe(1, Some(0), Some(0)));
        for value in 1..=100 {
            assert!(!wake.observe(1, Some(value), Some(0)));
        }
        assert!(wake.observe(2, Some(100), Some(0)));
        assert!(!wake.observe(2, Some(100), Some(1)));
        assert!(wake.observe(0, None, None));
        assert!(wake.observe(1, Some(100), Some(0)));
        assert!(wake.observe(1, Some(100), Some(1)));
    }

    #[test]
    fn linking_keeps_actions_and_swap_keeps_tuning() {
        let mut e = Editing::default();
        e.act("width", 17).unwrap();
        e.act("link", 0).unwrap();
        e.act("speed", 5).unwrap();
        let s = e.pending.unwrap();
        assert_eq!((s.right.width, s.right.sensitivity, s.right.action), (17, 5, Action::Brightness));
        e.act("link", 0).unwrap();
        e.act("right-width", 8).unwrap();
        e.act("swap", 0).unwrap();
        let s = e.pending.unwrap();
        assert_eq!((s.left.width, s.right.width, s.left.action), (17, 8, Action::Brightness));
        e.act("discard", 0).unwrap();
        assert_eq!(e.snapshot().settings, Settings::default());
        assert!(e.snapshot().preview.is_none());
    }

    #[test]
    fn abandon_drag_and_cancel_dialog_restore_existing_draft() {
        let mut e = fixture("preview");
        e.act("width", 16).unwrap();
        let draft = e.pending;
        e.act("drag", 1).unwrap();
        e.act("move", 100).unwrap();
        assert_eq!(e.pending.unwrap().right.width, 22);
        e.focus(false);
        e.act("move", 6).unwrap();
        assert_eq!(e.pending, draft);
        e.act("settings", 0).unwrap();
        e.act("hold", 0).unwrap();
        e.act("r-delay", 500).unwrap();
        e.act("cancel", 0).unwrap();
        assert_eq!(e.snapshot().preview, draft);
        assert_eq!(e.pending, draft);
    }

    #[test]
    fn zones_clear_corners_when_the_last_horizontal_assignment_is_removed() {
        let mut e = fixture("zones");
        e.act("binding", 10).unwrap();
        assert!(e.snapshot().zones.unwrap().options.corners);
        let before = e.snapshot().zones.unwrap().options;
        for invalid in [-1, 8, 18, 23, 33, 40] {
            assert!(e.act("binding", invalid).is_err());
            assert_eq!(e.snapshot().zones.unwrap().options, before);
        }
        e.act("binding", 0).unwrap();
        assert!(e.snapshot().zones.unwrap().options.is_empty());
        e.act("binding", 14).unwrap();
        assert!(!e.snapshot().zones.unwrap().options.corners);
        e.act("corners", 0).unwrap();
        e.act("binding", 17).unwrap();
        e.act("clear-key", 0).unwrap();
        assert!(e.snapshot().zones.unwrap().options.is_empty());
    }

    #[test]
    fn every_zone_assignment_survives_keep_apply_and_reopening() {
        for (index, expected) in [
            (0, Binding::default()),
            (1, Binding::Level(Action::Volume)),
            (2, Binding::Level(Action::Brightness)),
            (3, Binding::Media(Media::Tracks)),
            (4, Binding::Media(Media::PlayPause)),
            (5, Binding::Media(Media::Mute)),
            (6, Binding::Media(Media::Seek)),
        ] {
            let mut e = fixture("zones");
            e.act("binding", index).unwrap();
            e.act("binding", 10 + index).unwrap();
            e.act("binding", 21).unwrap();
            e.act("binding", 32).unwrap();
            e.act("keep", 0).unwrap();
            let draft = e.pending.unwrap();
            assert_eq!(draft.zones.top, expected);
            assert_eq!(draft.zones.bottom, expected);
            assert_eq!(draft.zones.lower_left, Action::Volume);
            assert_eq!(draft.zones.lower_right, Action::Brightness);
            assert!(e.snapshot().can_save_zones(draft.zones));
            assert!(e.snapshot().settings.zones.is_empty());
            e.act("apply", 0).unwrap();
            e.act("zones", 0).unwrap();
            assert_eq!(e.snapshot().zones.unwrap().options, draft.zones);
        }
    }

    #[test]
    fn a_drag_cannot_be_committed_or_redirected_before_release() {
        let mut e = fixture("preview");
        e.act("drag", 1).unwrap();
        e.act("move", 20).unwrap();
        for name in ["apply", "side", "settings", "zones", "left-action"] {
            e.act(name, 0).unwrap();
            assert!(e.right && e.modal.is_empty() && !e.snapshot().in_guide());
        }
        e.act("pause", 0).unwrap();
        assert!(e.drag.is_none() && e.pending.is_none());
        assert_eq!(e.snapshot().settings, Settings::default());
        assert!(e.snapshot().preview.is_none());
    }

    #[test]
    fn cancelling_the_second_calibration_or_preferences_returns_to_the_first_result() {
        let mut e = fixture("trial");
        let first = e.trial;
        let draft = e.pending;
        e.act("other", 0).unwrap();
        assert!(e.right);
        e.act("cancel", 0).unwrap();
        assert!(!e.right);
        e.act("settings", 0).unwrap();
        e.act("hold", 0).unwrap();
        e.act("cancel", 0).unwrap();
        assert_eq!(e.trial, first);
        assert_eq!(e.pending, draft);
    }

    #[test]
    fn zones_require_keep_and_apply_and_never_commit_on_blur() {
        let mut e = fixture("zones");
        e.focus(false);
        assert!(e.snapshot().zones.is_none());
        assert!(e.snapshot().settings.zones.is_empty());
        let mut e = fixture("zones");
        e.act("shortcut", 1).unwrap();
        let key = Shortcut { ctrl: true, alt: false, shift: true, key: b'Z' };
        assert!(e.shortcut(Shortcut { alt: true, ..key }).is_err());
        e.shortcut(key).unwrap();
        e.act("keep", 0).unwrap();
        e.act("mode", 1).unwrap();
        assert!(!e.snapshot().live);
        assert_eq!(e.pending.unwrap().zones.top, Binding::Media(Media::Tracks));
        e.act("apply", 0).unwrap();
        assert_eq!(e.snapshot().settings.zones.bottom, Binding::Shortcut { shortcut: key });
        e.act("mode", 1).unwrap();
        assert!(e.snapshot().live);
        e.act("pause", 0).unwrap();
        assert!(!e.snapshot().live);
    }

    #[test]
    fn one_stroke_cannot_finish_calibration_and_complete_samples_stay_in_preview() {
        let mut e = fixture("preview");
        assert!(e.act("calibrate", 0).is_ok());
        stroke(&e, 0.06);
        assert!(e.act("keep", 0).is_err());
        stroke(&e, 0.08);
        stroke(&e, 0.09);
        e.act("keep", 0).unwrap();
        let s = e.snapshot();
        assert_eq!(s.settings.left.width, 12);
        assert_eq!(s.preview.unwrap().left.width, 9);
        assert!(!s.live);
    }

    #[test]
    fn shortcuts_require_confirmation_and_cancel_preserves_the_zone() {
        let mut e = fixture("shortcut");
        let before = e.snapshot().zones.unwrap().options;
        assert_eq!(e.chord.unwrap().key, b'Z');
        assert!(e.chord.unwrap().shift);
        e.act("cancel", 0).unwrap();
        assert_eq!(e.snapshot().zones.unwrap().options, before);
        e.act("binding", 7).unwrap();
        assert!(e.act("confirm-key", 0).is_err());
        e.act("modifier", 1).unwrap();
        e.act("key", 44).unwrap(); // Alt+F4
        assert!(e.act("confirm-key", 0).is_err());
        e.act("key", 45).unwrap();
        e.act("confirm-key", 0).unwrap();
        e.act("shortcut", 0).unwrap();
        assert_eq!(e.chord.unwrap().key, 0x74);
        e.act("clear-key", 0).unwrap();
        assert_eq!(e.snapshot().zones.unwrap().options.top, Binding::Level(Action::Off));
    }

    #[test]
    fn reselecting_an_action_keeps_the_trial_and_its_draft() {
        let mut e = fixture("trial");
        let draft = e.pending.unwrap();
        for (name, action) in [("right-action", 1), ("left-action", 0)] {
            e.act(name, action).unwrap();
            assert_eq!(e.right, name == "right-action");
            assert!(e.trial.is_some());
            assert_eq!(e.snapshot().preview, Some(draft));
        }
        e.act("left-action", 2).unwrap();
        assert!(e.trial.is_none());
        assert_eq!(e.pending.unwrap().left.action, Action::Off);
    }

    #[test]
    fn linked_picker_changes_only_one_assignment_and_rejects_bad_indices() {
        let mut e = fixture("preview");
        e.act("link", 0).unwrap();
        let before = e.pending.unwrap();
        for index in [-1, 3, i32::MAX] {
            assert!(e.act("right-action", index).is_err());
            assert_eq!(e.pending, Some(before));
        }
        e.act("right-action", 0).unwrap();
        let next = e.pending.unwrap();
        assert!(next.linked);
        assert_eq!(next.left, before.left);
        assert_eq!(next.right.action, Action::Volume);
        assert_eq!(e.snapshot().settings, Settings::default());
    }

    #[test]
    fn live_assignment_waits_for_apply() {
        let mut e = fixture("live");
        e.act("left-action", 1).unwrap();
        assert_eq!(e.pending.unwrap().left.action, Action::Brightness);
        assert_eq!(e.state.lock().unwrap().gesture_settings().left.action, Action::Volume);
        e.act("apply", 0).unwrap();
        assert_eq!(e.state.lock().unwrap().gesture_settings().left.action, Action::Brightness);
    }

    #[test]
    fn calibration_strip_stays_at_the_measured_width_when_target_is_invalid() {
        use crate::editor::{calibration_width, propose};
        let mut e = fixture("calibration");
        for points in [10, 0, -1, 1, 50, 51] {
            e.act("points", points).unwrap();
            let v = e.snapshot();
            let guide = v.calibration.unwrap();
            assert_eq!(calibration_width(&guide), Some(9));
            assert_eq!(propose(&guide, v.settings, e.points).is_some(), (1..=50).contains(&points));
        }
        let mut incomplete = e.snapshot().calibration.unwrap();
        for count in (0..3).rev() {
            incomplete.samples.truncate(count);
            assert_eq!(calibration_width(&incomplete), None);
            assert!(propose(&incomplete, Settings::default(), 10).is_none());
        }
    }

    #[test]
    fn calibrating_both_sides_keeps_the_first_draft() {
        let mut e = fixture("trial");
        let left = e.pending.unwrap().left;
        assert_eq!((left.width, left.sensitivity), (9, 1));
        e.act("other", 0).unwrap();
        for x in [0.93, 0.94, 0.95] {
            stroke(&e, x);
        }
        e.act("points", 0).unwrap();
        assert!(e.act("keep", 0).is_err());
        e.act("points", 10).unwrap();
        e.act("keep", 0).unwrap();
        assert!(e.both);
        assert_eq!(e.pending.unwrap().left, left);
        assert_eq!(e.pending.unwrap().right.width, 7);
        assert_eq!(e.snapshot().settings, Settings::default());
        e.act("done", 0).unwrap();
        assert!(e.trial.is_none());
    }

    #[test]
    fn failed_pause_keeps_the_displayed_draft_active_in_preview() {
        use crate::{config, editor::Storage};
        let path = std::env::temp_dir().join(format!("gliscor-draft-{}", std::process::id()));
        std::fs::File::create_new(&path).unwrap();
        let file = config::Config::new(path.join("settings.json"));
        let mut e = fixture("live");
        e.state.lock().unwrap().view.settings.remember_live = true;
        e.storage = Some(Storage { file, program: config::sign_in_program().unwrap() });
        e.act("width", 18).unwrap();
        let error = e.act("pause", 0).unwrap_err();
        std::fs::remove_file(path).unwrap();
        assert!(error.contains("Could not save the startup mode"));
        let snapshot = e.snapshot();
        assert!(!snapshot.live);
        assert!(snapshot.error.is_some());
        assert_eq!(snapshot.settings.left.width, 12);
        assert_eq!(snapshot.preview, e.pending);
        assert_eq!(e.state.lock().unwrap().gesture_settings().left.width, 18);
    }

    #[test]
    fn retrying_pause_replaces_a_failed_startup_write_and_preserves_the_guide() {
        use crate::{config, editor::Storage};
        let temp = std::env::temp_dir().join(format!("gliscor-pause-{}", std::process::id()));
        std::fs::File::create_new(&temp).unwrap();
        let file = config::Config::new(temp.join("settings.json"));
        let mut e = fixture("live");
        e.state.lock().unwrap().view.settings.remember_live = true;
        e.storage = Some(Storage { file, program: config::sign_in_program().unwrap() });
        assert!(e.act("pause", 0).is_err());
        assert!(!e.snapshot().live);
        std::fs::remove_file(&temp).unwrap();
        e.act("calibrate", 0).unwrap();
        e.act("pause", 0).unwrap();
        assert!(e.snapshot().calibration.is_some());
        assert!(e.snapshot().error.is_none());
        let saved = e.storage.unwrap().file.load().unwrap();
        assert!(saved.0.remember_live && !saved.1);
        std::fs::remove_file(temp.join("settings.json")).unwrap();
        std::fs::remove_dir(temp).unwrap();
    }

    #[test]
    fn pause_does_not_apply_a_live_draft() {
        let mut e = fixture("live");
        e.act("width", 18).unwrap();
        assert!(e.snapshot().preview.is_none());
        e.act("pause", 0).unwrap();
        assert_eq!(e.snapshot().preview.unwrap().left.width, 18);
        assert_eq!(e.snapshot().settings.left.width, 12);
    }
}
