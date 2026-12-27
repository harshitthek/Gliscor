use super::{reaches, Action, Binding, Edge, Gesture, Settings, Touch, SWIPE_TRAVEL};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldRule {
    pub enabled: bool,
    pub travel: u8,
    pub delay_ms: u16,
}

impl Default for HoldRule {
    fn default() -> Self {
        Self { enabled: true, travel: SWIPE_TRAVEL, delay_ms: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CursorOptions {
    pub left: HoldRule,
    pub right: HoldRule,
    pub horizontal: bool,
}

impl Default for CursorOptions {
    fn default() -> Self {
        Self { left: HoldRule::default(), right: HoldRule::default(), horizontal: true }
    }
}

impl CursorOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn valid(self) -> bool {
        [self.left, self.right]
            .iter()
            .all(|rule| rule.travel <= 20 && rule.delay_ms <= 500 && rule.delay_ms % 25 == 0)
    }
}

impl Settings {
    pub fn needs_pointer_hook(self) -> bool {
        let zones = self.zones;
        self.hold
            && ((self.cursor.left.enabled
                && (self.left.action != Action::Off || zones.lower_left != Action::Off))
                || (self.cursor.right.enabled
                    && (self.right.action != Action::Off || zones.lower_right != Action::Off))
                || (self.cursor.horizontal
                    && [zones.top, zones.bottom].iter().any(|b| *b != Binding::Level(Action::Off))))
    }
}

impl Gesture {
    // Only the recognizer can nominate a strip. An unresolved corner, a
    // disabled region or an interrupted swipe never starts the hold timer.
    pub fn cursor_delay(&self, touch: Touch, options: CursorOptions) -> Option<u16> {
        let Self::Tracking { region, start, active, .. } = self else { return None };
        let rule = match region.edge() {
            Some(Edge::Left) => options.left,
            Some(Edge::Right) => options.right,
            None => return (options.horizontal && *active).then_some(0),
        };
        if !rule.enabled {
            return None;
        }
        let (along, across) = region.motion(*start, touch);
        // This threshold only affects motion suppression. It never advances
        // the gesture or changes when Windows receives a level adjustment.
        (rule.travel == 0 || (reaches(along.abs(), rule.travel) && (*active || along.abs() >= 1.5 * across)))
            .then_some(rule.delay_ms)
    }
}
