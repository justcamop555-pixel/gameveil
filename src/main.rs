use std::process::ExitCode;

use clap::Parser;
use gameveil::cli::{Cli, run};

fn main() -> ExitCode {
    let cli = Cli::parse();
    run(cli)
}
