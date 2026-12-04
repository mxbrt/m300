//! Helpers for running the built program in its three roles.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A scratch directory holding the program under its three names.
pub struct Sandbox {
    pub dir: PathBuf,
}

impl Sandbox {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("m300-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for role in ["m300", "pdftom300", "m300usb"] {
            std::fs::copy(env!("CARGO_BIN_EXE_m300"), dir.join(role)).unwrap();
        }
        Sandbox { dir }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Runs the admin tool with no profiles file installed.
    pub fn m300(&self, args: &[&str]) -> Output {
        Command::new(self.path("m300"))
            .args(args)
            .env("M300_PROFILES", self.path("no-such-profiles.toml"))
            .output()
            .unwrap()
    }

    /// Writes the PPD for the built-in profiles and returns its path.
    pub fn ppd(&self) -> PathBuf {
        let output = self.m300(&["ppd", "--filter", &self.path("pdftom300").to_string_lossy()]);
        assert!(output.status.success(), "{}", text(&output.stderr));
        let path = self.path("m300.ppd");
        std::fs::write(&path, &output.stdout).unwrap();
        path
    }

    /// Runs the filter the way CUPS does.
    pub fn filter(&self, ppd: &Path, title: &str, options: &str, document: &Path) -> Output {
        Command::new(self.path("pdftom300"))
            .args(["17", "max", title, "1", options])
            .arg(document)
            .env("PPD", ppd)
            .output()
            .unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!(
        "{}/../../tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
}
