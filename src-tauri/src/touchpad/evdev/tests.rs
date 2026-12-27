use super::*;

fn set_bit(words: &mut [i32], code: u16) {
    words[usize::from(code / 32)] |= 1 << (code % 32);
}

#[test]
fn capabilities_exclude_keyboards_direct_devices_and_incomplete_slots() {
    let mut keys = [0; 24];
    for code in [TOUCH, FINGER, 0x110, 0x14d] {
        set_bit(&mut keys, code);
    }
    let mut axes = [0; 2];
    for code in [SLOT, X, Y, ID] {
        set_bit(&mut axes, code);
    }
    assert!(supported(5, &keys, &axes));
    for properties in [0, 2, 3, 9, 33, 65] {
        assert!(!supported(properties, &keys, &axes));
    }
    for code in [SLOT, X, Y, ID] {
        let mut missing = axes;
        missing[usize::from(code / 32)] &= !(1 << (code % 32));
        assert!(!supported(1, &keys, &missing));
    }
    for code in [30, 0x140, 0x2ff] {
        let mut mixed = keys;
        set_bit(&mut mixed, code);
        assert!(!supported(1, &mixed, &axes));
    }
}

fn input() -> Input {
    let mut preview = TouchpadPreview::new(2, (0, 100), (0, 100), Settings::default()).unwrap();
    let idle = SlotState { tracking_id: -1, tool_type: 0, x: 0, y: 0 };
    assert!(preview.confirm_idle(0, &[idle; 2], true, 0));
    Input { preview, pressed: [0; 24], needs_query: false }
}

fn bytes(events: &[(u16, u16, i32)]) -> Vec<u8> {
    let mut data = Vec::new();
    for (kind, code, value) in events {
        data.extend([0; EVENT_BYTES - 8]);
        data.extend(kind.to_ne_bytes());
        data.extend(code.to_ne_bytes());
        data.extend(value.to_ne_bytes());
    }
    data
}

#[test]
fn incomplete_reads_and_lost_packets_never_publish_stale_contacts() {
    let mut input = input();
    for invalid in [vec![], vec![0; EVENT_BYTES - 1]] {
        assert_eq!(input.packet(&invalid, 0), Err(Error::Disconnected));
    }
    let down = bytes(&[(3, ID, 0), (3, X, 6), (3, Y, 75)]);
    assert!(!input.packet(&down, 1).unwrap());
    assert!(input.preview.snapshot().touches.is_empty());
    assert!(input.packet(&bytes(&[(0, 0, 0)]), 2).unwrap());
    assert_eq!(input.preview.snapshot().touches.len(), 1);
    assert!(input.packet(&bytes(&[(0, 3, 0), (3, Y, 25)]), 3).unwrap());
    assert!(input.preview.snapshot().touches.is_empty());
    assert!(!input.needs_query);
    assert!(!input.packet(&bytes(&[(0, 0, 0)]), 4).unwrap());
    assert!(input.needs_query);
    assert_eq!(input.preview.snapshot().volume, Some(50));
}

#[test]
fn an_extra_finger_or_click_blocks_the_rest_of_the_swipe() {
    for button in [None, Some(0x110), Some(0x148), Some(0x14d)] {
        let mut input = input();
        let down = bytes(&[(1, TOUCH, 1), (3, ID, 0), (3, X, 6), (3, Y, 75), (0, 0, 0)]);
        assert!(input.packet(&down, 1).unwrap());
        if let Some(code) = button {
            input.packet(&bytes(&[(1, code, 1), (0, 0, 0), (1, code, 0)]), 2).unwrap();
        }
        input.packet(&bytes(&[(3, Y, 25), (0, 0, 0)]), 80).unwrap();
        let expected = if button.is_none() { 80 } else { 50 };
        assert_eq!(input.preview.snapshot().volume, Some(expected));
    }
}
