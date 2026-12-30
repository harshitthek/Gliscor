//! Contact recognition and in-memory Preview. Device access belongs to the desktop binary.
pub mod calibration;
pub mod gesture;
pub mod preview;
pub mod replay;
#[cfg(any(target_os = "linux", test))]
pub mod type_b;
