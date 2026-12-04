//! Sending a job to the laser through a USB-to-parallel adapter.
//!
//! The adapter is a USB printer-class device with one bulk OUT endpoint. It
//! can be left stalled by an earlier transfer, so the endpoint's halt is
//! cleared before writing, and a transfer that stops is reported with how far
//! it got: the laser then holds part of a job and must be restarted.

use std::fmt;
use std::time::Duration;

use nusb::MaybeFuture;
use nusb::descriptors::TransferType;
use nusb::transfer::{Bulk, Direction, Out, TransferError};

use crate::BACKEND_NAME;

/// USB interface class of printers.
const PRINTER_CLASS: u8 = 7;

/// Bytes handed to the adapter at a time.
pub const CHUNK: usize = 4096;

/// How long one write may take before the laser counts as busy.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(60);

/// How long the laser may stay busy before the transfer is given up.
pub const BUSY_LIMIT: Duration = Duration::from_secs(600);

/// A USB printer-class device, normally the USB-to-parallel adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    /// USB vendor identifier.
    pub vendor_id: u16,
    /// USB product identifier.
    pub product_id: u16,
    /// Serial number, if the device has one.
    pub serial: Option<String>,
    /// Manufacturer and product name as the device reports them.
    pub name: String,
}

impl Adapter {
    /// The device URI that selects this adapter.
    pub fn uri(&self) -> String {
        let mut uri = format!(
            "{BACKEND_NAME}://{:04x}/{:04x}",
            self.vendor_id, self.product_id
        );
        if let Some(serial) = self.serial.as_deref().filter(|s| is_plain(s)) {
            uri.push_str("?serial=");
            uri.push_str(serial);
        }
        uri
    }
}

fn is_plain(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Which adapter a device URI asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Selector {
    /// Vendor and product identifier, or `None` for "the only adapter".
    pub ids: Option<(u16, u16)>,
    /// Serial number, if one is required.
    pub serial: Option<String>,
}

impl Selector {
    /// Reads a device URI such as `m300usb://067b/2305?serial=A1`, or
    /// `m300usb:` for "the only adapter".
    pub fn parse(uri: &str) -> Result<Self, String> {
        let bad =
            || format!("{uri:?} is not a device address; it looks like {BACKEND_NAME}://067b/2305");
        let rest = uri
            .strip_prefix(BACKEND_NAME)
            .and_then(|r| r.strip_prefix(':'))
            .ok_or_else(bad)?;
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            return Ok(Selector::default());
        }
        let (ids, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (vendor, product) = ids.split_once('/').ok_or_else(bad)?;
        let hex = |text: &str| u16::from_str_radix(text, 16).map_err(|_| bad());
        let serial = query
            .split('&')
            .find_map(|part| part.strip_prefix("serial="))
            .map(str::to_owned);
        Ok(Selector {
            ids: Some((hex(vendor)?, hex(product)?)),
            serial,
        })
    }

    /// Whether an adapter is the one asked for.
    pub fn matches(&self, adapter: &Adapter) -> bool {
        self.ids
            .is_none_or(|ids| ids == (adapter.vendor_id, adapter.product_id))
            && self
                .serial
                .as_ref()
                .is_none_or(|serial| adapter.serial.as_ref() == Some(serial))
    }

    /// Picks the adapter asked for from those present.
    pub fn pick<'a>(&self, adapters: &'a [Adapter]) -> Result<&'a Adapter, String> {
        let found: Vec<&Adapter> = adapters.iter().filter(|a| self.matches(a)).collect();
        match found[..] {
            [one] => Ok(one),
            [] => Err("the USB adapter was not found; is it plugged in?".to_owned()),
            _ => {
                let uris: Vec<String> = found.iter().map(|a| a.uri()).collect();
                Err(format!(
                    "several USB adapters match; choose one of {}",
                    uris.join(", ")
                ))
            }
        }
    }
}

/// Why a write did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// The time ran out; the laser is busy or not taking data.
    Timeout {
        /// Bytes that were accepted before.
        written: usize,
    },
    /// The adapter signalled a stall.
    Stall {
        /// Bytes that were accepted before.
        written: usize,
    },
    /// Anything else, such as the adapter being unplugged.
    Failed {
        /// Bytes that were accepted before.
        written: usize,
        /// What happened.
        reason: String,
    },
}

/// An open connection to an adapter.
pub trait Port {
    /// Clears a stall on the output endpoint.
    fn clear_halt(&mut self) -> Result<(), String>;
    /// Writes a chunk and returns how many bytes were accepted.
    fn write(&mut self, chunk: &[u8], timeout: Duration) -> Result<usize, WriteError>;
    /// Resets the adapter after a failed transfer.
    fn reset(&mut self);
}

/// The computer's USB devices.
pub trait Bus {
    /// Lists the printer-class devices that are plugged in.
    fn adapters(&mut self) -> Result<Vec<Adapter>, String>;
    /// Opens an adapter for writing.
    fn open(&mut self, adapter: &Adapter) -> Result<Box<dyn Port>, String>;
}

/// A transfer that stopped before the end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendError {
    /// Bytes the adapter accepted.
    pub sent: usize,
    /// Size of the job.
    pub total: usize,
    /// What happened.
    pub reason: String,
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the transfer stopped after {} of {} bytes: {}.",
            self.sent, self.total, self.reason
        )?;
        if self.sent > 0 {
            write!(
                f,
                " The laser holds part of the job: switch it off and on before sending again."
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for SendError {}

/// What happens during a transfer, for progress messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// This many of the job's bytes have been accepted.
    Sent(usize),
    /// The laser has not taken data for this long.
    Waiting(Duration),
}

/// Sends a job through an open port.
pub fn send(
    port: &mut dyn Port,
    data: &[u8],
    progress: &mut dyn FnMut(Progress),
) -> Result<(), SendError> {
    let total = data.len();
    let fail = |sent: usize, reason: String| SendError {
        sent,
        total,
        reason,
    };
    // A stall left over from an earlier transfer would block the first write.
    let _ = port.clear_halt();

    let mut sent = 0;
    let mut waited = Duration::ZERO;
    let mut stalls = 0;
    while sent < total {
        let end = (sent + CHUNK).min(total);
        match port.write(&data[sent..end], WRITE_TIMEOUT) {
            Ok(written) if written > 0 => {
                sent += written;
                waited = Duration::ZERO;
                stalls = 0;
                progress(Progress::Sent(sent));
            }
            Ok(_) => {
                waited += WRITE_TIMEOUT;
                if waited >= BUSY_LIMIT {
                    port.reset();
                    return Err(fail(sent, "the laser stopped accepting data".to_owned()));
                }
                progress(Progress::Waiting(waited));
            }
            Err(WriteError::Timeout { written }) => {
                sent += written;
                waited += WRITE_TIMEOUT;
                if waited >= BUSY_LIMIT {
                    port.reset();
                    return Err(fail(sent, "the laser stopped accepting data".to_owned()));
                }
                progress(Progress::Waiting(waited));
            }
            Err(WriteError::Stall { written }) => {
                sent += written;
                stalls += 1;
                if stalls > 3 || port.clear_halt().is_err() {
                    port.reset();
                    return Err(fail(
                        sent,
                        "the USB adapter stalled; check the parallel cable".to_owned(),
                    ));
                }
            }
            Err(WriteError::Failed { written, reason }) => {
                port.reset();
                return Err(fail(sent + written, reason));
            }
        }
    }
    Ok(())
}

/// The real USB devices of this computer.
pub struct System;

struct SystemPort {
    device: nusb::Device,
    endpoint: nusb::Endpoint<Bulk, Out>,
}

impl Port for SystemPort {
    fn clear_halt(&mut self) -> Result<(), String> {
        self.endpoint.clear_halt().wait().map_err(|e| e.to_string())
    }

    fn write(&mut self, chunk: &[u8], timeout: Duration) -> Result<usize, WriteError> {
        let completion = self
            .endpoint
            .transfer_blocking(chunk.to_vec().into(), timeout);
        let written = completion.actual_len;
        match completion.status {
            Ok(()) => Ok(written),
            Err(TransferError::Cancelled) => Err(WriteError::Timeout { written }),
            Err(TransferError::Stall) => Err(WriteError::Stall { written }),
            Err(error) => Err(WriteError::Failed {
                written,
                reason: error.to_string(),
            }),
        }
    }

    fn reset(&mut self) {
        let _ = self.device.reset().wait();
    }
}

fn describe(info: &nusb::DeviceInfo) -> Adapter {
    let name = [info.manufacturer_string(), info.product_string()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    Adapter {
        vendor_id: info.vendor_id(),
        product_id: info.product_id(),
        serial: info.serial_number().map(str::to_owned),
        name: if name.is_empty() {
            "USB printer adapter".to_owned()
        } else {
            name
        },
    }
}

fn printers() -> Result<Vec<nusb::DeviceInfo>, String> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| format!("cannot list USB devices: {e}"))?;
    Ok(devices
        .filter(|d| d.interfaces().any(|i| i.class() == PRINTER_CLASS))
        .collect())
}

impl Bus for System {
    fn adapters(&mut self) -> Result<Vec<Adapter>, String> {
        Ok(printers()?.iter().map(describe).collect())
    }

    fn open(&mut self, adapter: &Adapter) -> Result<Box<dyn Port>, String> {
        let info = printers()?
            .into_iter()
            .find(|info| describe(info) == *adapter)
            .ok_or("the USB adapter was unplugged")?;
        let failed =
            |what: &str, error: nusb::Error| format!("cannot {what} the USB adapter: {error}");
        let device = info.open().wait().map_err(|e| failed("open", e))?;
        let number = info
            .interfaces()
            .find(|i| i.class() == PRINTER_CLASS)
            .map(|i| i.interface_number())
            .ok_or("the USB device has no printer interface")?;
        // On Linux the kernel's usblp driver holds the interface.
        let interface = device
            .detach_and_claim_interface(number)
            .wait()
            .map_err(|e| failed("claim", e))?;
        let address = interface
            .descriptors()
            .flat_map(|alt| alt.endpoints().collect::<Vec<_>>())
            .find(|e| e.direction() == Direction::Out && e.transfer_type() == TransferType::Bulk)
            .map(|e| e.address())
            .ok_or("the USB adapter has no output endpoint")?;
        let endpoint = interface
            .endpoint::<Bulk, Out>(address)
            .map_err(|e| failed("use the output of", e))?;
        Ok(Box::new(SystemPort { device, endpoint }))
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! A simulated adapter for tests.
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    /// What the simulated adapter saw.
    #[derive(Debug, Default)]
    pub struct Log {
        pub received: Vec<u8>,
        pub chunk_sizes: Vec<usize>,
        pub events: Vec<&'static str>,
    }

    /// A port that follows a script: one entry per write, then plain success.
    pub struct FakePort {
        pub log: Rc<RefCell<Log>>,
        pub script: VecDeque<Result<usize, WriteError>>,
        /// Whether the endpoint starts out stalled, as after a failed job.
        pub stalled: bool,
    }

    impl Port for FakePort {
        fn clear_halt(&mut self) -> Result<(), String> {
            self.log.borrow_mut().events.push("clear_halt");
            self.stalled = false;
            Ok(())
        }

        fn write(&mut self, chunk: &[u8], _: Duration) -> Result<usize, WriteError> {
            if self.stalled {
                return Err(WriteError::Stall { written: 0 });
            }
            let result = self.script.pop_front().unwrap_or(Ok(chunk.len()));
            let accepted = match &result {
                Ok(n) => (*n).min(chunk.len()),
                Err(
                    WriteError::Timeout { written }
                    | WriteError::Stall { written }
                    | WriteError::Failed { written, .. },
                ) => *written,
            };
            let mut log = self.log.borrow_mut();
            log.received.extend_from_slice(&chunk[..accepted]);
            log.chunk_sizes.push(chunk.len());
            result.map(|_| accepted)
        }

        fn reset(&mut self) {
            self.log.borrow_mut().events.push("reset");
        }
    }

    /// A bus with scripted adapters.
    #[derive(Default)]
    pub struct FakeBus {
        pub adapters: Vec<Adapter>,
        pub log: Rc<RefCell<Log>>,
        pub script: VecDeque<Result<usize, WriteError>>,
        pub stalled: bool,
        pub open_error: Option<String>,
    }

    impl Bus for FakeBus {
        fn adapters(&mut self) -> Result<Vec<Adapter>, String> {
            Ok(self.adapters.clone())
        }

        fn open(&mut self, _: &Adapter) -> Result<Box<dyn Port>, String> {
            if let Some(error) = &self.open_error {
                return Err(error.clone());
            }
            Ok(Box::new(FakePort {
                log: Rc::clone(&self.log),
                script: std::mem::take(&mut self.script),
                stalled: self.stalled,
            }))
        }
    }

    pub fn prolific() -> Adapter {
        Adapter {
            vendor_id: 0x067b,
            product_id: 0x2305,
            serial: None,
            name: "Prolific Technology Inc. IEEE-1284 Controller".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    fn port(script: Vec<Result<usize, WriteError>>, stalled: bool) -> (FakePort, Rc<RefCell<Log>>) {
        let log = Rc::new(RefCell::new(Log::default()));
        (
            FakePort {
                log: Rc::clone(&log),
                script: VecDeque::from(script),
                stalled,
            },
            log,
        )
    }

    fn job(size: usize) -> Vec<u8> {
        (0..size).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn a_job_is_sent_whole_in_chunks() {
        let (mut port, log) = port(vec![], false);
        let data = job(10_000);
        let mut reports = Vec::new();
        send(&mut port, &data, &mut |p| reports.push(p)).unwrap();
        let log = log.borrow();
        assert_eq!(log.received, data);
        assert_eq!(log.chunk_sizes, vec![4096, 4096, 1808]);
        assert_eq!(
            reports,
            vec![
                Progress::Sent(4096),
                Progress::Sent(8192),
                Progress::Sent(10_000)
            ]
        );
    }

    #[test]
    fn a_stall_left_by_an_earlier_job_is_cleared_first() {
        let (mut port, log) = port(vec![], true);
        let data = job(5000);
        send(&mut port, &data, &mut |_| {}).unwrap();
        assert_eq!(log.borrow().events, vec!["clear_halt"]);
        assert_eq!(log.borrow().received, data);
    }

    #[test]
    fn partial_writes_continue_where_they_stopped() {
        let (mut port, log) = port(vec![Ok(1000), Ok(96)], false);
        let data = job(6000);
        send(&mut port, &data, &mut |_| {}).unwrap();
        assert_eq!(log.borrow().received, data);
    }

    #[test]
    fn a_busy_laser_is_waited_for() {
        let (mut port, log) = port(
            vec![
                Ok(4096),
                Err(WriteError::Timeout { written: 0 }),
                Err(WriteError::Timeout { written: 0 }),
            ],
            false,
        );
        let data = job(6000);
        let mut reports = Vec::new();
        send(&mut port, &data, &mut |p| reports.push(p)).unwrap();
        assert_eq!(log.borrow().received, data);
        assert!(reports.contains(&Progress::Waiting(WRITE_TIMEOUT * 2)));
    }

    #[test]
    fn a_laser_that_stays_busy_ends_the_transfer() {
        let waits = (BUSY_LIMIT.as_secs() / WRITE_TIMEOUT.as_secs()) as usize;
        let mut script = vec![Ok(4096)];
        script.extend((0..waits).map(|_| Err(WriteError::Timeout { written: 0 })));
        let (mut port, log) = port(script, false);
        let error = send(&mut port, &job(6000), &mut |_| {}).unwrap_err();
        assert_eq!((error.sent, error.total), (4096, 6000));
        let text = error.to_string();
        assert!(text.contains("after 4096 of 6000 bytes"), "{text}");
        assert!(text.contains("stopped accepting data"), "{text}");
        assert!(text.contains("switch it off and on"), "{text}");
        assert_eq!(log.borrow().events.last(), Some(&"reset"));
    }

    #[test]
    fn a_stall_during_the_transfer_is_cleared_and_retried() {
        let (mut port, log) = port(
            vec![Ok(4096), Err(WriteError::Stall { written: 100 })],
            false,
        );
        let data = job(6000);
        send(&mut port, &data, &mut |_| {}).unwrap();
        assert_eq!(log.borrow().received, data);
        assert_eq!(log.borrow().events, vec!["clear_halt", "clear_halt"]);
    }

    #[test]
    fn repeated_stalls_end_the_transfer_and_reset_the_adapter() {
        let script = (0..5)
            .map(|_| Err(WriteError::Stall { written: 0 }))
            .collect();
        let (mut port, log) = port(script, false);
        let error = send(&mut port, &job(100), &mut |_| {}).unwrap_err();
        assert_eq!(error.sent, 0);
        assert!(
            error
                .to_string()
                .contains("stalled; check the parallel cable")
        );
        assert!(
            !error.to_string().contains("switch it off"),
            "nothing reached the laser"
        );
        assert_eq!(log.borrow().events.last(), Some(&"reset"));
    }

    #[test]
    fn an_unplugged_adapter_ends_the_transfer() {
        let script = vec![
            Ok(4096),
            Err(WriteError::Failed {
                written: 10,
                reason: "device disconnected".into(),
            }),
        ];
        let (mut port, _) = port(script, false);
        let error = send(&mut port, &job(9000), &mut |_| {}).unwrap_err();
        assert_eq!(error.sent, 4106);
        assert!(error.to_string().contains("device disconnected"));
    }

    #[test]
    fn device_addresses_round_trip() {
        let mut adapter = prolific();
        assert_eq!(adapter.uri(), "m300usb://067b/2305");
        assert!(Selector::parse(&adapter.uri()).unwrap().matches(&adapter));
        adapter.serial = Some("A1-b2".into());
        assert_eq!(adapter.uri(), "m300usb://067b/2305?serial=A1-b2");
        let selector = Selector::parse(&adapter.uri()).unwrap();
        assert_eq!(
            selector,
            Selector {
                ids: Some((0x067b, 0x2305)),
                serial: Some("A1-b2".into())
            }
        );
        assert!(selector.matches(&adapter));
        assert!(
            !selector.matches(&prolific()),
            "the serial number must match"
        );
        adapter.serial = Some("odd serial/?".into());
        assert_eq!(
            adapter.uri(),
            "m300usb://067b/2305",
            "unsafe serials are left out"
        );

        assert_eq!(Selector::parse("m300usb:").unwrap(), Selector::default());
        assert_eq!(Selector::parse("m300usb://").unwrap(), Selector::default());
        for bad in [
            "usb://067b/2305",
            "m300usb://067b",
            "m300usb://xyz/2305",
            "m300usb",
        ] {
            assert!(
                Selector::parse(bad)
                    .unwrap_err()
                    .contains("is not a device address"),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_right_adapter_is_picked() {
        let other = Adapter {
            vendor_id: 0x04b8,
            product_id: 0x0005,
            serial: Some("X".into()),
            name: "Printer".into(),
        };
        let both = [prolific(), other.clone()];
        assert_eq!(
            Selector::parse("m300usb://067b/2305")
                .unwrap()
                .pick(&both)
                .unwrap(),
            &both[0]
        );
        assert_eq!(Selector::default().pick(&both[..1]).unwrap(), &both[0]);
        let several = Selector::default().pick(&both).unwrap_err();
        assert!(
            several.contains("several USB adapters")
                && several.contains("m300usb://04b8/0005?serial=X"),
            "{several}"
        );
        assert!(
            Selector::default()
                .pick(&[])
                .unwrap_err()
                .contains("is it plugged in")
        );
        assert!(
            Selector::parse("m300usb://1111/2222")
                .unwrap()
                .pick(&both)
                .unwrap_err()
                .contains("not found")
        );
    }
}
