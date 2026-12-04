//! The CUPS backend: sends a finished job to the laser through a
//! USB-to-parallel adapter.
//!
//! Run without arguments it lists the adapters it finds, which is how CUPS
//! discovers devices. Run as `m300usb job-id user title copies options
//! [file]` with the device address in `DEVICE_URI`, it sends the job.

use std::io::{Read, Write};
use std::time::Duration;

use crate::usb::{Bus, Progress, Selector, send};
use crate::{BACKEND_NAME, Env};

/// Exit code: the job was sent.
pub const OK: u8 = 0;
/// Exit code: the job could not be sent; CUPS applies the queue's error policy.
pub const FAILED: u8 = 1;
/// Exit code: the job must not be sent again by itself.
pub const CANCEL: u8 = 5;

/// Seconds to wait for the adapter to appear, unless `M300_USB_WAIT` says otherwise.
const DEFAULT_WAIT_SECONDS: u64 = 30;

/// Runs the backend and returns its exit code.
pub fn run(
    args: &[String],
    env: Env<'_>,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    bus: &mut dyn Bus,
) -> u8 {
    match args.len() {
        1 => {
            discover(stdout, stderr, bus);
            OK
        }
        6 | 7 => transfer(args, env, stdin, stderr, bus),
        _ => {
            let _ = writeln!(
                stderr,
                "ERROR: usage: {BACKEND_NAME} job-id user title copies options [file]"
            );
            FAILED
        }
    }
}

/// Prints one line per adapter in the format CUPS expects from a backend:
/// class, address, make and model, description, device ID, location.
fn discover(stdout: &mut dyn Write, stderr: &mut dyn Write, bus: &mut dyn Bus) {
    let adapters = bus.adapters().unwrap_or_else(|error| {
        let _ = writeln!(stderr, "DEBUG: {error}");
        Vec::new()
    });
    for adapter in &adapters {
        let name = adapter.name.replace('"', "'");
        let _ = writeln!(
            stdout,
            "direct {} \"Universal Laser Systems M-300\" \"M-300 via {name}\" \"MFG:Universal Laser Systems;MDL:M-300;\" \"\"",
            adapter.uri()
        );
    }
    if adapters.is_empty() {
        // Lets the queue be created before the adapter is plugged in.
        let _ = writeln!(
            stdout,
            "direct {BACKEND_NAME} \"Unknown\" \"Universal Laser Systems M-300 (USB adapter)\""
        );
    }
}

fn fail(stderr: &mut dyn Write, code: u8, message: String) -> u8 {
    let _ = writeln!(stderr, "ERROR: {message}");
    code
}

fn transfer(
    args: &[String],
    env: Env<'_>,
    stdin: &mut dyn Read,
    stderr: &mut dyn Write,
    bus: &mut dyn Bus,
) -> u8 {
    let uri = env("DEVICE_URI").unwrap_or_else(|| args[0].clone());
    let selector = match Selector::parse(&uri) {
        Ok(selector) => selector,
        Err(message) => return fail(stderr, FAILED, message),
    };

    let mut job = Vec::new();
    let read = match args.get(6) {
        Some(path) => std::fs::read(path).map(|data| job = data),
        None => stdin.read_to_end(&mut job).map(|_| ()),
    };
    if let Err(error) = read {
        return fail(stderr, FAILED, format!("cannot read the job: {error}"));
    }
    if job.is_empty() {
        return fail(stderr, FAILED, "the job is empty".to_owned());
    }

    // The adapter may be plugged in a moment after the job is started.
    let wait = env("M300_USB_WAIT")
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_WAIT_SECONDS);
    let mut waited = 0;
    let adapter = loop {
        let found = bus
            .adapters()
            .and_then(|adapters| selector.pick(&adapters).cloned());
        match found {
            Ok(adapter) => break adapter,
            Err(message) if waited >= wait => return fail(stderr, FAILED, message),
            Err(message) => {
                let _ = writeln!(stderr, "INFO: {message} Waiting.");
                std::thread::sleep(Duration::from_secs(2));
                waited += 2;
            }
        }
    };
    let mut port = match bus.open(&adapter) {
        Ok(port) => port,
        Err(message) => return fail(stderr, FAILED, message),
    };

    let total = job.len();
    let _ = writeln!(stderr, "INFO: sending {total} bytes to the laser");
    let mut last_tenth = 0;
    let mut report = |progress: Progress| match progress {
        Progress::Sent(sent) => {
            let tenth = sent * 10 / total;
            if tenth > last_tenth {
                last_tenth = tenth;
                let _ = writeln!(stderr, "INFO: sent {} % of the job", tenth * 10);
            }
        }
        Progress::Waiting(time) => {
            let _ = writeln!(
                stderr,
                "INFO: the laser is busy, waiting ({} s)",
                time.as_secs()
            );
        }
    };
    let result = send(port.as_mut(), &job, &mut report);
    match result {
        Ok(()) => {
            let _ = writeln!(
                stderr,
                "INFO: job sent; check the panel, then press Start on the laser"
            );
            OK
        }
        // A job that is partly in the laser must not be sent again by itself.
        Err(error) if error.sent > 0 => fail(stderr, CANCEL, error.to_string()),
        Err(error) => fail(stderr, FAILED, error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::WriteError;
    use crate::usb::testing::{FakeBus, prolific};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn env(uri: &'static str) -> impl Fn(&str) -> Option<String> {
        move |name| match name {
            "DEVICE_URI" => Some(uri.to_owned()),
            "M300_USB_WAIT" => Some("0".to_owned()),
            _ => None,
        }
    }

    const JOB_ARGS: [&str; 6] = ["m300usb://067b/2305", "42", "max", "part", "1", ""];

    fn run_job(bus: &mut FakeBus, uri: &'static str, job: &[u8]) -> (u8, String) {
        let mut stderr = Vec::new();
        let code = run(
            &args(&JOB_ARGS),
            &env(uri),
            &mut &job[..],
            &mut Vec::new(),
            &mut stderr,
            bus,
        );
        (code, String::from_utf8(stderr).unwrap())
    }

    #[test]
    fn discovery_lists_adapters_for_cups() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        let mut stdout = Vec::new();
        let code = run(
            &args(&["m300usb"]),
            &|_| None,
            &mut &b""[..],
            &mut stdout,
            &mut Vec::new(),
            &mut bus,
        );
        assert_eq!(code, OK);
        assert_eq!(
            String::from_utf8(stdout).unwrap(),
            "direct m300usb://067b/2305 \"Universal Laser Systems M-300\" \
             \"M-300 via Prolific Technology Inc. IEEE-1284 Controller\" \
             \"MFG:Universal Laser Systems;MDL:M-300;\" \"\"\n"
        );
    }

    #[test]
    fn discovery_without_adapters_still_offers_the_driver() {
        let mut stdout = Vec::new();
        run(
            &args(&["m300usb"]),
            &|_| None,
            &mut &b""[..],
            &mut stdout,
            &mut Vec::new(),
            &mut FakeBus::default(),
        );
        assert_eq!(
            String::from_utf8(stdout).unwrap(),
            "direct m300usb \"Unknown\" \"Universal Laser Systems M-300 (USB adapter)\"\n"
        );
    }

    #[test]
    fn a_job_from_standard_input_reaches_the_adapter() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        let job: Vec<u8> = (0..20_000).map(|i| (i % 253) as u8).collect();
        let (code, messages) = run_job(&mut bus, "m300usb://067b/2305", &job);
        assert_eq!(code, OK, "{messages}");
        assert_eq!(bus.log.borrow().received, job);
        assert!(messages.contains("INFO: sending 20000 bytes"));
        assert!(messages.contains("INFO: sent 100 % of the job"));
        assert!(messages.contains("press Start on the laser"));
    }

    #[test]
    fn a_job_from_a_file_reaches_the_adapter() {
        let path =
            std::env::temp_dir().join(format!("m300-backend-test-{}.job", std::process::id()));
        std::fs::write(&path, b"job bytes").unwrap();
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        let mut with_file = args(&JOB_ARGS);
        with_file.push(path.to_string_lossy().into_owned());
        let code = run(
            &with_file,
            &env("m300usb:"),
            &mut &b""[..],
            &mut Vec::new(),
            &mut Vec::new(),
            &mut bus,
        );
        let _ = std::fs::remove_file(&path);
        assert_eq!(code, OK);
        assert_eq!(bus.log.borrow().received, b"job bytes");
    }

    #[test]
    fn a_missing_adapter_fails_without_cancelling() {
        let (code, messages) = run_job(&mut FakeBus::default(), "m300usb://067b/2305", b"job");
        assert_eq!(code, FAILED);
        assert!(
            messages.contains("ERROR: the USB adapter was not found; is it plugged in?"),
            "{messages}"
        );
    }

    #[test]
    fn an_adapter_that_cannot_be_opened_fails() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            open_error: Some("cannot claim the USB adapter: access denied".into()),
            ..FakeBus::default()
        };
        let (code, messages) = run_job(&mut bus, "m300usb:", b"job");
        assert_eq!(code, FAILED);
        assert!(messages.contains("access denied"));
    }

    #[test]
    fn a_transfer_that_stops_midway_cancels_the_job() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        bus.script.push_back(Ok(4096));
        bus.script.push_back(Err(WriteError::Failed {
            written: 0,
            reason: "device disconnected".into(),
        }));
        let (code, messages) = run_job(&mut bus, "m300usb:", &[7u8; 10_000]);
        assert_eq!(code, CANCEL);
        assert!(messages.contains("after 4096 of 10000 bytes"), "{messages}");
        assert!(messages.contains("switch it off and on"), "{messages}");
    }

    #[test]
    fn a_transfer_that_never_starts_may_be_retried() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        bus.script.push_back(Err(WriteError::Failed {
            written: 0,
            reason: "pipe error".into(),
        }));
        let (code, _) = run_job(&mut bus, "m300usb:", &[7u8; 100]);
        assert_eq!(code, FAILED);
    }

    #[test]
    fn bad_input_is_reported() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        let (code, messages) = run_job(&mut bus, "usb://Brother/HL", b"job");
        assert_eq!(code, FAILED);
        assert!(messages.contains("is not a device address"));

        let (code, messages) = run_job(&mut bus, "m300usb:", b"");
        assert_eq!(code, FAILED);
        assert!(messages.contains("the job is empty"));

        let mut stderr = Vec::new();
        let code = run(
            &args(&["m300usb", "1", "2"]),
            &|_| None,
            &mut &b""[..],
            &mut Vec::new(),
            &mut stderr,
            &mut bus,
        );
        assert_eq!(code, FAILED);
        assert!(
            String::from_utf8(stderr)
                .unwrap()
                .contains("usage: m300usb")
        );

        let mut missing = args(&JOB_ARGS);
        missing.push("/nonexistent/m300.job".into());
        let mut stderr = Vec::new();
        let code = run(
            &missing,
            &env("m300usb:"),
            &mut &b""[..],
            &mut Vec::new(),
            &mut stderr,
            &mut bus,
        );
        assert_eq!(code, FAILED);
        assert!(
            String::from_utf8(stderr)
                .unwrap()
                .contains("cannot read the job")
        );
    }
}
