//! Exercise the normal Preview builder in WKWebView without adding a test
//! command, global listener or automation permission to the shipped app.

#[cfg(all(target_os = "macos", feature = "desktop"))]
use std::time::{Duration, Instant};

#[cfg(all(target_os = "macos", feature = "desktop"))]
#[path = "../src/simulated.rs"]
mod simulated;

#[cfg(all(target_os = "macos", feature = "desktop"))]
fn main() {
    use tauri::Manager;

    simulated::builder()
        .setup(|app| {
            let window = app.get_webview_window("main").expect("missing Preview window");
            std::thread::spawn(move || {
                if let Err(error) = check(&window) {
                    eprintln!("WKWebView Preview failed: {error}");
                    window.app_handle().exit(1);
                    return;
                }
                println!("Gliscor WKWebView replay passed");
                if let Err(error) = window.close() {
                    eprintln!("Could not close Preview: {error}");
                    window.app_handle().exit(1);
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("could not launch the macOS Preview check");
}

#[cfg(all(target_os = "macos", feature = "desktop"))]
fn wait_for(
    script: &str,
    timeout: Duration,
    mut submit: impl FnMut(std::sync::mpsc::Sender<String>) -> tauri::Result<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = Instant::now() + timeout;
    let mut last = String::new();
    while Instant::now() < deadline {
        // Navigation can drop a callback. Retry only read-only predicates, with
        // a new channel so late replies cannot satisfy a later attempt.
        let (send, recv) = std::sync::mpsc::channel();
        submit(send)?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if let Ok(value) = recv.recv_timeout(remaining.min(Duration::from_secs(3))) {
            if value == "true" {
                return Ok(());
            }
            last = value;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(Duration::from_millis(100)));
    }
    Err(format!("Timed out waiting for {script}. Last reply {last:?}").into())
}

#[cfg(all(target_os = "macos", feature = "desktop"))]
fn check(window: &tauri::WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    let wait = |script: &str| {
        wait_for(script, Duration::from_secs(15), |send| {
            window.eval_with_callback(script, move |value| {
                let _ = send.send(value);
            })
        })
    };
    wait("document.querySelector('.status')?.textContent === 'Simulated Preview'")?;
    // The runner gave the titled window only 602 points of content height.
    // Reserve the full 630 for WKWebView in this test process.
    window.set_decorations(false)?;
    window.set_size(tauri::LogicalSize::new(920.0, 630.0))?;
    window.center()?;
    window.set_focus()?;
    window.eval(
        r#"window.previewReady = (width, height, level) => {
          const button = document.querySelector('header .key');
          const meters = [...document.querySelectorAll('.channel output')].map(el => el.textContent);
          if (!button) return { missingButton: true, meters };
          const unexpected = document.querySelector('.mode, .contact, [aria-label="Windows settings"]');
          const rect = button.getBoundingClientRect();
          const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
          const scroll = document.documentElement.scrollWidth;
          const opacity = getComputedStyle(button).opacity;
          if (!button.disabled && !unexpected && !document.hidden && opacity !== '0' &&
              innerWidth === width && innerHeight === height && button.contains(hit) && scroll <= width &&
              meters.length === 2 && meters[0] === level + '%' && meters[1] === '50%') return true;
          return {
            width: innerWidth, height: innerHeight, available: screen.availHeight,
            scroll, meters, hidden: document.hidden,
            disabled: button.disabled, opacity, hit: hit?.tagName, inside: button.contains(hit),
            unexpected: unexpected?.className
          };
        };"#,
    )?;
    wait("window.previewReady(920, 630, 50)")?;
    window.eval("document.querySelector('header .key').focus()")?;
    wait("document.activeElement === document.querySelector('header .key')")?;
    window.eval("document.querySelector('header .key').click()")?;
    wait("window.previewReady(920, 630, 80)")?;
    window.set_size(tauri::LogicalSize::new(640.0, 490.0))?;
    wait("window.previewReady(640, 490, 80)")?;
    window.eval("document.querySelector('.direction input').click()")?;
    wait("document.querySelector('.direction input').checked")?;
    window.eval("document.querySelector('header .key').click()")?;
    wait("window.previewReady(640, 490, 20)")?;
    Ok(())
}

#[cfg(not(all(target_os = "macos", feature = "desktop")))]
fn main() {
    panic!("The WKWebView check requires macOS with the desktop feature");
}

#[cfg(all(test, target_os = "macos", feature = "desktop"))]
mod tests {
    use super::*;

    #[test]
    fn retries_a_dropped_callback_and_a_false_result_before_success() {
        let mut attempts = 0;
        wait_for("ready", Duration::from_secs(5), |send| {
            attempts += 1;
            if attempts > 1 {
                send.send((attempts == 3).to_string()).unwrap();
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(attempts, 3);
    }

    #[test]
    fn an_expired_deadline_never_submits_another_read() {
        let result = wait_for("ready", Duration::ZERO, |_| panic!("submitted after timeout"));
        assert!(result.unwrap_err().to_string().starts_with("Timed out waiting for ready"));
    }

    #[test]
    fn a_layout_diagnostic_cannot_pass_as_ready() {
        let mut attempts = 0;
        wait_for("ready", Duration::from_secs(5), |send| {
            attempts += 1;
            let value = if attempts == 1 { r#"{"width":800}"# } else { "true" };
            send.send(value.into()).unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(attempts, 2);
    }
}
