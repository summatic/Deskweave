//! Runs a command with a space's environment and limits, without the app:
//! `cargo run --example in_space -- personal scripts/check-agents.sh`

use deskweave_lib::guard::Guard;
use deskweave_lib::space::{Space, SpaceDirs};
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let space = args
        .next()
        .and_then(|name| Space::from_label(&name))
        .expect("first argument: personal or work");
    let program = args.next().expect("second argument: a command");
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME is set"));
    let (own, other) = (
        SpaceDirs::new(&home, space),
        SpaceDirs::new(&home, space.other()),
    );
    own.prepare(&other).unwrap();
    other.prepare(&own).unwrap();
    let mut command = Guard::new(&home, &own, &other)
        .unwrap()
        .command(program)
        .unwrap();
    own.apply_env(&mut command);
    let status = command.args(args).status().unwrap();
    std::process::exit(status.code().unwrap_or(1));
}
