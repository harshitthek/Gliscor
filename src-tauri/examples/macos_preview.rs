//! Exercise the normal Preview builder in WKWebView without adding a test
//! command, global listener or automation permission to the shipped app.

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
fn check(window: &tauri::WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    // Each callback returns a JSON boolean. Wait off the AppKit main thread.
    let wait = |script: &str| -> Result<(), Box<dyn std::error::Error>> {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            let (send, recv) = mpsc::channel();
            window.eval_with_callback(script, move |value| {
                let _ = send.send(value);
            })?;
            if recv.recv_timeout(Duration::from_secs(3))? == "true" {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(format!("Timed out waiting for {script}").into())
    };
    wait("document.querySelector('.status')?.textContent === 'Simulated Preview'")?;
    window.eval(
        r#"window.previewReady = (width, height, level) => {
          const button = document.querySelector('header .key');
          const meters = [...document.querySelectorAll('.channel output')];
          if (!button || button.disabled) return false;
          if (document.querySelector('.mode, .contact, [aria-label="Windows settings"]')) return false;
          const rect = button.getBoundingClientRect();
          const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
          return innerWidth === width && innerHeight === height && button.contains(hit) &&
            document.documentElement.scrollWidth <= width && meters.length === 2 &&
            meters[0].textContent === level + '%' && meters[1].textContent === '50%';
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
