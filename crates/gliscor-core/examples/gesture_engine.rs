//! Driven by .github/gesture_engine.py. Never opens a display or an input device.
use gliscor_core::gesture::{Frame, Settings, Touch};
use gliscor_core::replay::Replay;
use std::hint::black_box;
use std::io::{self, Read, Write};
use std::time::Instant;

const REPORT_MS: u32 = 8;
const CYCLES: u32 = 100;

struct Engine {
    replay: Replay,
    clock: u32,
}

impl Engine {
    fn new() -> Self {
        Self { replay: Replay::new(Settings::default()).unwrap(), clock: 0 }
    }

    fn send(&mut self, frame: Option<Frame>) {
        self.clock += REPORT_MS;
        self.replay.receive(1, self.clock, black_box(frame));
    }

    fn point(&mut self, x: f32, y: f32) {
        self.send(Some(Frame { touches: vec![Touch { id: 1, x, y }], blocked: false }));
    }

    fn lift(&mut self) {
        self.send(Some(Frame::default()));
    }

    fn levels(&self) -> (i32, i32) {
        let view = self.replay.snapshot();
        (view.volume.unwrap(), view.brightness.unwrap())
    }

    fn stroke(&mut self, x: f32, up: bool) {
        for index in 0..=30 {
            let distance = index as f32 / 60.0;
            self.point(x, if up { 0.75 - distance } else { 0.25 + distance });
        }
    }

    fn cycle(&mut self) {
        for (x, raised) in [(0.06, (80, 50)), (0.94, (50, 80))] {
            self.stroke(x, true);
            assert_eq!(self.levels(), raised);
            self.lift();
            self.stroke(x, false);
            assert_eq!(self.levels(), (50, 50));
            self.lift();
        }
        // A split multi-contact report cancels movement until lift.
        self.point(0.06, 0.75);
        self.send(None);
        self.point(0.06, 0.25);
        assert_eq!(self.levels(), (50, 50));
        self.lift();
    }

    fn batch(&mut self) {
        for _ in 0..CYCLES {
            self.cycle();
        }
    }
}

// The observer samples this process while it is blocked here. No idle polling.
fn checkpoint(message: &str) -> io::Result<()> {
    println!("{message}");
    io::stdout().flush()?;
    io::stdin().read_exact(&mut [0])
}

fn main() -> io::Result<()> {
    let mut engine = Engine::new();
    checkpoint("cold")?;
    engine.stroke(0.06, true);
    assert_eq!(engine.levels(), (80, 50));
    checkpoint("contact")?;
    engine.lift();
    engine.stroke(0.06, false);
    engine.lift();
    engine.batch();
    checkpoint("ready")?;

    let start = engine.clock;
    let mut batches = [0; 100];
    for elapsed in &mut batches {
        let timer = Instant::now();
        engine.batch();
        *elapsed = timer.elapsed().as_nanos() as u64;
    }
    batches.sort_unstable();
    let reports = (engine.clock - start) / REPORT_MS;
    let result = serde_json::json!({
        "reports": reports,
        "elapsed_ns": batches.iter().sum::<u64>(),
        "p50_batch_ns": batches[49],
        "p95_batch_ns": batches[94],
    });
    checkpoint(&result.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_does_not_poison_the_next_cycle() {
        let mut engine = Engine::new();
        for cycle in 1..=2 {
            engine.cycle();
            assert_eq!(engine.clock, cycle * 132 * REPORT_MS);
            let snapshot = engine.replay.snapshot();
            assert!(snapshot.touches.is_empty());
            assert!(snapshot.edge.is_none());
            assert!(!snapshot.live);
        }
    }
}
