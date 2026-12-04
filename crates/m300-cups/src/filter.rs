//! The CUPS filter: turns the PDF of a print job into an M-300 job.
//!
//! CUPS runs it as `pdftom300 job-id user title copies options [file]` with
//! the queue's PPD in the `PPD` environment variable. The PDF comes from the
//! file or from standard input, the job goes to standard output, and
//! messages for the user go to standard error with a `LEVEL:` prefix.
//!
//! The filter reads nothing but its input and the PPD, opens no network
//! connection and starts no other program, so it runs inside the strict
//! sandbox that macOS applies to CUPS filters.

use std::io::{Read, Write};

use m300_profile::{options, ppd};

use crate::Env;
use crate::pipeline::prepare;

/// Runs the filter and returns its exit code: 0 on success, 1 on failure.
pub fn run(
    args: &[String],
    env: Env<'_>,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    match filter(args, env, stdin, stdout, stderr) {
        Ok(()) => 0,
        Err(message) => {
            let _ = writeln!(stderr, "ERROR: {message}");
            1
        }
    }
}

fn filter(
    args: &[String],
    env: Env<'_>,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), String> {
    if !(6..=7).contains(&args.len()) {
        return Err(format!(
            "usage: {} job-id user title copies options [file]",
            args.first().map_or("pdftom300", String::as_str)
        ));
    }
    let (title, copies, option_text) = (&args[3], &args[4], &args[5]);

    let ppd_path =
        env("PPD").ok_or("the PPD environment variable is not set; this program is run by CUPS")?;
    let ppd_bytes =
        std::fs::read(&ppd_path).map_err(|e| format!("cannot read the PPD {ppd_path}: {e}"))?;
    let queue = ppd::read(&ppd::from_bytes(&ppd_bytes)).map_err(|e| e.to_string())?;
    let (profile_id, profile) = queue
        .resolve(&options::parse(option_text))
        .map_err(|e| e.to_string())?;

    let mut pdf = Vec::new();
    match args.get(6) {
        Some(path) => {
            pdf =
                std::fs::read(path).map_err(|e| format!("cannot read the document {path}: {e}"))?;
        }
        None => {
            stdin
                .read_to_end(&mut pdf)
                .map_err(|e| format!("cannot read the document: {e}"))?;
        }
    }
    if pdf.is_empty() {
        return Err("the document is empty".to_owned());
    }

    let _ = writeln!(
        stderr,
        "INFO: preparing the job with profile {} ({profile_id})",
        profile.name
    );
    let prepared = prepare(pdf, &profile, title)?;
    for warning in &prepared.warnings {
        let _ = writeln!(stderr, "WARNING: {warning}");
    }
    if copies.parse::<u32>().is_ok_and(|n| n > 1) {
        let _ = writeln!(
            stderr,
            "WARNING: {copies} copies were asked for; the laser runs a job once, start it again on the panel"
        );
    }
    for line in prepared.summary.to_string().lines() {
        let _ = writeln!(stderr, "INFO: {line}");
    }

    stdout
        .write_all(&prepared.job)
        .and_then(|()| stdout.flush())
        .map_err(|e| format!("cannot write the job: {e}"))?;
    let _ = writeln!(stderr, "INFO: job ready, {} bytes", prepared.job.len());
    Ok(())
}
