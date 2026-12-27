//! How much of the window lies under the system bars, a display cutout or the on-screen keyboard:
//! left, top, right and bottom, in physical pixels. The platform's thread writes it and the UI
//! thread reads it.

use std::sync::Mutex;

/// Nothing until the platform has reported once.
#[derive(Default)]
pub struct Insets(Mutex<Option<[i32; 4]>>);

impl Insets {
    #[cfg(any(test, target_os = "android"))]
    pub fn set(&self, left: i32, top: i32, right: i32, bottom: i32) {
        *self.0.lock().unwrap() = Some([left, top, right, bottom]);
    }

    pub fn get(&self) -> Option<[i32; 4]> {
        *self.0.lock().unwrap()
    }
}
