//! Calibration depends on complete contact frames, independent of the device reader.
use crate::gesture::{Edge, EdgeSettings, Frame, Touch};
use serde::Serialize;

const COUNT: usize = 3;
const INTERRUPTED: &str = "Touch interrupted. Lift and try again.";
const LIFT: &str = "Lift all fingers to begin.";

#[derive(Clone, Serialize, PartialEq)]
pub struct Sample {
    x: f32,
    y: f32,
    travel: f32,
    min_width: u8,
}

impl Sample {
    pub fn start(&self) -> (f32, f32) {
        (self.x, self.y)
    }

    pub fn travel(&self) -> f32 {
        self.travel
    }

    pub fn min_width(&self) -> u8 {
        self.min_width
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Stroke {
    start: Touch,
    end: Touch,
    max_inset: f32,
}

#[derive(Clone, Serialize, PartialEq)]
pub struct Calibration {
    pub side: Edge,
    pub samples: Vec<Sample>,
    pub message: Option<&'static str>,
    #[serde(skip)]
    source: Option<usize>,
    #[serde(skip)]
    stroke: Option<Stroke>,
    #[serde(skip)]
    waiting_for_lift: bool,
}

impl Calibration {
    pub fn new(side: Edge, waiting_for_lift: bool) -> Self {
        Self {
            side,
            samples: Vec::with_capacity(COUNT),
            source: None,
            stroke: None,
            waiting_for_lift,
            message: waiting_for_lift.then_some(LIFT),
        }
    }

    // Keep only the in-process identity. Reopening the same pad after an
    // unrelated display or audio notification can keep completed samples.
    pub fn bind_source(&mut self, source: usize) -> bool {
        let changed = self.source.is_some_and(|previous| previous != source);
        if changed {
            *self = Self::new(self.side, true);
            self.message = Some("Touchpad changed. Lift, then start again.");
        }
        self.source = Some(source);
        changed
    }

    pub fn interrupt(&mut self, message: &'static str) {
        if self.samples.len() == COUNT || self.waiting_for_lift {
            return;
        }
        self.stroke = None;
        self.message = Some(message);
        self.waiting_for_lift = true;
    }

    // Consume every report, including rejected contacts that could start and
    // finish between two UI polls. Only a clean lift commits a sample.
    pub fn receive(&mut self, frame: &Frame, typing: bool) {
        if self.samples.len() == COUNT {
            return;
        }
        if frame.touches.len() > 1 {
            self.interrupt("Second finger detected. Use one finger.");
        } else if frame.blocked {
            self.interrupt("Click or uncertain touch. Swipe without pressing.");
        } else if frame.touches.is_empty() {
            self.waiting_for_lift = false;
            if self.message == Some(LIFT) {
                self.message = None;
            }
            if let Some(Stroke { start, end, max_inset }) = self.stroke.take() {
                let travel = (end.y - start.y).abs();
                if (travel * 1_000_000.0).round() < 100_000.0 {
                    self.message = Some("Too short. Glide a little farther.");
                } else if let Some(min_width) = (6..=22).find(|&w| EdgeSettings::covers_motion(w, max_inset))
                {
                    self.samples.push(Sample { x: start.x, y: start.y, travel, min_width });
                    self.message = None;
                } else {
                    self.message = Some("Moved sideways. Glide closer to the edge.");
                }
            }
        } else if !self.waiting_for_lift {
            let point = frame.touches[0];
            if !(0.0..=1.0).contains(&point.x) || !(0.0..=1.0).contains(&point.y) {
                self.interrupt(INTERRUPTED);
                return;
            }
            let (outside, inset) = match self.side {
                Edge::Left => (point.x > 0.22, point.x),
                Edge::Right => (point.x < 0.78, 1.0 - point.x),
            };
            if let Some(Stroke { start, max_inset, .. }) = self.stroke {
                if point.id != start.id {
                    self.interrupt(INTERRUPTED);
                } else if (point.x - start.x).abs() > 0.035 || !EdgeSettings::covers_motion(22, inset) {
                    self.interrupt("Moved sideways. Glide straight up or down.");
                } else {
                    self.stroke = Some(Stroke { start, end: point, max_inset: max_inset.max(inset) });
                }
            } else if typing {
                self.interrupt("Typing pause. Lift, then try again.");
            } else if outside {
                self.interrupt("Started outside the strip. Start closer to the edge or adjust manually.");
            } else {
                self.message = None;
                self.stroke = Some(Stroke { start: point, end: point, max_inset: inset });
            }
        }
    }
}
