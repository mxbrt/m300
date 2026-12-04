//! The admin tool, run as a user would.

mod common;

use common::{Sandbox, fixture, text};
use m300_core::simulate::simulate;

fn ok(output: &std::process::Output) -> String {
    assert!(output.status.success(), "{}", text(&output.stderr));
    text(&output.stdout)
}

fn fails(output: &std::process::Output, message: &str) {
    let errors = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains(message),
        "expected {message:?} in {errors:?}"
    );
}

#[test]
fn help_and_version_work() {
    let sandbox = Sandbox::new("cli-help");
    let help = ok(&sandbox.m300(&["--help"]));
    for command in [
        "setup", "ppd", "profiles", "devices", "render", "decode", "send",
    ] {
        assert!(help.contains(command), "{help}");
    }
    assert!(ok(&sandbox.m300(&["--version"])).starts_with("m300 "));
    let unknown = sandbox.m300(&["frobnicate"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(text(&unknown.stderr).contains("unrecognized subcommand"));
}

#[test]
fn profiles_can_be_listed_and_shown() {
    let sandbox = Sandbox::new("cli-profiles");
    let list = ok(&sandbox.m300(&["profiles", "list"]));
    assert!(
        list.contains("wood                     Wood (default)"),
        "{list}"
    );
    assert_eq!(list.lines().count(), 18);

    let wood = ok(&sandbox.m300(&["profiles", "show", "wood"]));
    assert!(
        wood.contains("wood: Wood") && wood.contains("M-300 manual, 25 W"),
        "{wood}"
    );
    assert!(
        wood.contains("red      cut            50 %   1.3 %  250      1"),
        "{wood}"
    );
    assert!(wood.contains("green    skip"), "{wood}");

    fails(
        &sandbox.m300(&["profiles", "show", "granite"]),
        "there is no profile \"granite\"",
    );
    assert!(ok(&sandbox.m300(&["profiles", "path"])).contains("no-such-profiles.toml"));
}

#[test]
fn profiles_can_be_written_edited_checked_and_imported() {
    let sandbox = Sandbox::new("cli-edit");
    let file = sandbox.path("profiles.toml");
    let file_arg = file.to_string_lossy().into_owned();

    let init = ok(&sandbox.m300(&["profiles", "init", "--profiles", &file_arg]));
    assert!(init.contains("edit it, then run `m300 setup`"));
    fails(
        &sandbox.m300(&["profiles", "init", "--profiles", &file_arg]),
        "use --force to replace it",
    );
    ok(&sandbox.m300(&["profiles", "init", "--force", "--profiles", &file_arg]));
    assert!(
        ok(&sandbox.m300(&["profiles", "check", &file_arg])).contains("18 profiles, no mistakes")
    );

    let las = fixture("windows-capture.las");
    let import = sandbox.m300(&[
        "profiles",
        "import-las",
        &las.to_string_lossy(),
        "--id",
        "windows",
        "--name",
        "From Windows",
        "--profiles",
        &file_arg,
    ]);
    assert!(ok(&import).contains("added profile windows"));
    assert!(text(&import.stderr).contains("note: DitherType=1 was not imported"));
    let shown = ok(&sandbox.m300(&["profiles", "show", "windows", "--profiles", &file_arg]));
    assert!(shown.contains("windows: From Windows"), "{shown}");
    assert!(
        shown.contains("red      cut            80 %  8.31 %  500      1"),
        "{shown}"
    );
    assert_eq!(
        ok(&sandbox.m300(&["profiles", "list", "--profiles", &file_arg]))
            .lines()
            .count(),
        19
    );

    fails(
        &sandbox.m300(&[
            "profiles",
            "import-las",
            &las.to_string_lossy(),
            "--id",
            "windows",
            "--profiles",
            &file_arg,
        ]),
        "there already is a profile \"windows\"",
    );
    fails(
        &sandbox.m300(&[
            "profiles",
            "import-las",
            &las.to_string_lossy(),
            "--id",
            "Bad Id",
            "--profiles",
            &file_arg,
        ]),
        "lower-case letters",
    );
    fails(
        &sandbox.m300(&[
            "profiles",
            "import-las",
            &file_arg,
            "--id",
            "x",
            "--profiles",
            &file_arg,
        ]),
        "not a ULS settings file",
    );

    std::fs::write(
        &file,
        "[profiles.a.pens]\nred = { mode = \"cut\", power = 500, speed = 1, ppi = 100 }\n",
    )
    .unwrap();
    fails(
        &sandbox.m300(&["profiles", "check", &file_arg]),
        "profile a: pen red: power is 500",
    );
    fails(
        &sandbox.m300(&["profiles", "list", "--profiles", &file_arg]),
        "power is 500",
    );
    fails(
        &sandbox.m300(&[
            "profiles",
            "check",
            &sandbox.path("nope.toml").to_string_lossy(),
        ]),
        "cannot read",
    );
}

#[test]
fn the_ppd_command_writes_a_ppd_for_the_profiles() {
    let sandbox = Sandbox::new("cli-ppd");
    let ppd = ok(&sandbox.m300(&["ppd", "--filter", "/opt/x/pdftom300"]));
    assert!(ppd.starts_with("*PPD-Adobe: \"4.3\""));
    assert!(ppd.contains("0 /opt/x/pdftom300\""));
    assert!(ppd.contains("*DefaultProfile: wood"));

    let file = sandbox.path("one.toml");
    std::fs::write(&file, "[profiles.card]\nname = \"Card\"\n[profiles.card.pens]\nred = { mode = \"cut\", power = 20, speed = 5, ppi = 300 }\n").unwrap();
    let ppd = ok(&sandbox.m300(&["ppd", "--profiles", &file.to_string_lossy()]));
    assert!(ppd.contains("*DefaultProfile: card") && ppd.contains("*Profile card/Card: \"\""));
    assert!(!ppd.contains("wood"));
}

#[test]
fn render_shows_what_a_job_will_do_and_writes_job_and_preview() {
    let sandbox = Sandbox::new("cli-render");
    let pdf = fixture("corpus/windows-test.quartz.pdf");
    let (job, preview) = (sandbox.path("out/part.m300"), sandbox.path("out/part.png"));
    let output = sandbox.m300(&[
        "render",
        &pdf.to_string_lossy(),
        "--profile",
        "acrylic",
        "-o",
        "EngraveDPI=250",
        "-o",
        "pen-blue-passes=2",
        "--job",
        &job.to_string_lossy(),
        "--preview",
        &preview.to_string_lossy(),
        "--preview-ppi",
        "50",
    ]);
    let report = ok(&output);
    assert!(
        report.contains("profile: Acrylic, cast and extruded (acrylic)"),
        "{report}"
    );
    assert!(
        report.contains("at 250 dpi, power 40 %, speed 80 %, 500 ppi"),
        "{report}"
    );
    assert!(
        report.contains("pen 5 (blue): cut 2 path(s), 260 mm"),
        "{report}"
    );
    assert!(
        report.contains("area: 36.0 x 29.0 mm, 71.0 mm from the left and 11.0 mm from the top"),
        "{report}"
    );
    assert!(report.contains("time: more than"), "{report}");

    let sim = simulate(&std::fs::read(&job).unwrap()).unwrap();
    assert_eq!((sim.step, sim.cuts.len()), (4, 3));
    assert_eq!(
        sim.name.as_deref(),
        Some("windows-test-01"),
        "the panel shows 12 characters"
    );

    let png = std::fs::read(&preview).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let (width, height) = (
        u32::from_be_bytes(png[16..20].try_into().unwrap()),
        u32::from_be_bytes(png[20..24].try_into().unwrap()),
    );
    assert_eq!(
        (width, height),
        (1200, 600),
        "24 x 12 in at 50 pixels per inch"
    );

    // The filter and `render --ppd` give the same job.
    let ppd = sandbox.ppd();
    let from_filter = sandbox.filter(&ppd, "windows-test.quartz.pdf", "Profile=cork", &pdf);
    let job2 = sandbox.path("cork.m300");
    ok(&sandbox.m300(&[
        "render",
        &pdf.to_string_lossy(),
        "--ppd",
        &ppd.to_string_lossy(),
        "--profile",
        "cork",
        "--job",
        &job2.to_string_lossy(),
    ]));
    assert_eq!(std::fs::read(&job2).unwrap(), from_filter.stdout);
}

#[test]
fn render_explains_what_is_wrong() {
    let sandbox = Sandbox::new("cli-render-errors");
    let pdf = fixture("corpus/windows-test-small.quartz.pdf");
    let pdf = pdf.to_string_lossy();
    fails(
        &sandbox.m300(&["render", "missing.pdf"]),
        "cannot read missing.pdf",
    );
    fails(
        &sandbox.m300(&["render", &pdf, "--profile", "granite"]),
        "there is no profile \"granite\"",
    );
    fails(
        &sandbox.m300(&["render", &pdf, "-o", "EngraveDPI=600"]),
        "dpi is 600",
    );
    fails(
        &sandbox.m300(&["render", &pdf, "-o", "Colour=red"]),
        "unknown option(s): Colour",
    );
    fails(
        &sandbox.m300(&["render", &pdf, "-o", "Mirror"]),
        "write it as NAME=VALUE",
    );
    fails(
        &sandbox.m300(&["render", &pdf, "--ppd", "missing.ppd"]),
        "cannot read missing.ppd",
    );
    let warned = sandbox.m300(&["render", &pdf, "-o", "pen-red-mode=engrave"]);
    assert!(warned.status.success());
    assert!(text(&warned.stderr).contains("warning: 1 thin outline(s)"));
}

#[test]
fn decode_lists_a_job() {
    let sandbox = Sandbox::new("cli-decode");
    let listing = ok(&sandbox.m300(&[
        "decode",
        &fixture("golden/job-square.bin").to_string_lossy(),
    ]));
    assert!(listing.contains("ESC t    job_name=square-01"), "{listing}");
    assert!(listing.contains("PA       1000,11000"), "{listing}");
    assert!(
        listing.trim_end().ends_with("ESC e    end_job"),
        "{listing}"
    );
    fails(
        &sandbox.m300(&["decode", &fixture("windows-capture.las").to_string_lossy()]),
        "is not an M-300 job",
    );
    fails(
        &sandbox.m300(&["decode", "missing.m300"]),
        "cannot read missing.m300",
    );
}

#[test]
fn send_writes_a_job_to_a_device_file_and_refuses_other_files() {
    let sandbox = Sandbox::new("cli-send");
    let job = fixture("golden/job-square.bin");
    let device = sandbox.path("lp0");
    std::fs::write(&device, "").unwrap();
    let sent = ok(&sandbox.m300(&[
        "send",
        &job.to_string_lossy(),
        "--device",
        &device.to_string_lossy(),
    ]));
    assert!(sent.contains("sent 1456 bytes"), "{sent}");
    assert_eq!(
        std::fs::read(&device).unwrap(),
        std::fs::read(&job).unwrap()
    );

    fails(
        &sandbox.m300(&[
            "send",
            &fixture("windows-capture.las").to_string_lossy(),
            "--device",
            &device.to_string_lossy(),
        ]),
        "is not an M-300 job",
    );
    fails(
        &sandbox.m300(&[
            "send",
            &job.to_string_lossy(),
            "--device",
            "/nonexistent/lp0",
        ]),
        "cannot open /nonexistent/lp0",
    );
    fails(
        &sandbox.m300(&["send", &job.to_string_lossy(), "--device", "usb://x"]),
        "is not a device address",
    );
}

#[test]
fn setup_shows_its_plan_in_a_dry_run() {
    let sandbox = Sandbox::new("cli-setup");
    let plan = ok(&sandbox.m300(&[
        "setup",
        "--dry-run",
        "--device",
        "m300usb://067b/2305",
        "--queue",
        "Laser",
    ]));
    assert!(
        plan.contains("would create queue Laser for m300usb://067b/2305"),
        "{plan}"
    );
    assert!(
        plan.contains("with 18 profiles from the built-in profiles"),
        "{plan}"
    );
    assert!(
        plan.contains("lpadmin -p Laser -E -v m300usb://067b/2305 -P "),
        "{plan}"
    );
}

#[test]
fn the_backend_role_lists_devices_for_cups() {
    let sandbox = Sandbox::new("cli-backend");
    let output = std::process::Command::new(sandbox.path("m300usb"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let listing = text(&output.stdout);
    assert!(listing.lines().count() >= 1);
    assert!(
        listing.lines().all(|l| l.starts_with("direct m300usb")),
        "{listing}"
    );
}
