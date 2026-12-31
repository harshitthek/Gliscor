use gliscor_core::gesture::zones::{Region, Segment};
use gliscor_core::gesture::{Edge, Frame, Settings, Touch};
use gliscor_core::preview::INPUT_TIMEOUT;
use gliscor_core::replay::Replay;
use objc2::rc::Retained;
use objc2_app_kit::NSTouchPhase;
use objc2_foundation::NSObject;

pub struct Trial {
    replay: Replay,
    replay_ms: u32,
    finger: Option<Retained<NSObject>>,
    began: Option<f64>,
    last_ms: u32,
    edge: Option<Edge>,
    entered_strip: bool,
    lifted: bool,
    cancelled: bool,
}

impl Trial {
    pub fn new() -> Self {
        Self {
            replay: Replay::new(Settings::default()).expect("valid default settings"),
            replay_ms: 0,
            finger: None,
            began: None,
            last_ms: 0,
            edge: None,
            entered_strip: false,
            lifted: false,
            cancelled: false,
        }
    }

    fn levels(&self) -> (Option<i32>, Option<i32>) {
        let view = self.replay.snapshot();
        (view.volume, view.brightness)
    }

    pub fn cancel(&mut self) {
        if !self.lifted {
            self.cancelled = true;
            self.finger = None;
            self.replay.receive(0, self.replay_ms, Some(Frame::default()));
        }
    }

    pub fn touch(&mut self, time: f64, id: Retained<NSObject>, phase: NSTouchPhase, x: f64, y: f64) {
        if self.cancelled || self.lifted {
            return;
        }
        if !time.is_finite() || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return self.cancel();
        }
        let down = phase == NSTouchPhase::Began;
        if down && self.began.is_none() {
            self.began = Some(time);
            self.finger = Some(id);
        } else if down || self.finger.as_ref() != Some(&id) {
            return self.cancel();
        }

        let elapsed = time - self.began.expect("matching contact has a start");
        let ms = (elapsed * 1000.0) as u32;
        if elapsed < 0.0 || ms < self.last_ms || phase == NSTouchPhase::Cancelled {
            return self.cancel();
        }
        let mut frame = Frame::default();
        let touch = Touch { id: 1, x: x as f32, y: (1.0 - y) as f32 };
        if phase == NSTouchPhase::Ended {
            self.lifted = true;
            self.finger = None;
        } else if matches!(phase, NSTouchPhase::Began | NSTouchPhase::Moved | NSTouchPhase::Stationary) {
            // AppKit measures from the bottom left. Preview measures from the top left.
            frame.touches.push(touch);
        } else {
            return self.cancel();
        }
        // The last position can complete a crossing. Replay still gets an empty lift frame.
        if !down && self.edge.is_none() && !self.entered_strip {
            let settings = &self.replay.snapshot().settings;
            self.entered_strip = Region::side(Edge::Left, Segment::Whole, settings.left).contains(touch)
                || Region::side(Edge::Right, Segment::Whole, settings.right).contains(touch);
        }
        // AppKit can stay silent while the same finger rests in place. Bound only the
        // replay gap, keeping the event time for ordering and latency measurements.
        let gap = (ms - self.last_ms).min(INPUT_TIMEOUT.as_millis() as u32 - 1);
        self.replay_ms += gap;
        self.last_ms = ms;
        self.replay.receive(0, self.replay_ms, Some(frame));
        if down {
            self.edge = self.replay.snapshot().edge;
        }
    }

    pub fn status(&self) -> String {
        if self.cancelled {
            return "Cancelled. Lift all fingers.".into();
        }
        if self.began.is_none() {
            return "Waiting for contact".into();
        }
        let state = if self.lifted { "Lifted" } else { "Touching" };
        let edge = match self.edge {
            Some(Edge::Left) => "left",
            Some(Edge::Right) => "right",
            None => "center",
        };
        let (left, right) = self.levels();
        format!("{state} · Started {edge} · Left {}% · Right {}%", left.unwrap_or(50), right.unwrap_or(50))
    }
}

#[derive(Clone, Copy)]
pub enum Target {
    Edge(Edge, bool),
    Center,
    Crossing,
}

impl Target {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "left-up" => Some(Self::Edge(Edge::Left, true)),
            "left-down" => Some(Self::Edge(Edge::Left, false)),
            "right-up" => Some(Self::Edge(Edge::Right, true)),
            "right-down" => Some(Self::Edge(Edge::Right, false)),
            "center" => Some(Self::Center),
            "crossing" => Some(Self::Crossing),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Totals {
    trials: u32,
    correct: u32,
    complete: u32,
    missed: u32,
    wrong: u32,
    false_starts: u32,
}

impl Totals {
    pub fn record(&mut self, target: Target, trial: &Trial) {
        self.trials += 1;
        match (target, trial.edge) {
            (Target::Center | Target::Crossing, Some(_)) => self.false_starts += 1,
            (Target::Center | Target::Crossing, None) if trial.began.is_some() => {
                self.correct += 1;
                let crossed = matches!(target, Target::Crossing);
                self.complete += u32::from(trial.lifted && trial.entered_strip == crossed);
            }
            (_, None) => self.missed += 1,
            (Target::Edge(expected, up), Some(edge)) if edge == expected => {
                self.correct += 1;
                let (left, right) = trial.levels();
                let level = if edge == Edge::Left { left } else { right };
                if trial.lifted && level.is_some_and(|v| if up { v > 50 } else { v < 50 }) {
                    self.complete += 1;
                }
            }
            (Target::Edge(..), Some(_)) => self.wrong += 1,
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "Correct {}/{} · Complete {} · Missed {} · Wrong edge {} · False starts {}",
            self.correct, self.trials, self.complete, self.missed, self.wrong, self.false_starts
        )
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
