//! The command line.
use crate::{app, icons, ipc, render, state};
use smooth_core::config::Theme;
use std::path::Path;
use std::process::ExitCode;

fn help() -> String {
    let mut out = String::from(
        "Smooth, a bar for Wayland\n\n\
         smooth                 run\n\
         smooth --try           run beside another desktop shell without taking over notifications or the tray\n\
         smooth msg <command>   tell the running one to do something\n\
         smooth --check         read the settings and say what is wrong with them\n\
         smooth --render <view> <file.png> [dark|light] [language]\n\
         smooth --version\n\nCommands:\n",
    );
    for (name, what) in ipc::COMMANDS {
        out += &format!("  {name:<16} {what}\n");
    }
    out + &format!("\nViews: {}\n", render::VIEWS.join(", "))
}

/// The settings as they are used. A file that cannot be read at all is an error.
fn check() -> Result<(), String> {
    let (_, own) = app::settings();
    let file = if own.exists() { own } else { "/etc/xdg/smooth/config.toml".into() };
    println!("icon theme  {}", icons::theme());
    println!("language    {}", smooth_core::i18n::detect(&state::system_language()));
    println!("data        {}", app::data().display());
    if !file.exists() {
        println!("settings    none, so everything is as it comes");
        return Ok(());
    }
    println!("settings    {}", file.display());
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    smooth_core::config::Config::check(&text).map_err(|e| format!("{}: {e}", file.display()))
}

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match words[..] {
        [] => app::run(false),
        ["--try"] => app::run(true),
        ["msg", command] => ipc::send(command),
        ["--check"] => check(),
        ["--render", view, file, ref rest @ ..] => {
            let theme = if rest.first() == Some(&"light") { Theme::Light } else { Theme::Dark };
            render::save(view, Path::new(file), theme, rest.get(1).unwrap_or(&""))
        }
        ["--version" | "-V"] => {
            println!("smooth {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h" | "help"] => {
            print!("{}", help());
            Ok(())
        }
        _ => {
            eprint!("{}", help());
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("smooth: {e}");
            ExitCode::FAILURE
        }
    }
}
