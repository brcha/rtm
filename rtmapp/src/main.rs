// No console window behind the GUI in Windows release builds; log output on stderr is then not
// visible there.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    rtmapp::run()
}
