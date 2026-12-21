// No console window behind the GUI in Windows release builds; log output on stderr is then not
// visible there.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result {
    rtmapp::run()
}

// The Android build compiles the library only; this keeps a build of the whole package working.
#[cfg(target_os = "android")]
fn main() {}
