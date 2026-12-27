//! Conditional reads for the desktop poll. Command receipts remain full snapshots.
use crate::runtime::{Shared, Snapshot};
use std::{sync::Mutex, time::Instant};
use tauri::{
    ipc::{InvokeResponseBody, Response},
    State,
};

#[derive(Default)]
pub struct Cache(Mutex<LastSnapshot>);

#[derive(Default)]
struct LastSnapshot {
    revision: u64,
    json: String,
}

impl Cache {
    fn reply(&self, view: &Snapshot, known: Option<u64>) -> Result<String, String> {
        // Compare the exact wire representation, including optional fields and
        // empty touch lists. Never hold the gesture lock while serializing.
        let json = serde_json::to_string(view).map_err(|e| e.to_string())?;
        let mut last = self.0.lock().unwrap();
        if last.json != json {
            last.revision += 1;
            last.json = json;
        } else if known == Some(last.revision) {
            return Ok("null".into());
        }
        // Both elements are already valid JSON. Don't encode the snapshot as a string.
        Ok(format!("[{},{}]", last.revision, last.json))
    }
}

#[tauri::command]
pub fn snapshot(state: State<'_, Shared>) -> Snapshot {
    state.lock().unwrap().snapshot(Instant::now())
}

#[tauri::command]
pub fn poll_snapshot(
    state: State<'_, Shared>,
    cache: State<'_, Cache>,
    known: Option<u64>,
) -> Result<Response, String> {
    let json = cache.reply(&snapshot(state), known)?;
    Ok(Response::new(InvokeResponseBody::Json(json)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::Touch;
    use serde_json::Value;

    fn full(cache: &Cache, view: &Snapshot, known: Option<u64>) -> u64 {
        let raw = cache.reply(view, known).unwrap();
        let (revision, data): (u64, Value) = serde_json::from_str(&raw).unwrap();
        assert_eq!(data, serde_json::to_value(view).unwrap());
        revision
    }

    #[test]
    fn idle_skips_only_after_the_client_acknowledges_a_full_read() {
        let cache = Cache::default();
        let view = Snapshot::default();
        let first = full(&cache, &view, None);
        for _ in 1..48 {
            assert_eq!(cache.reply(&view, Some(first)).unwrap(), "null");
        }
        // A new window or a missing acknowledgement still needs the entire view.
        assert_eq!(full(&cache, &view, None), first);
        assert_eq!(full(&cache, &view, Some(0)), first);
    }

    #[test]
    fn a_lost_reply_is_resent_and_zero_is_distinct_from_an_unknown_level() {
        let cache = Cache::default();
        let mut view = Snapshot { brightness: None, ..Snapshot::default() };
        let missing = full(&cache, &view, None);
        view.brightness = Some(0);
        let zero = full(&cache, &view, Some(missing));
        assert_ne!(missing, zero);
        assert_eq!(full(&cache, &view, Some(missing)), zero);
        assert_eq!(cache.reply(&view, Some(zero)).unwrap(), "null");
        view.brightness = None;
        assert_ne!(full(&cache, &view, Some(zero)), missing);
    }

    #[test]
    fn contact_lift_and_non_level_changes_reach_the_window() {
        let cache = Cache::default();
        let mut view = Snapshot::default();
        let mut revision = full(&cache, &view, None);
        let mut changed = |view: &Snapshot| {
            let next = full(&cache, view, Some(revision));
            assert_ne!(next, revision);
            revision = next;
        };
        view.touches.push(Touch { id: 0, x: 0.0, y: 1.0 });
        changed(&view);
        view.touches.clear();
        changed(&view);
        view.feedback = Some("Second finger detected");
        changed(&view);
        view.preview_epoch += 1;
        changed(&view);
        view.settings.left.reverse = true;
        changed(&view);
        view.live = true;
        changed(&view);
        view.muted = true;
        changed(&view);
    }
}
