#[path = "../scene.rs"]
mod scene;
use scene::{Case, Trial};
use slint::{Color, ComponentHandle, ModelRc, VecModel};

slint::slint! {
    export struct Block {
        xx: int, yy: int, ww: int, hh: int,
        bg: color, fg: color, font: int, caption: string,
    }
    export component Preview inherits Window {
        title: "Gliscor";
        in property <int> surface-width: 920;
        in property <int> surface-height: 630;
        width: surface-width * 1px;
        height: surface-height * 1px;
        background: #ebeae5;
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

fn main() {
    let app = Preview::new().unwrap();
    let (width, height) = Case::current().size();
    app.set_surface_width(width);
    app.set_surface_height(height);
    let mut trial = Trial::new();
    draw(&app, &trial);
    let weak = app.as_weak();
    let _task = slint::spawn_local(async move {
        let ticks = scene::ticks();
        while let Ok(deadline) = ticks.recv().await {
            let Some(app) = weak.upgrade() else { break };
            trial.tick(deadline);
            draw(&app, &trial);
        }
    }).unwrap();
    app.run().unwrap();
}
