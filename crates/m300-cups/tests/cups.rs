//! Prints through a real CUPS server.
//!
//! The test starts its own `cupsd` as the current user, in a scratch
//! directory and on a spare local port, so it needs no administrator rights
//! and leaves the system's printing alone. It creates a queue from the
//! generated PPD and prints to it with `lp`, as any application would.
//!
//! On macOS that server runs filters inside the CUPS sandbox. A program
//! built in the Nix shell links a library from `/nix/store`, which the strict
//! sandbox blocks, so the test asks for the relaxed mode unless
//! `M300_CUPS_SANDBOX=strict` is set. The release build, which links only
//! system libraries, is tested in strict mode.
//!
//! Needs `cupsd`, `lp`, `lpadmin`, `lpstat` and `lpinfo`. Where they are
//! missing the test is skipped with a note, unless `M300_REQUIRE_CUPSD` is
//! set. The `cupsd` that comes with macOS counts as missing: only root may
//! run it. On macOS the system's server is tested by
//! `packaging/test-install.sh` instead.

mod common;

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::{Sandbox, fixture, text};

fn find(tool: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    dirs.extend(["/usr/sbin", "/usr/bin"].map(PathBuf::from));
    // A program we may not read cannot be run by us either: the cupsd that
    // comes with macOS is for root only.
    dirs.into_iter()
        .map(|dir| dir.join(tool))
        .find(|path| path.is_file() && std::fs::File::open(path).is_ok())
}

fn output_of(program: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| text(&output.stdout).trim().to_owned())
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            let _ = std::fs::copy(entry.path(), &target);
        }
    }
}

struct Server {
    child: Child,
    address: String,
    root: PathBuf,
}

impl Server {
    fn tool(&self, name: &str, args: &[&str]) -> std::process::Output {
        Command::new(find(name).unwrap_or_else(|| panic!("{name} not found")))
            .args(args)
            .env("CUPS_SERVER", &self.address)
            .env("LC_ALL", "C")
            .output()
            .unwrap()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.root.join("log/error_log")).unwrap_or_default()
    }

    /// Waits until no job is waiting or printing.
    fn wait_for_jobs(&self) {
        let start = Instant::now();
        loop {
            let pending = text(&self.tool("lpstat", &["-W", "not-completed", "-o"]).stdout);
            if pending.trim().is_empty() {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "jobs did not finish:\n{pending}\n{}",
                self.log()
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts a private CUPS server whose only extra backend is ours.
fn start(sandbox: &Sandbox) -> Option<Server> {
    let missing: Vec<&str> = ["cupsd", "lp", "lpadmin", "lpstat", "lpinfo"]
        .into_iter()
        .filter(|t| find(t).is_none())
        .collect();
    if !missing.is_empty() {
        assert!(
            std::env::var_os("M300_REQUIRE_CUPSD").is_none_or(|v| v.is_empty()),
            "not found: {}",
            missing.join(", ")
        );
        eprintln!("skipped: {} not installed", missing.join(", "));
        return None;
    }

    let root = sandbox.path("cups");
    for dir in [
        "etc",
        "run",
        "cache",
        "spool/tmp",
        "log",
        "bin/backend",
        "bin/filter",
    ] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    // The server's own helper programs, without the stock backends: device
    // discovery then only runs ours and stays quick.
    let config = find("cups-config");
    let ask = |what: &str| config.as_deref().and_then(|c| output_of(c, &[what]));
    let server_bin = ask("--serverbin").map(PathBuf::from).or_else(|| {
        ["/usr/lib/cups", "/usr/libexec/cups"]
            .map(PathBuf::from)
            .into_iter()
            .find(|p| p.is_dir())
    });
    if let Some(server_bin) = &server_bin {
        for part in [
            "daemon", "filter", "cgi-bin", "monitor", "notifier", "command",
        ] {
            if server_bin.join(part).is_dir() {
                copy_tree(&server_bin.join(part), &root.join("bin").join(part));
            }
        }
    }
    std::fs::copy(sandbox.path("m300usb"), root.join("bin/backend/m300usb")).unwrap();
    let data_dir = ask("--datadir").unwrap_or_else(|| "/usr/share/cups".to_owned());

    let user = output_of(Path::new("id"), &["-un"]).expect("id -un");
    let group = output_of(Path::new("id"), &["-gn"]).expect("id -gn");
    let mode = std::env::var("M300_CUPS_SANDBOX").unwrap_or_else(|_| "relaxed".to_owned());
    let r = root.display();
    std::fs::write(
        root.join("etc/cups-files.conf"),
        format!(
            "FileDevice Yes\nUser {user}\nGroup {group}\nSystemGroup {group}\n\
             ServerRoot {r}/etc\nStateDir {r}/run\nCacheDir {r}/cache\nDataDir {data_dir}\n\
             RequestRoot {r}/spool\nTempDir {r}/spool/tmp\nServerBin {r}/bin\n\
             AccessLog {r}/log/access_log\nErrorLog {r}/log/error_log\nPageLog {r}/log/page_log\n\
             Sandboxing {mode}\n"
        ),
    )
    .unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    std::fs::write(
        root.join("etc/cupsd.conf"),
        format!(
            "Listen 127.0.0.1:{port}\nLogLevel debug\nWebInterface No\nDefaultAuthType None\n\
             <Location />\n  Order allow,deny\n  Allow all\n</Location>\n\
             <Policy default>\n  <Limit All>\n    Order deny,allow\n  </Limit>\n</Policy>\n"
        ),
    )
    .unwrap();

    // On Linux a copy of the server is run: some distributions confine the
    // installed program to the system's own directories.
    let installed = find("cupsd").unwrap();
    let copy = root.join("cupsd");
    let program = if cfg!(target_os = "linux") && std::fs::copy(&installed, &copy).is_ok() {
        copy
    } else {
        installed
    };
    let child = Command::new(&program)
        .arg("-f")
        .arg("-c")
        .arg(root.join("etc/cupsd.conf"))
        .arg("-s")
        .arg(root.join("etc/cups-files.conf"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("cannot start {}: {e}", program.display()));
    let server = Server {
        child,
        address: format!("127.0.0.1:{port}"),
        root,
    };
    let start = Instant::now();
    while TcpStream::connect(&server.address).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "cupsd did not start:\n{}",
            server.log()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    Some(server)
}

#[test]
fn printing_through_cups_produces_the_laser_job() {
    let sandbox = Sandbox::new("cups");
    let Some(server) = start(&sandbox) else {
        return;
    };

    // Device discovery finds our backend.
    let devices = text(&server.tool("lpinfo", &["-v"]).stdout);
    assert!(
        devices.contains("direct m300usb"),
        "lpinfo -v:\n{devices}\n{}",
        server.log()
    );

    // A queue that writes to a file instead of the laser.
    let ppd = sandbox.ppd();
    let out = sandbox.path("laser.out");
    std::fs::write(&out, "").unwrap();
    let device = format!("file:{}", out.display());
    let ppd_path = ppd.to_string_lossy();
    let created = server.tool(
        "lpadmin",
        &[
            "-p",
            "M300",
            "-E",
            "-v",
            &device,
            "-P",
            &ppd_path,
            "-o",
            "printer-error-policy=abort-job",
        ],
    );
    assert!(
        created.status.success(),
        "lpadmin: {}\n{}",
        text(&created.stderr),
        server.log()
    );

    // The queue offers the driver's options.
    let offered = text(&server.tool("lpoptions", &["-p", "M300", "-l"]).stdout);
    assert!(
        offered.contains("Profile/Material profile:") && offered.contains("*wood"),
        "{offered}"
    );
    assert!(
        offered.contains("EngraveDPI/Engraving resolution: *Profile 1000 500 333 250 200"),
        "{offered}"
    );

    // Print as an application would.
    let document = fixture("corpus/windows-test.quartz.pdf");
    let printed = server.tool(
        "lp",
        &[
            "-d",
            "M300",
            "-t",
            "Bracket v2",
            "-o",
            "Profile=cork",
            "-o",
            "EngraveDPI=250",
            &document.to_string_lossy(),
        ],
    );
    assert!(printed.status.success(), "lp: {}", text(&printed.stderr));
    server.wait_for_jobs();

    let job = std::fs::read(&out).unwrap();
    assert!(!job.is_empty(), "nothing was written:\n{}", server.log());
    let expected = sandbox.path("expected.m300");
    let rendered = sandbox.m300(&[
        "render",
        &document.to_string_lossy(),
        "--ppd",
        &ppd.to_string_lossy(),
        "--profile",
        "cork",
        "-o",
        "EngraveDPI=250",
        "--job",
        &expected.to_string_lossy(),
    ]);
    assert!(rendered.status.success(), "{}", text(&rendered.stderr));
    let simulation = m300_core::simulate::simulate(&job).expect("a valid job");
    assert_eq!(
        simulation.name.as_deref(),
        Some("Bracket v2-01"),
        "the job title reaches the panel"
    );
    assert_eq!(simulation.step, 4, "250 dpi");
    // Apart from the name, the job is what `m300 render` predicts.
    let renamed = text(&job).replace("Bracket v2-01", "windows-test-01");
    assert!(
        renamed == text(&std::fs::read(&expected).unwrap()),
        "the job differs from the preview"
    );

    // The queue's saved defaults apply to later jobs.
    let saved = server.tool("lpadmin", &["-p", "M300", "-o", "Profile=leather"]);
    assert!(saved.status.success(), "{}", text(&saved.stderr));
    std::fs::write(&out, "").unwrap();
    assert!(
        server
            .tool("lp", &["-d", "M300", &document.to_string_lossy()])
            .status
            .success()
    );
    server.wait_for_jobs();
    let simulation =
        m300_core::simulate::simulate(&std::fs::read(&out).unwrap()).expect("a valid job");
    assert_eq!(
        simulation.engraved[0].pen.power_percent(),
        34.0,
        "leather engraves at 34 %"
    );

    // A job that cannot be made is held with the reason as the printer's
    // status, and nothing reaches the laser.
    std::fs::write(&out, "").unwrap();
    let bad = server.tool(
        "lp",
        &[
            "-d",
            "M300",
            "-o",
            "pen-black-speed=0",
            &document.to_string_lossy(),
        ],
    );
    assert!(bad.status.success(), "{}", text(&bad.stderr));
    let start = Instant::now();
    while !server.log().contains("Job stopped due to filter errors") {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the job did not fail:\n{}",
            server.log()
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(
        std::fs::read(&out).unwrap().is_empty(),
        "a failed job must not reach the laser"
    );
    let status = text(&server.tool("lpstat", &["-p", "M300"]).stdout);
    assert!(
        status.contains("pen black: speed is 0"),
        "the reason is shown to the user:\n{status}"
    );
    assert!(server.tool("cancel", &["-a", "M300"]).status.success());
}
