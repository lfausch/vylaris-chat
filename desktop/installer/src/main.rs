#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    ui::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Der Installer ist nur für Windows.");
}
