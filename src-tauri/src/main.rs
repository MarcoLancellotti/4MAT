#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_update;
mod clipboard;
#[cfg(windows)]
mod desktop;
mod diagnostic;
mod files;
mod media;
mod playback;
mod private_links;
#[cfg(feature="light-engines")]
mod provision;
mod queue;
mod store;
mod tools;

fn main() {
    app::run();
}
