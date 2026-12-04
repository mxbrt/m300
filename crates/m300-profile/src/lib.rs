//! Settings profiles for the M-300 driver.
//!
//! A profile holds everything the vendor's Windows driver lets you set: for
//! each of the eight pens its mode, power, speed and pulse rate, plus the
//! job-wide options. Profiles live in a TOML file that the administrator
//! edits; the driver's PPD file carries a copy, because a CUPS filter may
//! read nothing else.

mod file;
mod model;

pub mod las;
pub mod options;
pub mod ppd;

pub use file::{DEFAULT_PROFILES, ProfileSet};
pub use model::{CutOrder, PEN_NAMES, PenMode, PenSettings, Profile, ProfileError};
