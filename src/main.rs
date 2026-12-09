use std::io::stdin;
use std::process::ExitCode;

use serde_json::to_string;
use wormsign::io::{Output, process_lines};

fn main() -> ExitCode {
    let input = stdin()
        .lines()
        .map_while(Result::ok)
        .filter(|line| !line.trim().is_empty());
    let output = |output: Output| match to_string(&output) {
        Ok(message) => println!("{message}"),
        Err(e) => eprintln!("Failed to serialize output: {e:#}"),
    };
    if process_lines(input, output).is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
