//! Smooth for Linux. The rules are those of the Windows version, from `smooth-core`; what is in here talks to Wayland,
//! D-Bus and PipeWire and draws.
#[cfg(target_os = "linux")]
mod acts;
#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod apps;
#[cfg(target_os = "linux")]
mod bus;
#[cfg(target_os = "linux")]
mod cli;
#[cfg(target_os = "linux")]
mod draw;
#[cfg(target_os = "linux")]
mod glyphs;
#[cfg(target_os = "linux")]
mod icons;
#[cfg(target_os = "linux")]
mod ipc;
#[cfg(target_os = "linux")]
mod keys;
#[cfg(target_os = "linux")]
mod render;
#[cfg(target_os = "linux")]
mod sound;
#[cfg(target_os = "linux")]
mod state;
#[cfg(target_os = "linux")]
mod sys;
#[cfg(target_os = "linux")]
mod tops;
#[cfg(target_os = "linux")]
mod ui;
#[cfg(target_os = "linux")]
mod views;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    cli::main()
}
/// The whole workspace is built on Windows too, where this has nothing to do.
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This is Smooth for Linux. On this system use the program from the crate `smooth-shell`.");
}
