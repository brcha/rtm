mod about;
mod app;
mod archive;
mod calendar;
mod config;
mod desktop;
mod edit;
mod list;
mod mcp;
mod settings;
mod sync;
#[cfg(target_os = "linux")]
mod system_theme;
mod theme;
mod update;

pub use desktop::run;
