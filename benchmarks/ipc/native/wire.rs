//! Benchmark-only writers for the finite JSON values in fixtures.rs.
//! No parsing of bytes from the WebView. Unknown shapes fail the benchmark.
use serde_json::Value;

// A single map key keeps the bytes deterministic across map implementations.
// The expected bytes came from Python msgpack and google.protobuf.Struct.
pub fn check_reference() {
    let reference: Value = serde_json::from_str(include_str!("reference.json")).unwrap();
    let frame = &reference["frame"];
    let mut packed = Vec::new();
    msgpack(&mut packed, frame);
    for (name, bytes) in [("msgpack", packed), ("protobuf", protobuf(frame))] {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, reference[name].as_str().unwrap(), "{name} encoding changed");
    }
}

fn count(out: &mut Vec<u8>, len: usize, base: u8, max: usize, wide: u8) {
    if len <= max {
        out.push(base + len as u8);
    } else {
        out.push(wide);
        out.extend_from_slice(&u16::try_from(len).unwrap().to_be_bytes());
    }
}

fn string(out: &mut Vec<u8>, s: &str) {
    if (32..=255).contains(&s.len()) {
        out.extend([0xd9, s.len() as u8]);
    } else {
        count(out, s.len(), 0xa0, 31, 0xda);
    }
    out.extend_from_slice(s.as_bytes());
}

pub fn msgpack(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Null => out.push(0xc0),
        Value::Bool(b) => out.push(if *b { 0xc3 } else { 0xc2 }),
        Value::Number(n) => match n.as_u64() {
            Some(i @ 0..=127) => out.push(i as u8),
            Some(i @ 128..=255) => out.extend([0xcc, i as u8]),
            _ => {
                out.push(0xcb);
                out.extend_from_slice(&n.as_f64().unwrap().to_be_bytes());
            }
        },
        Value::String(s) => string(out, s),
        Value::Array(items) => {
            count(out, items.len(), 0x90, 15, 0xdc);
            for item in items {
                msgpack(out, item);
            }
        }
        Value::Object(fields) => {
            count(out, fields.len(), 0x80, 15, 0xde);
            for (key, item) in fields {
                string(out, key);
                msgpack(out, item);
            }
        }
    }
}

// google.protobuf.Struct, Value and ListValue. This measures the standard
// dynamic representation, not a generated, Gliscor-specific message.
fn field(out: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
    out.push(tag);
    let mut len = bytes.len();
    while len >= 128 {
        out.push((len as u8) | 0x80);
        len >>= 7;
    }
    out.push(len as u8);
    out.extend_from_slice(bytes);
}

fn proto_value(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    match value {
        Value::Null => out.extend([8, 0]),
        Value::Bool(b) => out.extend([32, u8::from(*b)]),
        Value::Number(n) => {
            out.push(17);
            out.extend_from_slice(&n.as_f64().unwrap().to_le_bytes());
        }
        Value::String(s) => field(&mut out, 26, s.as_bytes()),
        Value::Object(_) => field(&mut out, 42, &protobuf(value)),
        Value::Array(items) => {
            let mut list = Vec::new();
            for item in items {
                field(&mut list, 10, &proto_value(item));
            }
            field(&mut out, 50, &list);
        }
    }
    out
}

pub fn protobuf(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    for (key, item) in value.as_object().expect("snapshot must be an object") {
        let mut entry = Vec::new();
        field(&mut entry, 10, key.as_bytes());
        field(&mut entry, 18, &proto_value(item));
        field(&mut out, 10, &entry);
    }
    out
}
