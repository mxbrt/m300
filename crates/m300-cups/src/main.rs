//! CUPS filter, backend and admin tool for the Universal Laser Systems M-300.
//!
//! One program with three roles, chosen by the name it is installed under:
//! `pdftom300` is the CUPS filter, `m300usb` the CUPS backend, and anything
//! else (normally `m300`) the admin tool.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let program = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    let code = m300_cups::run(
        &program,
        &args,
        &|name| std::env::var(name).ok(),
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    );
    ExitCode::from(code)
}
