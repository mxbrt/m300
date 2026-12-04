//! The filter, run the way CUPS runs it: arguments, the PPD in the
//! environment, the job on standard output, messages on standard error.

mod common;

use std::process::{Command, Stdio};

use common::{Sandbox, fixture, text};
use m300_core::simulate::simulate;

#[test]
fn a_print_job_becomes_a_laser_job() {
    let sandbox = Sandbox::new("filter-job");
    let ppd = sandbox.ppd();
    let output = sandbox.filter(
        &ppd,
        "My part.pdf",
        "",
        &fixture("corpus/windows-test.quartz.pdf"),
    );
    let messages = text(&output.stderr);
    assert!(output.status.success(), "{messages}");

    let sim = simulate(&output.stdout).expect("the output is a valid job");
    assert!(sim.complete);
    assert_eq!(sim.name.as_deref(), Some("My part-01"));
    assert_eq!(sim.step, 2, "500 dpi");
    assert_eq!(sim.engraved.len(), 1);
    assert_eq!(
        sim.engraved[0].pen.power_percent(),
        100.0,
        "wood: black engraves at full power"
    );
    let pens: Vec<_> = sim.cuts.iter().map(|c| c.pen.number.unwrap()).collect();
    assert_eq!(pens, vec![2, 5], "red, then blue");
    assert_eq!(
        sim.cuts[0].pen.pulses_per_inch(),
        250,
        "wood: red cuts at 250 ppi"
    );

    assert!(
        messages.contains("INFO: preparing the job with profile Wood (wood)"),
        "{messages}"
    );
    assert!(
        messages.contains("INFO: pen 2 (red): cut 1 path(s), 28 mm"),
        "{messages}"
    );
    assert!(messages.contains("INFO: job ready"), "{messages}");
    assert!(!messages.contains("WARNING"), "{messages}");
    assert!(
        messages.lines().all(|l| l.starts_with("INFO: ")),
        "every line has a level: {messages}"
    );
}

#[test]
fn the_document_may_come_from_standard_input() {
    let sandbox = Sandbox::new("filter-stdin");
    let ppd = sandbox.ppd();
    let document = fixture("corpus/windows-test-small.inkscape.pdf");
    let from_file = sandbox.filter(&ppd, "t", "", &document);

    let mut child = Command::new(sandbox.path("pdftom300"))
        .args(["17", "max", "t", "1", ""])
        .env("PPD", &ppd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        child.stdin.as_mut().unwrap(),
        &std::fs::read(&document).unwrap(),
    )
    .unwrap();
    let from_stdin = child.wait_with_output().unwrap();

    assert!(from_stdin.status.success());
    assert!(!from_file.stdout.is_empty());
    assert_eq!(from_stdin.stdout, from_file.stdout);
}

#[test]
fn dialog_options_change_the_job() {
    let sandbox = Sandbox::new("filter-options");
    let ppd = sandbox.ppd();
    let document = fixture("corpus/windows-test-small.quartz.pdf");
    let options = "Profile=leather EngraveDPI=250 RasterDirection=LeftToRight pen-red-power=42 PageSize=A4 copies=1";
    let output = sandbox.filter(&ppd, "t", options, &document);
    assert!(output.status.success(), "{}", text(&output.stderr));

    let sim = simulate(&output.stdout).unwrap();
    assert_eq!(sim.step, 4, "250 dpi");
    assert_eq!(
        sim.engraved[0].pen.power_percent(),
        34.0,
        "leather: black engraves at 34 %"
    );
    assert_eq!(
        sim.cuts[0].pen.power_percent(),
        42.0,
        "the job's own pen setting wins"
    );
    assert!(text(&output.stderr).contains("profile Leather (leather)"));
}

#[test]
fn queue_defaults_from_the_ppd_apply() {
    let sandbox = Sandbox::new("filter-defaults");
    let ppd = sandbox.ppd();
    let changed = text(&std::fs::read(&ppd).unwrap())
        .replace("*DefaultProfile: wood", "*DefaultProfile: cork")
        .replace("*DefaultEngraveDPI: Profile", "*DefaultEngraveDPI: 1000");
    std::fs::write(&ppd, changed).unwrap();
    let output = sandbox.filter(
        &ppd,
        "t",
        "",
        &fixture("corpus/windows-test-small.quartz.pdf"),
    );
    assert!(output.status.success(), "{}", text(&output.stderr));
    let sim = simulate(&output.stdout).unwrap();
    assert_eq!(sim.step, 1, "1000 dpi");
    assert_eq!(
        sim.engraved[0].pen.power_percent(),
        80.0,
        "cork: black engraves at 80 %"
    );
}

#[test]
fn warnings_reach_the_user() {
    let sandbox = Sandbox::new("filter-warnings");
    let ppd = sandbox.ppd();
    // Red is set to engrave only, so the red hairline cannot be cut; and
    // CUPS passes three copies as its fourth argument.
    let output = Command::new(sandbox.path("pdftom300"))
        .args(["17", "max", "t", "3", "pen-red-mode=engrave"])
        .arg(fixture("corpus/windows-test-small.quartz.pdf"))
        .env("PPD", &ppd)
        .output()
        .unwrap();
    let messages = text(&output.stderr);
    assert!(output.status.success(), "{messages}");
    assert!(
        messages.contains("WARNING: 1 thin outline(s) in the colour of pen 2 were left out"),
        "{messages}"
    );
    assert!(
        messages.contains("WARNING: 3 copies were asked for"),
        "{messages}"
    );
}

#[test]
fn failures_are_reported_as_errors_and_produce_no_job() {
    let sandbox = Sandbox::new("filter-errors");
    let ppd = sandbox.ppd();
    let document = fixture("corpus/windows-test-small.quartz.pdf");
    let not_a_pdf = sandbox.path("notes.txt");
    std::fs::write(&not_a_pdf, "hello").unwrap();
    let empty = sandbox.path("empty.pdf");
    std::fs::write(&empty, "").unwrap();
    let no_profiles = sandbox.path("plain.ppd");
    std::fs::write(&no_profiles, "*PPD-Adobe: \"4.3\"\n").unwrap();

    let cases = [
        (
            sandbox.filter(&ppd, "t", "Profile=granite", &document),
            "ERROR: there is no profile \"granite\"",
        ),
        (
            sandbox.filter(&ppd, "t", "EngraveDPI=600", &document),
            "ERROR: dpi is 600",
        ),
        (
            sandbox.filter(&ppd, "t", "pen-red-speed=fast", &document),
            "ERROR: option pen-red-speed=fast",
        ),
        (
            sandbox.filter(&ppd, "t", "", &not_a_pdf),
            "ERROR: cannot read the PDF",
        ),
        (
            sandbox.filter(&ppd, "t", "", &empty),
            "ERROR: the document is empty",
        ),
        (
            sandbox.filter(&ppd, "t", "", &sandbox.path("missing.pdf")),
            "ERROR: cannot read the document",
        ),
        (
            sandbox.filter(&no_profiles, "t", "", &document),
            "ERROR: the PPD contains no profiles",
        ),
        (
            sandbox.filter(&sandbox.path("missing.ppd"), "t", "", &document),
            "ERROR: cannot read the PPD",
        ),
        // Everything on the page is in colours the pens skip or do not cut.
        (
            sandbox.filter(
                &ppd,
                "t",
                "pen-black-mode=skip pen-red-mode=skip pen-blue-mode=skip",
                &document,
            ),
            "ERROR: there is nothing to engrave or cut on the page",
        ),
    ];
    for (output, message) in cases {
        let messages = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{message}: {messages}");
        assert!(
            messages.contains(message),
            "expected {message:?} in {messages:?}"
        );
        assert!(output.stdout.is_empty(), "{message}: no job may be written");
    }

    let without_ppd = Command::new(sandbox.path("pdftom300"))
        .args(["1", "u", "t", "1", ""])
        .env_remove("PPD")
        .output()
        .unwrap();
    assert_eq!(without_ppd.status.code(), Some(1));
    assert!(text(&without_ppd.stderr).contains("ERROR: the PPD environment variable is not set"));

    let wrong_arguments = Command::new(sandbox.path("pdftom300"))
        .arg("1")
        .output()
        .unwrap();
    assert_eq!(wrong_arguments.status.code(), Some(1));
    assert!(text(&wrong_arguments.stderr).contains("ERROR: usage:"));
}
