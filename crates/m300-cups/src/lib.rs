//! The M-300 driver's programs: CUPS filter, CUPS backend and admin tool.

pub mod backend;
pub mod cli;
pub mod filter;
pub mod pipeline;
pub mod usb;

use std::io::{Read, Write};

/// File name under which the program acts as the CUPS filter.
pub const FILTER_NAME: &str = "pdftom300";

/// File name under which the program acts as the CUPS backend; also the
/// scheme of its device URIs.
pub const BACKEND_NAME: &str = "m300usb";

/// Looks up an environment variable.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Runs the program in the role its file name selects and returns its exit
/// code. `args` includes the program name as given on the command line.
pub fn run(
    program: &str,
    args: &[String],
    env: Env<'_>,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    match program {
        FILTER_NAME => filter::run(args, env, stdin, stdout, stderr),
        BACKEND_NAME => backend::run(args, env, stdin, stdout, stderr, &mut usb::System),
        _ => cli::run(args, env, stdin, stdout, stderr),
    }
}
