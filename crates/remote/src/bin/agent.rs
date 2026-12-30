//! `zein-agent --root DIR`: the helper that `zein` starts on another computer, through `ssh`.
//! It speaks on stdin and stdout, so it must print nothing else there.

use std::{io, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut root = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--root" => root = args.next().map(PathBuf::from),
            "--version" => {
                println!("zein-agent protocol {}", zein_remote::VERSION);
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }
    let Some(root) = root else {
        eprintln!("usage: zein-agent --root DIR");
        return ExitCode::from(2);
    };
    match zein_remote::serve(&root, io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("zein-agent: {e}");
            ExitCode::FAILURE
        }
    }
}
