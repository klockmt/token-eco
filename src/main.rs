//! token-eco: decides, for the OpenCode plugin of the same name, which unused
//! tools to leave out of a session and when to tell the model it is in a loop.
//! The plugin sends events on stdin; nothing here talks to OpenCode or a model.
mod event;
mod guard;
mod hash;
mod prune;
mod status;
mod store;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use store::Store;

const USAGE: &str = "usage: token-eco <hook | status | restore [TOOL...]>
  hook     read one JSON event per line on stdin, answer one JSON line each
  status   what is left out in this repository, and why
  restore  give the named tools back here for good (all of them without names)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("token-eco: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str);
    match command {
        Some("hook") => answer_events(&Store::new(state_dir()?)),
        Some("status") => print_status(&Store::new(state_dir()?)),
        Some("restore") => restore_tools(&Store::new(state_dir()?), &args[1..]),
        _ => Err(format!("got command {command:?}\n{USAGE}")),
    }
}

fn state_dir() -> Result<PathBuf, String> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(dir) = var("TOKEN_ECO_STATE_DIR") {
        return Ok(dir.into());
    }
    if let Some(dir) = var("XDG_STATE_HOME") {
        return Ok(PathBuf::from(dir).join("token-eco"));
    }
    let home = var("HOME").ok_or("HOME is not set, expected a directory for the state")?;
    Ok(PathBuf::from(home).join(".local/state/token-eco"))
}

fn answer_events(store: &Store) -> Result<(), String> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| format!("cannot read stdin: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = event::answer(store, &line)?;
        writeln!(out, "{reply}").map_err(|e| format!("cannot write stdout: {e}"))?;
    }
    Ok(())
}

fn current_repo() -> Result<PathBuf, String> {
    std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"))
}

fn print_status(store: &Store) -> Result<(), String> {
    let _lock = store.lock()?;
    let usage = store.load_repo(&current_repo()?)?;
    print!("{}", status::report(&usage));
    Ok(())
}

fn restore_tools(store: &Store, names: &[String]) -> Result<(), String> {
    let _lock = store.lock()?;
    let repo = current_repo()?;
    let mut usage = store.load_repo(&repo)?;
    let restored = usage.restore(names)?;
    store.save_repo(&repo, &usage)?;
    println!(
        "restored for new sessions here: {}",
        status::list(&restored)
    );
    Ok(())
}
