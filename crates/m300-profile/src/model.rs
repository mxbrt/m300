//! The profile itself and what it means for a job.

use std::collections::BTreeMap;
use std::fmt;

use m300_core::job::JobOptions;
use m300_core::protocol::{Direction, M300, Pen, RasterDirection};
use m300_pdf::{Dither, PEN_COLOURS, PenRule, Rgb, Settings};

/// Names of pens 1 to 8, after their colours in the vendor driver.
pub const PEN_NAMES: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "orange",
];

/// Engraving resolutions the machine supports, in dots per inch.
pub const RESOLUTIONS: [u32; 5] = [1000, 500, 333, 250, 200];

/// What a pen does with artwork in its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PenMode {
    /// Engrave fills and cut thin outlines (the vendor driver's RAST/VECT).
    EngraveAndCut,
    /// Engrave only (RAST).
    Engrave,
    /// Cut thin outlines only (VECT).
    Cut,
    /// Ignore this colour (SKIP).
    #[default]
    Skip,
}

impl PenMode {
    /// The word used in profile files and options.
    pub fn as_str(self) -> &'static str {
        match self {
            PenMode::EngraveAndCut => "engrave+cut",
            PenMode::Engrave => "engrave",
            PenMode::Cut => "cut",
            PenMode::Skip => "skip",
        }
    }

    /// Reads the word used in profile files and options.
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "engrave+cut" => PenMode::EngraveAndCut,
            "engrave" => PenMode::Engrave,
            "cut" => PenMode::Cut,
            "skip" => PenMode::Skip,
            _ => return None,
        })
    }

    /// Whether the pen engraves.
    pub fn engraves(self) -> bool {
        matches!(self, PenMode::EngraveAndCut | PenMode::Engrave)
    }

    /// Whether the pen cuts.
    pub fn cuts(self) -> bool {
        matches!(self, PenMode::EngraveAndCut | PenMode::Cut)
    }
}

/// Settings of one pen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenSettings {
    /// What the pen does.
    pub mode: PenMode,
    /// Laser power in percent, 0 to 100.
    pub power: f64,
    /// Speed in percent of the machine's maximum, above 0 up to 100.
    pub speed: f64,
    /// Laser pulses per inch, 10 to 1000.
    pub ppi: u16,
    /// How many times each outline is cut.
    pub passes: u8,
    /// The colour that selects this pen.
    pub colour: Rgb,
}

impl PenSettings {
    /// A skipped pen with the vendor driver's default values.
    pub fn skipped(colour: Rgb) -> Self {
        PenSettings {
            mode: PenMode::Skip,
            power: 50.0,
            speed: 100.0,
            ppi: 500,
            passes: 1,
            colour,
        }
    }
}

/// The order in which outlines are cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CutOrder {
    /// Inner shapes first, then by shortest travel.
    #[default]
    Optimized,
    /// The order in which they were drawn.
    AsDrawn,
}

/// A complete set of driver settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// Name shown in the print dialog.
    pub name: String,
    /// Where the values come from, or what the profile is for.
    pub note: String,
    /// Pens 1 to 8.
    pub pens: [PenSettings; 8],
    /// Engraving resolution in dots per inch.
    pub dpi: u32,
    /// How shades become dots.
    pub dither: Dither,
    /// Engraving direction.
    pub raster_direction: RasterDirection,
    /// Engrave from the bottom of the page upwards.
    pub from_bottom: bool,
    /// The order in which outlines are cut.
    pub cut_order: CutOrder,
    /// Engrave everything with the black pen and cut nothing.
    pub clipart: bool,
    /// Flip the page left to right.
    pub mirror: bool,
    /// Engrave the negative.
    pub invert: bool,
    /// Outlines up to this width, in mils, are cut.
    pub hairline_mils: f64,
    /// Scale factors for cut paths, to correct the machine's calibration.
    pub vector_scale: (f64, f64),
    /// Shift between left-to-right and right-to-left engraving lines, in mils.
    pub bidirectional_offset_mils: i32,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: String::new(),
            note: String::new(),
            pens: PEN_COLOURS.map(PenSettings::skipped),
            dpi: 500,
            dither: Dither::Halftone,
            raster_direction: RasterDirection::Both,
            from_bottom: false,
            cut_order: CutOrder::Optimized,
            clipart: false,
            mirror: false,
            invert: false,
            hairline_mils: 5.0,
            vector_scale: (1.0, 1.0),
            bidirectional_offset_mils: 0,
        }
    }
}

/// A value in a profile that the machine cannot use.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileError(pub String);

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProfileError {}

impl Profile {
    /// Checks that every value is one the machine can use.
    pub fn validate(&self) -> Result<(), ProfileError> {
        let fail = |text: String| Err(ProfileError(text));
        if !RESOLUTIONS.contains(&self.dpi) {
            return fail(format!(
                "dpi is {}; the M-300 engraves at 1000, 500, 333, 250 or 200",
                self.dpi
            ));
        }
        if !(0.0..=100.0).contains(&self.hairline_mils) {
            return fail(format!(
                "hairline-mils is {}; use 0 to 100",
                self.hairline_mils
            ));
        }
        for scale in [self.vector_scale.0, self.vector_scale.1] {
            if !(0.9..=1.1).contains(&scale) {
                return fail(format!("vector-scale is {scale}; use 0.9 to 1.1"));
            }
        }
        if !(-50..=50).contains(&self.bidirectional_offset_mils) {
            return fail(format!(
                "bidirectional-offset-mils is {}; use -50 to 50",
                self.bidirectional_offset_mils
            ));
        }
        for (pen, name) in self.pens.iter().zip(PEN_NAMES) {
            if !(0.0..=100.0).contains(&pen.power) {
                return fail(format!("pen {name}: power is {}; use 0 to 100", pen.power));
            }
            if !(pen.speed > 0.0 && pen.speed <= 100.0) {
                return fail(format!(
                    "pen {name}: speed is {}; use more than 0, up to 100",
                    pen.speed
                ));
            }
            if !(10..=1000).contains(&pen.ppi) {
                return fail(format!("pen {name}: ppi is {}; use 10 to 1000", pen.ppi));
            }
            if !(1..=20).contains(&pen.passes) {
                return fail(format!("pen {name}: passes is {}; use 1 to 20", pen.passes));
            }
        }
        let active: Vec<(usize, Rgb)> = self
            .pens
            .iter()
            .enumerate()
            .filter(|(_, p)| p.mode != PenMode::Skip)
            .map(|(i, p)| (i, p.colour))
            .collect();
        for (i, colour) in &active {
            if *colour == [255, 255, 255] {
                return fail(format!(
                    "pen {}: white cannot be a pen colour",
                    PEN_NAMES[*i]
                ));
            }
            if let Some((j, _)) = active.iter().find(|(j, c)| j < i && c == colour) {
                return fail(format!(
                    "pens {} and {} have the same colour",
                    PEN_NAMES[*j], PEN_NAMES[*i]
                ));
            }
        }
        Ok(())
    }

    /// How a page is sorted into pens.
    pub fn artwork_settings(&self) -> Settings {
        Settings {
            pens: self.pens.map(|p| PenRule {
                colour: p.colour,
                raster: p.mode.engraves(),
                vector: p.mode.cuts(),
            }),
            dpi: self.dpi,
            hairline_mils: self.hairline_mils,
            dither: self.dither,
            clipart: self.clipart,
            invert: self.invert,
            mirror: self.mirror,
            vector_scale: self.vector_scale,
            ..Settings::default()
        }
    }

    /// The machine settings of every pen that is not skipped.
    pub fn machine_pens(&self) -> BTreeMap<u8, Pen> {
        self.pens
            .iter()
            .enumerate()
            .filter(|(_, p)| p.mode != PenMode::Skip)
            .map(|(i, p)| {
                (
                    i as u8 + 1,
                    Pen::from_percent(p.power, p.speed, p.ppi, &M300),
                )
            })
            .collect()
    }

    /// Job-wide options for a job with this name.
    pub fn job_options(&self, name: &str) -> JobOptions {
        JobOptions {
            name: name.to_owned(),
            dpi: self.dpi,
            raster_direction: self.raster_direction,
            first_direction: Direction::West,
            bottom_up: self.from_bottom,
            ll_tweak: self.bidirectional_offset_mils,
            ..JobOptions::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn working() -> Profile {
        let mut profile = Profile {
            name: "Test".into(),
            ..Profile::default()
        };
        profile.pens[0] = PenSettings {
            mode: PenMode::Engrave,
            power: 100.0,
            speed: 33.0,
            ..profile.pens[0]
        };
        profile.pens[1] = PenSettings {
            mode: PenMode::Cut,
            power: 50.0,
            speed: 1.3,
            ppi: 250,
            ..profile.pens[1]
        };
        profile
    }

    #[test]
    fn modes_round_trip_through_their_words() {
        for mode in [
            PenMode::EngraveAndCut,
            PenMode::Engrave,
            PenMode::Cut,
            PenMode::Skip,
        ] {
            assert_eq!(PenMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(PenMode::parse("burn"), None);
    }

    #[test]
    fn a_working_profile_is_valid_and_maps_to_machine_units() {
        let profile = working();
        profile.validate().unwrap();
        let pens = profile.machine_pens();
        assert_eq!(pens.keys().copied().collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(
            pens[&1],
            Pen {
                power: 1000,
                speed: 1485,
                ppi: 500
            }
        );
        assert_eq!(
            pens[&2],
            Pen {
                power: 500,
                speed: 59,
                ppi: 250
            }
        );

        let settings = profile.artwork_settings();
        assert!(settings.pens[0].raster && !settings.pens[0].vector);
        assert!(!settings.pens[1].raster && settings.pens[1].vector);
        assert!(!settings.pens[2].raster && !settings.pens[2].vector);

        let options = profile.job_options("part");
        assert_eq!((options.name.as_str(), options.dpi), ("part", 500));
    }

    #[test]
    fn values_the_machine_cannot_use_are_rejected_with_a_reason() {
        type Change = Box<dyn Fn(&mut Profile)>;
        let cases: Vec<(Change, &str)> = vec![
            (Box::new(|p| p.dpi = 600), "dpi is 600"),
            (
                Box::new(|p| p.pens[0].power = 101.0),
                "pen black: power is 101",
            ),
            (Box::new(|p| p.pens[1].speed = 0.0), "pen red: speed is 0"),
            (Box::new(|p| p.pens[1].ppi = 5), "pen red: ppi is 5"),
            (Box::new(|p| p.pens[1].passes = 0), "pen red: passes is 0"),
            (
                Box::new(|p| p.vector_scale = (2.0, 1.0)),
                "vector-scale is 2",
            ),
            (Box::new(|p| p.hairline_mils = -1.0), "hairline-mils is -1"),
            (
                Box::new(|p| p.bidirectional_offset_mils = 99),
                "bidirectional-offset-mils is 99",
            ),
            (
                Box::new(|p| p.pens[1].colour = [0, 0, 0]),
                "pens black and red have the same colour",
            ),
            (
                Box::new(|p| p.pens[1].colour = [255, 255, 255]),
                "white cannot be a pen colour",
            ),
        ];
        for (change, message) in cases {
            let mut profile = working();
            change(&mut profile);
            let error = profile.validate().unwrap_err().to_string();
            assert!(
                error.contains(message),
                "{error:?} should contain {message:?}"
            );
        }
    }
}
