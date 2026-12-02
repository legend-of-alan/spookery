//! The plain integration tests, linked as one program.
//! A change in the library relinks this once. Feature scenarios run in
//! `features_host` and `features_world`.

#[path = "../support.rs"]
#[allow(dead_code)]
mod support;

mod live_round;
