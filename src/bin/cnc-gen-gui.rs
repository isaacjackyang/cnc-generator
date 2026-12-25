//! The program to start from the Explorer: it opens no console window. An optional argument names a parameter file (JSON) to open.
//! AI agents start it with the argument `mcp`; the other commands work too, but their output is only visible when it is redirected.
#![windows_subsystem = "windows"]

use cnc_gen::{agent, cli, gui};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let file = match (args.next(), args.next()) {
        (None, _) => None,
        (Some(file), None) if !cli::is_command(&file) => Some(file),
        _ => return cli::main(),
    };
    let spec = file.map(|f| agent::load_spec(&f)).transpose();
    let r = spec.and_then(|spec| gui::run(gui::Options { spec, screenshot: None }));
    if let Err(e) = r {
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("CNC 產生器無法啟動").set_description(e).show();
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
