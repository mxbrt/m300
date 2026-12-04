//! CUPS filter, backend and admin tool for the Universal Laser Systems M-300.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!(
        "m300 {}: not implemented yet (see PLAN.md)",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::FAILURE
}
