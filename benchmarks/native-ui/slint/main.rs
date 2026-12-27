#[path = "../scene.rs"]
mod scene;
use scene::{COUNT, IDLE, STEP, Trial};
use slint::{Color, ComponentHandle, ModelRc, Timer, VecModel};

slint::slint! {
    export struct Block {
        xx: int, yy: int, ww: int, hh: int,
        bg: color, fg: color, font: int, caption: string,
    }
    export component Preview inherits Window {
        title: "Gliscor";
        width: 920px;
        height: 630px;
        in property <[Block]> items;
        for item in items : Rectangle {
            x: item.xx * 1px;
            y: item.yy * 1px;
            width: item.ww * 1px;
            height: item.hh * 1px;
            background: item.bg;
            if item.font > 0 : Text {
                width: parent.width;
                height: parent.height;
                text: item.caption;
                font-size: item.font * 1px;
                color: item.fg;
                horizontal-alignment: center;
                vertical-alignment: center;
            }
        }
    }
}

fn draw(app: &Preview, trial: &Trial) {
    let blocks: Vec<_> = trial.tiles.iter().map(|t| Block {
        xx: t.x, yy: t.y, ww: t.w, hh: t.h,
        bg: Color::from_argb_encoded(0xff000000 | t.bg),
        fg: Color::from_argb_encoded(0xff000000 | t.fg),
        font: t.size, caption: t.label.as_str().into(),
    }).collect();
    app.set_items(ModelRc::new(VecModel::from(blocks)));
}

fn step(weak: slint::Weak<Preview>, mut trial: Trial) {
    if let Some(app) = weak.upgrade() {
        trial.tick();
        draw(&app, &trial);
        if trial.frame < COUNT {
            Timer::single_shot(STEP, move || step(weak, trial));
        }
    }
}

fn main() {
    let app = Preview::new().unwrap();
    let trial = Trial::new();
    draw(&app, &trial);
    let weak = app.as_weak();
    Timer::single_shot(IDLE, move || step(weak, trial));
    app.run().unwrap();
}
