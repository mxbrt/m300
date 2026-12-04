//! Validates the generated PPD with CUPS's own checker.
//!
//! Needs `cupstestppd` (part of CUPS). Where it is missing the test is
//! skipped with a note, unless `M300_REQUIRE_CUPS` is set, as it is in CI
//! and in the Nix checks.

use std::path::PathBuf;
use std::process::Command;

fn cupstestppd() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    candidates.extend(["/usr/sbin", "/usr/bin"].map(PathBuf::from));
    candidates
        .into_iter()
        .map(|dir| dir.join("cupstestppd"))
        .find(|path| path.is_file())
}

#[test]
fn the_generated_ppd_passes_cupstestppd() {
    let Some(tool) = cupstestppd() else {
        assert!(
            std::env::var_os("M300_REQUIRE_CUPS").is_none_or(|v| v.is_empty()),
            "cupstestppd was not found"
        );
        eprintln!("skipped: cupstestppd is not installed");
        return;
    };

    let mut set = m300_profile::ProfileSet::defaults();
    set.profiles.get_mut("wood").unwrap().name = "Holz d\u{fc}nn".into();
    let ppd = m300_profile::ppd::generate(&set, "pdftom300");
    let path = std::env::temp_dir().join(format!("m300-test-{}.ppd", std::process::id()));
    std::fs::write(&path, m300_profile::ppd::to_bytes(&ppd)).unwrap();

    // The filter is not installed here, so its absence is not checked.
    let output = Command::new(tool)
        .args(["-I", "filters"])
        .arg(&path)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "cupstestppd failed:\n{report}");
    let warnings: Vec<&str> = report.lines().filter(|l| l.contains("WARN")).collect();
    assert!(
        warnings.is_empty(),
        "cupstestppd warns:\n{}",
        warnings.join("\n")
    );
}
