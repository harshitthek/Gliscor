#[path = "../scene.rs"]
mod scene;
use iced::widget::canvas::{Frame, Geometry, Text};
use iced::widget::canvas;
use iced::{Color, Element, Fill, Point, Rectangle, Renderer, Size, Subscription, Theme, mouse};
use scene::{Case, Trial};

type Tick = std::time::Instant;

fn color(c: u32) -> Color {
    Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

impl canvas::Program<Tick> for Trial {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        for t in &self.tiles {
            let point = Point::new(t.x as f32, t.y as f32);
            let size = Size::new(t.w as f32, t.h as f32);
            frame.fill_rectangle(point, size, color(t.bg));
            if t.size > 0 {
                frame.fill_text(Text {
                    content: t.label.clone(),
                    position: Point::new(point.x + size.width / 2., point.y + size.height / 2.),
                    align_x: iced::alignment::Horizontal::Center.into(),
                    align_y: iced::alignment::Vertical::Center,
                    color: color(t.fg),
                    size: (t.size as f32).into(),
                    ..Text::default()
                });
            }
        }
        vec![frame.into_geometry()]
    }
}

fn view(trial: &Trial) -> Element<'_, Tick> {
    canvas(trial).width(Fill).height(Fill).into()
}

fn ticks(_: &Trial) -> Subscription<Tick> {
    Subscription::run(scene::ticks)
}

fn main() -> iced::Result {
    let (width, height) = Case::current().size();
    iced::application(Trial::new, Trial::tick, view)
        .title("Gliscor")
        .window_size(Size::new(width as f32, height as f32))
        .resizable(false)
        .subscription(ticks)
        .run()
}
