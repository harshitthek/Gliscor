//! All adapters use these bounds, labels, colors and production replay levels.
use gliscor::gesture::{Edge, Settings};
use gliscor::replay::swipe;
use std::time::{Duration, Instant};

pub const IDLE: Duration = Duration::from_secs(7);
pub const STEP: Duration = Duration::from_millis(16);
pub const COUNT: usize = 22 * 31;
const INK: u32 = 0x222322;
const PAPER: u32 = 0xebeae5;
const ORANGE: u32 = 0xff601d;

pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub bg: u32,
    pub fg: u32,
    pub size: i32,
    pub label: String,
}

pub struct Trial {
    pub tiles: Vec<Tile>,
    pub frame: usize,
    levels: [[u8; 31]; 2],
    last_tick: Option<Instant>,
    intervals: Vec<u64>,
}

impl Trial {
    pub fn new() -> Self {
        let defaults = Settings::default();
        let levels = [
            swipe(Edge::Left, defaults.left).unwrap().levels,
            swipe(Edge::Right, defaults.right).unwrap().levels,
        ];
        for path in &levels {
            assert_eq!((path[0], path[30]), (50, 80));
        }
        let mut trial = Self {
            tiles: Vec::with_capacity(160),
            frame: 0,
            levels,
            last_tick: None,
            intervals: Vec::with_capacity(COUNT),
        };
        trial.paint([50, 50], None);
        println!("BENCH ready");
        trial
    }

    // Each pair of strokes changes the two edges in turn. Reverse the next pair.
    pub fn tick(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last_tick.replace(now) {
            self.intervals.push(now.duration_since(last).as_micros() as u64);
        } else {
            println!("BENCH start");
        }
        let stroke = self.frame / 31;
        let side = stroke % 2;
        let offset = self.frame % 31;
        let forward = stroke % 4 < 2;
        let mut levels = if forward { [50, 50] } else { [80, 80] };
        if side == 1 {
            levels[0] = if forward { 80 } else { 50 };
        }
        let index = if forward { offset } else { 30 - offset };
        levels[side] = self.levels[side][index];
        self.paint(levels, (offset < 30).then_some((side, index)));
        self.frame += 1;
        if self.frame == COUNT {
            assert_eq!(levels, [80, 80]);
            self.intervals.sort_unstable();
            let n = self.intervals.len();
            println!("BENCH done {} {} {}", self.frame, self.intervals[n / 2], self.intervals[n * 95 / 100]);
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, bg: u32) {
        self.tiles.push(Tile { x, y, w, h, bg, fg: INK, size: 0, label: String::new() });
    }

    fn text(&mut self, bounds: [i32; 4], size: i32, colors: [u32; 2], label: impl Into<String>) {
        let [x, y, w, h] = bounds;
        let [bg, fg] = colors;
        self.tiles.push(Tile { x, y, w, h, bg, fg, size, label: label.into() });
    }

    fn paint(&mut self, values: [u8; 2], contact: Option<(usize, usize)>) {
        self.tiles.clear();
        let dark = [PAPER, INK];
        self.rect(0, 0, 920, 630, PAPER);
        self.rect(38, 29, 7, 28, ORANGE);
        self.text([55, 18, 104, 48], 28, dark, "Gliscor");
        self.text([619, 24, 110, 34], 13, [INK, PAPER], "Preview");
        self.text([729, 24, 143, 34], 13, [0xdad9d3, INK], "Simulated input");
        for y in [81, 448, 556] {
            self.rect(38, y, 844, 1, 0xc4c3bd);
        }
        self.rect(206, 113, 508, 302, INK);
        self.rect(266, 113, 388, 302, 0x2a2b2c);
        for (i, value) in values.iter().copied().enumerate() {
            let (x, rail, caption, name) = if i == 0 {
                (35, 224, "LEFT EDGE", "Volume")
            } else {
                (745, 672, "RIGHT EDGE", "Brightness")
            };
            self.text([x, 174, 140, 28], 12, dark, caption);
            self.text([x, 208, 140, 80], 45, dark, format!("{value}%"));
            self.text([x, 305, 140, 42], 15, [0xdfded8, INK], name);
            for row in 0..29 {
                let lit = row * 100 < i32::from(value) * 29;
                self.rect(rail, 371 - row * 8, 24, 4, if lit { ORANGE } else { 0x494949 });
            }
        }
        // Use the same animated waveform geometry across all three renderers.
        for col in 0..62 {
            let t = col as f32 / 61.0;
            let phase = self.frame as f32 * 0.06;
            let height = 5.0 + (t * std::f32::consts::PI).sin() * (54.0 + 37.0 * (t * 10.0 + phase).sin());
            let h = height as i32;
            self.rect(275 + col * 6, 264 - h, 3, h * 2, ORANGE);
        }
        if let Some((side, idx)) = contact {
            self.rect(if side == 0 { 217 } else { 665 }, 335 - idx as i32 * 5, 38, 6, 0xffffff);
        }
        for (x, label, position) in [(38, "Edge width   12%", 87), (335, "Sensitivity   3", 113)] {
            self.text([x, 465, 230, 34], 14, dark, label);
            self.rect(x, 517, 230, 3, INK);
            self.rect(x + position, 507, 14, 22, ORANGE);
        }
        self.text([642, 481, 230, 40], 14, [0xdfded8, INK], "Reverse direction   Off");
        self.text([120, 573, 680, 34], 13, dark, "Swipe along either edge to preview the level.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_edges_reverse_and_finish_without_a_contact() {
        let mut trial = Trial::new();
        for i in 1..=COUNT {
            trial.tick();
            assert!(trial.tiles.iter().all(|t| {
                t.x >= 0 && t.y >= 0 && t.w > 0 && t.h > 0 && t.x + t.w <= 920 && t.y + t.h <= 630
            }));
            if i % 31 == 0 {
                let expected = [["50%", "50%"], ["80%", "50%"], ["80%", "80%"], ["50%", "80%"]];
                let meters: Vec<_> = trial.tiles.iter().filter(|t| t.size == 45).map(|t| t.label.as_str()).collect();
                assert_eq!(meters, expected[(i / 31) % 4]);
                assert!(!trial.tiles.iter().any(|t| t.bg == 0xffffff));
            }
        }
        assert_eq!(trial.intervals.len(), COUNT - 1);
    }
}
