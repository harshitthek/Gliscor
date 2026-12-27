#[path = "../scene.rs"]
mod scene;
use gpui::*;
use scene::{COUNT, IDLE, STEP, Trial};

struct Preview(Trial);

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().relative().size_full().overflow_hidden();
        for tile in &self.0.tiles {
            let mut element = div()
                .absolute()
                .left(px(tile.x as f32))
                .top(px(tile.y as f32))
                .w(px(tile.w as f32))
                .h(px(tile.h as f32))
                .bg(rgb(tile.bg));
            if tile.size > 0 {
                element = element
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(tile.fg))
                    .text_size(px(tile.size as f32))
                    .child(tile.label.clone());
            }
            root = root.child(element);
        }
        root
    }
}

fn main() {
    gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(920.), px(630.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx: &mut Context<Preview>| {
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |this, cx| {
                        for i in 0..COUNT {
                            executor.timer(if i == 0 { IDLE } else { STEP }).await;
                            if this.update(cx, |view, cx| {
                                view.0.tick();
                                cx.notify();
                            }).is_err() {
                                break;
                            }
                        }
                    }).detach();
                    Preview(Trial::new())
                })
            },
        ).detach_and_log_err(cx);
        cx.activate(true);
    });
}
