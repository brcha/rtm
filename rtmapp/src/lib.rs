mod about;
mod access;
#[cfg(target_os = "android")]
mod android;
mod app;
mod archive;
mod calendar;
mod clipboard;
mod config;
mod creds;
#[cfg(not(target_os = "android"))]
mod desktop;
mod edit;
mod files;
mod insets;
mod leave;
mod list;
#[cfg(not(target_os = "android"))]
mod mcp;
mod repos;
mod settings;
mod sync;
#[cfg(target_os = "linux")]
mod system_theme;
mod theme;
mod update;

#[cfg(not(target_os = "android"))]
pub use desktop::run;

#[cfg(test)]
#[path = "tests/fixtures.rs"]
mod fixtures;
