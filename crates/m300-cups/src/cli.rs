//! The admin tool: sets up the print queue, manages profiles, and lets a job
//! be checked without burning it. It is not a second way to print; printing
//! goes through CUPS.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use m300_core::decode::parse;
use m300_core::simulate::{render, simulate};
use m300_profile::ppd::{self, QueueSettings};
use m300_profile::{PEN_NAMES, PenMode, Profile, ProfileSet, las, options};

use crate::pipeline::prepare;
use crate::usb::{self, Bus, Progress, Selector};
use crate::{BACKEND_NAME, Env, FILTER_NAME};

/// Where the profiles file lives unless `M300_PROFILES` says otherwise.
pub const PROFILES_PATH: &str = if cfg!(target_os = "macos") {
    "/Library/Application Support/m300/profiles.toml"
} else {
    "/etc/m300/profiles.toml"
};

/// How CUPS should run the filter: by path on macOS, where the filter cannot
/// be installed in CUPS's own directory, and by name elsewhere.
pub const FILTER_PATH: &str = if cfg!(target_os = "macos") {
    "/Library/Printers/M300/pdftom300"
} else {
    FILTER_NAME
};

#[derive(Parser)]
#[command(name = "m300", version, about = "Driver for the Universal Laser Systems M-300", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create or update the print queue
    Setup {
        /// Name of the print queue
        #[arg(long, default_value = "M300")]
        queue: String,
        /// Device address, as listed by `lpinfo -v`; found automatically if there is one candidate
        #[arg(long)]
        device: Option<String>,
        /// Profiles file to use instead of the installed one
        #[arg(long)]
        profiles: Option<PathBuf>,
        /// Filter program as CUPS should run it
        #[arg(long)]
        filter: Option<String>,
        /// Show what would be done without doing it
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the PPD file for the profiles
    Ppd {
        /// Profiles file to use instead of the installed one
        #[arg(long)]
        profiles: Option<PathBuf>,
        /// Filter program as CUPS should run it
        #[arg(long)]
        filter: Option<String>,
    },
    /// List, inspect, create and import profiles
    Profiles {
        #[command(subcommand)]
        action: ProfileAction,
    },
    /// List the USB adapters the laser may be connected to
    Devices,
    /// Turn a PDF into a job without sending it, to check what it will do
    Render {
        /// The PDF to read
        input: PathBuf,
        /// Profile to use; default: the default profile
        #[arg(long)]
        profile: Option<String>,
        /// Job option as NAME=VALUE, as in the print dialog; may be repeated
        #[arg(short = 'o', value_name = "NAME=VALUE")]
        option: Vec<String>,
        /// Profiles file to use instead of the installed one
        #[arg(long, conflicts_with = "ppd")]
        profiles: Option<PathBuf>,
        /// Take profiles and defaults from this PPD, as the filter does
        #[arg(long)]
        ppd: Option<PathBuf>,
        /// Write the job to this file
        #[arg(long)]
        job: Option<PathBuf>,
        /// Write a picture of what the job does to this PNG file
        #[arg(long)]
        preview: Option<PathBuf>,
        /// Resolution of the preview in pixels per inch
        #[arg(long, default_value_t = 100)]
        preview_ppi: u32,
    },
    /// Print a readable listing of a job file
    Decode {
        /// The job file
        job: PathBuf,
    },
    /// Send a job file straight to the laser, without CUPS
    Send {
        /// The job file
        job: PathBuf,
        /// Device address such as m300usb://067b/2305, or a device file such as /dev/usb/lp0
        #[arg(long, default_value = "m300usb:")]
        device: String,
    },
}

#[derive(Subcommand)]
enum ProfileAction {
    /// List the profiles
    List {
        /// Profiles file to use instead of the installed one
        #[arg(long)]
        profiles: Option<PathBuf>,
    },
    /// Show one profile's settings
    Show {
        /// The profile's identifier
        id: String,
        /// Profiles file to use instead of the installed one
        #[arg(long)]
        profiles: Option<PathBuf>,
    },
    /// Print where the profiles file is
    Path,
    /// Check a profiles file for mistakes
    Check {
        /// The file to check; default: the installed one
        file: Option<PathBuf>,
    },
    /// Write the built-in profiles to the profiles file, to edit them
    Init {
        /// Replace an existing file
        #[arg(long)]
        force: bool,
        /// Write to this file instead of the installed one
        #[arg(long)]
        profiles: Option<PathBuf>,
    },
    /// Add the settings saved by the Windows driver (a .LAS file) as a profile
    ImportLas {
        /// The .LAS file
        file: PathBuf,
        /// Identifier for the new profile: lower-case letters, digits, hyphens
        #[arg(long)]
        id: String,
        /// Name shown in the print dialog; default: the identifier
        #[arg(long)]
        name: Option<String>,
        /// Profiles file to change instead of the installed one
        #[arg(long)]
        profiles: Option<PathBuf>,
    },
}

/// Runs another program and returns its exit status and standard output.
pub type Exec<'a> = &'a mut dyn FnMut(&str, &[String]) -> Result<(bool, String), String>;

/// The parts of the computer the tool touches, so tests can replace them.
pub struct Host<'a> {
    /// USB devices.
    pub bus: &'a mut dyn Bus,
    /// Runs `lpadmin` and `lpinfo`.
    pub exec: Exec<'a>,
}

fn system_exec(program: &str, args: &[String]) -> Result<(bool, String), String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    Ok((output.status.success(), text))
}

/// Runs the admin tool on this computer and returns its exit code.
pub fn run(
    args: &[String],
    env: Env<'_>,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let mut exec = system_exec;
    run_on(
        args,
        env,
        stdin,
        stdout,
        stderr,
        &mut Host {
            bus: &mut usb::System,
            exec: &mut exec,
        },
    )
}

/// Runs the admin tool and returns its exit code.
pub fn run_on(
    args: &[String],
    env: Env<'_>,
    _stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    host: &mut Host<'_>,
) -> u8 {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            // Help and version are not failures.
            return if error.use_stderr() {
                let _ = write!(stderr, "{error}");
                2
            } else {
                let _ = write!(stdout, "{error}");
                0
            };
        }
    };
    match execute(cli.command, env, stdout, stderr, host) {
        Ok(()) => 0,
        Err(message) => {
            let _ = writeln!(stderr, "m300: {message}");
            1
        }
    }
}

fn profiles_path(env: Env<'_>, given: Option<PathBuf>) -> PathBuf {
    given
        .or_else(|| env("M300_PROFILES").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(PROFILES_PATH))
}

fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn write_file(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, data).map_err(|e| {
        let hint = if e.kind() == std::io::ErrorKind::PermissionDenied {
            " (try again with sudo)"
        } else {
            ""
        };
        format!("cannot write {}: {e}{hint}", path.display())
    })
}

/// Loads the profiles file, or the built-in profiles if there is none.
fn load_profiles(path: &Path) -> Result<ProfileSet, String> {
    if !path.exists() {
        return Ok(ProfileSet::defaults());
    }
    ProfileSet::from_toml(&read_text(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn mode_word(mode: PenMode) -> &'static str {
    mode.as_str()
}

fn show_profile(out: &mut dyn Write, id: &str, profile: &Profile) {
    let _ = writeln!(out, "{id}: {}", profile.name);
    if !profile.note.is_empty() {
        let _ = writeln!(out, "  {}", profile.note);
    }
    let _ = writeln!(
        out,
        "  engraving: {} dpi, {:?} shades",
        profile.dpi, profile.dither
    );
    let _ = writeln!(out, "  pen      mode         power  speed   ppi  passes");
    for (pen, name) in profile.pens.iter().zip(PEN_NAMES) {
        if pen.mode == PenMode::Skip {
            let _ = writeln!(out, "  {name:<8} skip");
        } else {
            let _ = writeln!(
                out,
                "  {name:<8} {:<11} {:>5} % {:>5} % {:>4} {:>6}",
                mode_word(pen.mode),
                pen.power,
                pen.speed,
                pen.ppi,
                pen.passes
            );
        }
    }
}

/// Finds the laser's device address among what `lpinfo -v` lists.
fn find_device(listing: &str) -> Result<String, String> {
    let uris = |scheme: &str| -> Vec<String> {
        listing
            .lines()
            .filter_map(|line| line.strip_prefix("direct "))
            .filter_map(|rest| rest.split_whitespace().next())
            .filter(|uri| uri.starts_with(&format!("{scheme}://")))
            .map(str::to_owned)
            .collect()
    };
    // CUPS's own USB backend is preferred: it needs nothing from us.
    let stock = uris("usb");
    let ours = uris(BACKEND_NAME);
    match (&stock[..], &ours[..]) {
        ([one], _) => Ok(one.clone()),
        ([], [one]) => Ok(one.clone()),
        ([], []) => {
            Err("no USB adapter was found; plug it in, or name the device with --device".to_owned())
        }
        _ => {
            let all: Vec<&str> = stock.iter().chain(&ours).map(String::as_str).collect();
            Err(format!(
                "several devices could be the laser; choose one with --device:\n  {}",
                all.join("\n  ")
            ))
        }
    }
}

fn execute(
    command: Command,
    env: Env<'_>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    host: &mut Host<'_>,
) -> Result<(), String> {
    match command {
        Command::Ppd { profiles, filter } => {
            let set = load_profiles(&profiles_path(env, profiles))?;
            let text = ppd::generate(&set, filter.as_deref().unwrap_or(FILTER_PATH));
            stdout
                .write_all(&ppd::to_bytes(&text))
                .map_err(|e| e.to_string())
        }

        Command::Setup {
            queue,
            device,
            profiles,
            filter,
            dry_run,
        } => {
            let path = profiles_path(env, profiles);
            let set = load_profiles(&path)?;
            let text = ppd::generate(&set, filter.as_deref().unwrap_or(FILTER_PATH));
            let device = match device {
                Some(device) => device,
                None => {
                    let (ok, listing) = (host.exec)("lpinfo", &["-v".to_owned()])?;
                    if !ok {
                        return Err(format!("lpinfo failed: {}", listing.trim()));
                    }
                    find_device(&listing)?
                }
            };
            // A name of its own for every run, also within one process.
            static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let ppd_file =
                std::env::temp_dir().join(format!("m300-{}-{run}.ppd", std::process::id()));
            let arguments: Vec<String> = [
                "-p",
                &queue,
                "-E",
                "-v",
                &device,
                "-P",
                &ppd_file.to_string_lossy(),
                "-D",
                "Universal Laser Systems M-300",
                "-o",
                "printer-is-shared=false",
                // A job that failed must never start again by itself.
                "-o",
                "printer-error-policy=abort-job",
            ]
            .map(str::to_owned)
            .to_vec();
            let source = if path.exists() {
                path.display().to_string()
            } else {
                "the built-in profiles".to_owned()
            };
            if dry_run {
                let _ = writeln!(stdout, "would create queue {queue} for {device}");
                let _ = writeln!(stdout, "with {} profiles from {source}", set.profiles.len());
                let _ = writeln!(stdout, "by running: lpadmin {}", arguments.join(" "));
                return Ok(());
            }
            write_file(&ppd_file, &ppd::to_bytes(&text))?;
            let result = (host.exec)("lpadmin", &arguments);
            let _ = std::fs::remove_file(&ppd_file);
            let (ok, output) = result?;
            if !ok {
                return Err(format!(
                    "lpadmin failed: {} (setting up a queue needs administrator rights)",
                    output.trim()
                ));
            }
            let _ = writeln!(
                stdout,
                "queue {queue} is ready: {device}, {} profiles from {source}",
                set.profiles.len()
            );
            Ok(())
        }

        Command::Profiles { action } => match action {
            ProfileAction::Path => {
                let _ = writeln!(stdout, "{}", profiles_path(env, None).display());
                Ok(())
            }
            ProfileAction::List { profiles } => {
                let set = load_profiles(&profiles_path(env, profiles))?;
                for (id, profile) in &set.profiles {
                    let mark = if *id == set.default { " (default)" } else { "" };
                    let _ = writeln!(stdout, "{id:<24} {}{mark}", profile.name);
                }
                Ok(())
            }
            ProfileAction::Show { id, profiles } => {
                let set = load_profiles(&profiles_path(env, profiles))?;
                let profile = set.profiles.get(&id).ok_or_else(|| {
                    format!("there is no profile {id:?}; see `m300 profiles list`")
                })?;
                show_profile(stdout, &id, profile);
                Ok(())
            }
            ProfileAction::Check { file } => {
                let path = profiles_path(env, file);
                let set = ProfileSet::from_toml(&read_text(&path)?)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let _ = writeln!(
                    stdout,
                    "{}: {} profiles, no mistakes",
                    path.display(),
                    set.profiles.len()
                );
                Ok(())
            }
            ProfileAction::Init { force, profiles } => {
                let path = profiles_path(env, profiles);
                if path.exists() && !force {
                    return Err(format!(
                        "{} exists; use --force to replace it",
                        path.display()
                    ));
                }
                write_file(&path, m300_profile::DEFAULT_PROFILES.as_bytes())?;
                let _ = writeln!(
                    stdout,
                    "wrote {}; edit it, then run `m300 setup`",
                    path.display()
                );
                Ok(())
            }
            ProfileAction::ImportLas {
                file,
                id,
                name,
                profiles,
            } => {
                let path = profiles_path(env, profiles);
                let mut set = load_profiles(&path)?;
                if set.profiles.contains_key(&id) {
                    return Err(format!("there already is a profile {id:?}"));
                }
                let imported = las::import(&read_text(&file)?, name.as_deref().unwrap_or(&id))
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                set.profiles.insert(id.clone(), imported.profile);
                // Reading the result back catches a bad identifier or name before anything is written.
                let text = set.to_toml();
                ProfileSet::from_toml(&text).map_err(|e| e.to_string())?;
                write_file(&path, text.as_bytes())?;
                let _ = writeln!(
                    stdout,
                    "added profile {id} to {}; run `m300 setup` to use it",
                    path.display()
                );
                for note in imported.notes {
                    let _ = writeln!(stderr, "note: {note}");
                }
                Ok(())
            }
        },

        Command::Devices => {
            let adapters = host.bus.adapters()?;
            if adapters.is_empty() {
                let _ = writeln!(stdout, "no USB printer adapter found");
            }
            for adapter in adapters {
                let _ = writeln!(stdout, "{}  {}", adapter.uri(), adapter.name);
            }
            Ok(())
        }

        Command::Render {
            input,
            profile,
            option,
            profiles,
            ppd: ppd_file,
            job,
            preview,
            preview_ppi,
        } => {
            let queue = match ppd_file {
                Some(path) => {
                    let bytes = std::fs::read(&path)
                        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                    ppd::read(&ppd::from_bytes(&bytes))
                        .map_err(|e| format!("{}: {e}", path.display()))?
                }
                None => QueueSettings {
                    profiles: load_profiles(&profiles_path(env, profiles))?,
                    defaults: Default::default(),
                },
            };
            let mut job_options: Vec<(String, String)> = Vec::new();
            if let Some(id) = profile {
                job_options.push(("Profile".to_owned(), id));
            }
            for text in &option {
                let parsed = options::parse(text);
                if parsed.is_empty() || !text.contains('=') {
                    return Err(format!("option {text:?}: write it as NAME=VALUE"));
                }
                job_options.extend(parsed);
            }
            let (id, settings) = queue.resolve(&job_options).map_err(|e| e.to_string())?;
            let mut unknown = Vec::new();
            for (name, value) in &job_options {
                let mut scratch = settings.clone();
                let known = name.eq_ignore_ascii_case("Profile")
                    || options::apply(&mut scratch, name, value).map_err(|e| e.to_string())?;
                if !known {
                    unknown.push(name.as_str());
                }
            }
            if !unknown.is_empty() {
                return Err(format!("unknown option(s): {}", unknown.join(", ")));
            }

            let pdf = std::fs::read(&input)
                .map_err(|e| format!("cannot read {}: {e}", input.display()))?;
            let title = input
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let prepared =
                prepare(pdf, &settings, &title).map_err(|e| format!("{}: {e}", input.display()))?;

            let _ = writeln!(stdout, "profile: {} ({id})", settings.name);
            let _ = writeln!(stdout, "{}", prepared.summary);
            for warning in &prepared.warnings {
                let _ = writeln!(stderr, "warning: {warning}");
            }
            if let Some(path) = job {
                write_file(&path, &prepared.job)?;
                let _ = writeln!(
                    stdout,
                    "job: {} ({} bytes)",
                    path.display(),
                    prepared.job.len()
                );
            }
            if let Some(path) = preview {
                let simulation = simulate(&prepared.job).map_err(|e| e.to_string())?;
                let image = render(&simulation, preview_ppi.clamp(10, 500));
                let mut data = Vec::new();
                {
                    let mut encoder =
                        png::Encoder::new(&mut data, image.width as u32, image.height as u32);
                    encoder.set_color(png::ColorType::Rgb);
                    encoder.set_depth(png::BitDepth::Eight);
                    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
                    writer
                        .write_image_data(&image.rgb)
                        .map_err(|e| e.to_string())?;
                }
                write_file(&path, &data)?;
                let _ = writeln!(stdout, "preview: {}", path.display());
            }
            Ok(())
        }

        Command::Decode { job } => {
            let data =
                std::fs::read(&job).map_err(|e| format!("cannot read {}: {e}", job.display()))?;
            let commands =
                parse(&data).map_err(|e| format!("{} is not an M-300 job: {e}", job.display()))?;
            for command in commands {
                let _ = writeln!(stdout, "{command}");
            }
            Ok(())
        }

        Command::Send { job, device } => {
            let data =
                std::fs::read(&job).map_err(|e| format!("cannot read {}: {e}", job.display()))?;
            parse(&data).map_err(|e| format!("{} is not an M-300 job: {e}", job.display()))?;
            if device.starts_with('/') {
                // A device file, such as /dev/usb/lp0 on Linux.
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .open(&device)
                    .map_err(|e| format!("cannot open {device}: {e}"))?;
                file.write_all(&data)
                    .map_err(|e| format!("cannot write to {device}: {e}"))?;
            } else {
                let selector = Selector::parse(&device)?;
                let adapters = host.bus.adapters()?;
                let adapter = selector.pick(&adapters)?;
                let mut port = host.bus.open(adapter)?;
                usb::send(port.as_mut(), &data, &mut |progress| {
                    if let Progress::Waiting(time) = progress {
                        let _ =
                            writeln!(stderr, "the laser is busy, waiting ({} s)", time.as_secs());
                    }
                })
                .map_err(|e| e.to_string())?;
            }
            let _ = writeln!(
                stdout,
                "sent {} bytes; check the panel, then press Start on the laser",
                data.len()
            );
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::WriteError;
    use crate::usb::testing::{FakeBus, prolific};

    /// The result of running the tool against a simulated computer.
    struct Run {
        code: u8,
        stdout: String,
        stderr: String,
        /// The programs that were started, with their arguments.
        commands: Vec<String>,
        /// The PPD given to lpadmin, read while it still existed.
        ppd: Option<String>,
    }

    /// Runs the tool. `lpinfo` prints `listing`; `lpadmin` succeeds unless
    /// `lpadmin_error` is set.
    fn run_with(
        args: &[&str],
        bus: &mut FakeBus,
        listing: Option<&str>,
        lpadmin_error: Option<&str>,
    ) -> Run {
        let mut argv = vec!["m300".to_owned()];
        argv.extend(args.iter().map(|s| (*s).to_owned()));
        let mut commands = Vec::new();
        let mut ppd = None;
        let mut exec = |program: &str, arguments: &[String]| {
            commands.push(format!("{program} {}", arguments.join(" ")));
            match program {
                "lpinfo" => match listing {
                    Some(text) => Ok((true, text.to_owned())),
                    None => Ok((false, "lpinfo: scheduler not running".to_owned())),
                },
                "lpadmin" => {
                    let file = &arguments[arguments.iter().position(|a| a == "-P").unwrap() + 1];
                    ppd = std::fs::read_to_string(file).ok();
                    match lpadmin_error {
                        Some(text) => Ok((false, text.to_owned())),
                        None => Ok((true, String::new())),
                    }
                }
                other => Err(format!("cannot run {other}")),
            }
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let env =
            |name: &str| (name == "M300_PROFILES").then(|| "/nonexistent/profiles.toml".to_owned());
        let code = run_on(
            &argv,
            &env,
            &mut &b""[..],
            &mut stdout,
            &mut stderr,
            &mut Host {
                bus,
                exec: &mut exec,
            },
        );
        Run {
            code,
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
            commands,
            ppd,
        }
    }

    const STOCK: &str =
        "network socket\nnetwork ipp\ndirect usb://Prolific/IEEE-1284%20Controller?location=1\n";
    const OURS: &str = "network lpd\ndirect m300usb://067b/2305 \"Universal Laser Systems M-300\" \"M-300 via x\" \"\" \"\"\n";

    #[test]
    fn setup_creates_the_queue_on_the_systems_usb_backend_when_it_sees_the_adapter() {
        let both = format!("{STOCK}{OURS}");
        let run = run_with(&["setup"], &mut FakeBus::default(), Some(&both), None);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(run.commands.len(), 2);
        assert_eq!(run.commands[0], "lpinfo -v");
        let lpadmin = &run.commands[1];
        assert!(
            lpadmin.starts_with(
                "lpadmin -p M300 -E -v usb://Prolific/IEEE-1284%20Controller?location=1 -P "
            ),
            "{lpadmin}"
        );
        assert!(
            lpadmin.contains("-o printer-error-policy=abort-job"),
            "failed jobs must not restart: {lpadmin}"
        );
        assert!(lpadmin.contains("-o printer-is-shared=false"), "{lpadmin}");
        assert!(
            run.stdout.contains("queue M300 is ready")
                && run
                    .stdout
                    .contains("18 profiles from the built-in profiles"),
            "{}",
            run.stdout
        );
        let ppd = run.ppd.expect("lpadmin was given a PPD file");
        assert!(
            ppd.contains("*DefaultProfile: wood") && ppd.contains(FILTER_PATH),
            "{ppd}"
        );
    }

    #[test]
    fn setup_falls_back_to_our_backend() {
        let run = run_with(
            &["setup", "--queue", "Laser"],
            &mut FakeBus::default(),
            Some(OURS),
            None,
        );
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(
            run.commands[1].starts_with("lpadmin -p Laser -E -v m300usb://067b/2305 -P "),
            "{}",
            run.commands[1]
        );
    }

    #[test]
    fn setup_with_a_given_device_does_not_search() {
        let run = run_with(
            &["setup", "--device", "socket://10.0.0.5:9100"],
            &mut FakeBus::default(),
            None,
            None,
        );
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(run.commands.len(), 1);
        assert!(run.commands[0].contains("-v socket://10.0.0.5:9100"));
    }

    #[test]
    fn setup_asks_when_the_device_is_not_obvious() {
        let two = format!("{STOCK}direct usb://Brother/HL-2030\n{OURS}");
        let run = run_with(&["setup"], &mut FakeBus::default(), Some(&two), None);
        assert_eq!(run.code, 1);
        assert!(
            run.stderr
                .contains("several devices could be the laser; choose one with --device"),
            "{}",
            run.stderr
        );
        assert!(
            run.stderr.contains("usb://Brother/HL-2030")
                && run.stderr.contains("m300usb://067b/2305"),
            "{}",
            run.stderr
        );
        assert_eq!(run.commands, vec!["lpinfo -v"], "nothing was changed");

        let none = run_with(
            &["setup"],
            &mut FakeBus::default(),
            Some("network socket\n"),
            None,
        );
        assert_eq!(none.code, 1);
        assert!(
            none.stderr
                .contains("no USB adapter was found; plug it in, or name the device with --device")
        );

        // The backend's placeholder line without an address is not a device.
        let placeholder =
            "direct m300usb \"Unknown\" \"Universal Laser Systems M-300 (USB adapter)\"\n";
        let run = run_with(&["setup"], &mut FakeBus::default(), Some(placeholder), None);
        assert!(
            run.stderr.contains("no USB adapter was found"),
            "{}",
            run.stderr
        );
    }

    #[test]
    fn setup_reports_failures_of_the_printing_system() {
        let run = run_with(&["setup"], &mut FakeBus::default(), None, None);
        assert_eq!(run.code, 1);
        assert!(
            run.stderr
                .contains("lpinfo failed: lpinfo: scheduler not running"),
            "{}",
            run.stderr
        );

        let run = run_with(
            &["setup", "--device", "usb://x"],
            &mut FakeBus::default(),
            None,
            Some("lpadmin: Forbidden"),
        );
        assert_eq!(run.code, 1);
        assert!(
            run.stderr.contains("lpadmin failed: lpadmin: Forbidden"),
            "{}",
            run.stderr
        );
        assert!(
            run.stderr.contains("administrator rights"),
            "{}",
            run.stderr
        );
    }

    #[test]
    fn devices_lists_adapters_with_their_addresses() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        let run = run_with(&["devices"], &mut bus, None, None);
        assert_eq!(run.code, 0);
        assert_eq!(
            run.stdout,
            "m300usb://067b/2305  Prolific Technology Inc. IEEE-1284 Controller\n"
        );
        let run = run_with(&["devices"], &mut FakeBus::default(), None, None);
        assert_eq!(run.stdout, "no USB printer adapter found\n");
    }

    fn job_file() -> String {
        format!(
            "{}/../../tests/fixtures/golden/job-square.bin",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    #[test]
    fn send_writes_a_job_to_the_adapter() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        let run = run_with(&["send", &job_file()], &mut bus, None, None);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(
            run.stdout
                .contains("sent 1456 bytes; check the panel, then press Start"),
            "{}",
            run.stdout
        );
        assert_eq!(
            bus.log.borrow().received,
            std::fs::read(job_file()).unwrap()
        );
    }

    #[test]
    fn send_reports_what_went_wrong() {
        let run = run_with(&["send", &job_file()], &mut FakeBus::default(), None, None);
        assert_eq!(run.code, 1);
        assert!(
            run.stderr.contains("the USB adapter was not found"),
            "{}",
            run.stderr
        );

        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        bus.script.push_back(Ok(1000));
        bus.script.push_back(Err(WriteError::Failed {
            written: 0,
            reason: "device disconnected".into(),
        }));
        let run = run_with(&["send", &job_file()], &mut bus, None, None);
        assert_eq!(run.code, 1);
        assert!(
            run.stderr
                .contains("stopped after 1000 of 1456 bytes: device disconnected"),
            "{}",
            run.stderr
        );
        assert!(
            run.stderr.contains("switch it off and on"),
            "{}",
            run.stderr
        );

        let mut bus = FakeBus {
            adapters: vec![prolific()],
            open_error: Some("access denied".into()),
            ..FakeBus::default()
        };
        let run = run_with(&["send", &job_file()], &mut bus, None, None);
        assert!(run.stderr.contains("access denied"), "{}", run.stderr);
    }

    #[test]
    fn a_busy_laser_is_mentioned_while_sending() {
        let mut bus = FakeBus {
            adapters: vec![prolific()],
            ..FakeBus::default()
        };
        bus.script
            .push_back(Err(WriteError::Timeout { written: 0 }));
        let run = run_with(&["send", &job_file()], &mut bus, None, None);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(
            run.stderr.contains("the laser is busy, waiting (60 s)"),
            "{}",
            run.stderr
        );
    }
}
