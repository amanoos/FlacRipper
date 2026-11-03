use clap::Parser;

/// Read-only optical drive capability discovery utility.
#[derive(Parser)]
#[command(
    name = "discovery",
    version,
    about = "Read-only optical drive capability discovery utility"
)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}
