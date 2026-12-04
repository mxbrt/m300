//! Reading and writing the profiles file (TOML).

use std::collections::BTreeMap;

use m300_core::protocol::RasterDirection;
use m300_pdf::{Dither, PEN_COLOURS};
use serde::{Deserialize, Serialize};

use crate::model::{CutOrder, PEN_NAMES, PenMode, PenSettings, Profile, ProfileError};

/// The profiles that ship with the driver.
pub const DEFAULT_PROFILES: &str = include_str!("../data/defaults.toml");

/// All profiles of an installation.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileSet {
    /// Profiles by identifier.
    pub profiles: BTreeMap<String, Profile>,
    /// Identifier of the profile used when none is chosen.
    pub default: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSet {
    default: Option<String>,
    #[serde(default)]
    profiles: BTreeMap<String, FileProfile>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct FileProfile {
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dpi: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dither: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    raster_direction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    engrave_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cut_order: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    clipart: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mirror: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    invert: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hairline_mils: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vector_scale: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bidirectional_offset_mils: Option<i32>,
    #[serde(default)]
    pens: BTreeMap<String, FilePen>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FilePen {
    mode: String,
    power: f64,
    speed: f64,
    ppi: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    passes: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colour: Option<String>,
}

/// Words for the option values, shared by the file, the PPD and job options.
pub(crate) mod words {
    use super::*;

    pub fn dither(value: Dither) -> &'static str {
        match value {
            Dither::Halftone => "halftone",
            Dither::ErrorDiffusion => "error-diffusion",
            Dither::Threshold => "threshold",
        }
    }

    pub fn parse_dither(text: &str) -> Option<Dither> {
        Some(match text {
            "halftone" => Dither::Halftone,
            "error-diffusion" => Dither::ErrorDiffusion,
            "threshold" => Dither::Threshold,
            _ => return None,
        })
    }

    pub fn direction(value: RasterDirection) -> &'static str {
        match value {
            RasterDirection::Both => "both",
            RasterDirection::East => "left-to-right",
            RasterDirection::West => "right-to-left",
        }
    }

    pub fn parse_direction(text: &str) -> Option<RasterDirection> {
        Some(match text {
            "both" => RasterDirection::Both,
            "left-to-right" => RasterDirection::East,
            "right-to-left" => RasterDirection::West,
            _ => return None,
        })
    }

    pub fn cut_order(value: CutOrder) -> &'static str {
        match value {
            CutOrder::Optimized => "optimized",
            CutOrder::AsDrawn => "as-drawn",
        }
    }

    pub fn parse_cut_order(text: &str) -> Option<CutOrder> {
        Some(match text {
            "optimized" => CutOrder::Optimized,
            "as-drawn" => CutOrder::AsDrawn,
            _ => return None,
        })
    }

    pub fn colour(rgb: [u8; 3]) -> String {
        format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
    }

    pub fn parse_colour(text: &str) -> Option<[u8; 3]> {
        let hex = text.strip_prefix('#').unwrap_or(text);
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some([byte(0)?, byte(2)?, byte(4)?])
    }
}

fn error(id: &str, text: impl std::fmt::Display) -> ProfileError {
    ProfileError(format!("profile {id}: {text}"))
}

/// Whether a profile identifier can be used as a PPD option keyword.
pub(crate) fn valid_identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 30
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn profile_from_file(id: &str, file: FileProfile) -> Result<Profile, ProfileError> {
    let mut profile = Profile {
        name: file.name.unwrap_or_else(|| id.to_owned()),
        ..Profile::default()
    };
    if profile.name.is_empty()
        || profile.name.len() > 60
        || profile.name.contains(['"', '\n', '\r'])
    {
        return Err(error(
            id,
            "name must be 1 to 60 characters without quotes or line breaks",
        ));
    }
    profile.note = file
        .note
        .unwrap_or_default()
        .replace(['"', '\n', '\r'], " ");
    if let Some(dpi) = file.dpi {
        profile.dpi = dpi;
    }
    if let Some(text) = file.dither {
        profile.dither = words::parse_dither(&text).ok_or_else(|| {
            error(
                id,
                format!("dither is {text:?}; use halftone, error-diffusion or threshold"),
            )
        })?;
    }
    if let Some(text) = file.raster_direction {
        profile.raster_direction = words::parse_direction(&text).ok_or_else(|| {
            error(
                id,
                format!("raster-direction is {text:?}; use both, left-to-right or right-to-left"),
            )
        })?;
    }
    if let Some(text) = file.engrave_from {
        profile.from_bottom = match text.as_str() {
            "top" => false,
            "bottom" => true,
            _ => {
                return Err(error(
                    id,
                    format!("engrave-from is {text:?}; use top or bottom"),
                ));
            }
        };
    }
    if let Some(text) = file.cut_order {
        profile.cut_order = words::parse_cut_order(&text).ok_or_else(|| {
            error(
                id,
                format!("cut-order is {text:?}; use optimized or as-drawn"),
            )
        })?;
    }
    profile.clipart = file.clipart.unwrap_or(false);
    profile.mirror = file.mirror.unwrap_or(false);
    profile.invert = file.invert.unwrap_or(false);
    if let Some(value) = file.hairline_mils {
        profile.hairline_mils = value;
    }
    if let Some([x, y]) = file.vector_scale {
        profile.vector_scale = (x, y);
    }
    if let Some(value) = file.bidirectional_offset_mils {
        profile.bidirectional_offset_mils = value;
    }
    for (name, pen) in file.pens {
        let index = PEN_NAMES.iter().position(|n| *n == name).ok_or_else(|| {
            error(
                id,
                format!(
                    "there is no pen {name:?}; the pens are {}",
                    PEN_NAMES.join(", ")
                ),
            )
        })?;
        let mode = PenMode::parse(&pen.mode).ok_or_else(|| {
            error(
                id,
                format!(
                    "pen {name}: mode is {:?}; use engrave+cut, engrave, cut or skip",
                    pen.mode
                ),
            )
        })?;
        let colour = match pen.colour {
            None => PEN_COLOURS[index],
            Some(text) => words::parse_colour(&text).ok_or_else(|| {
                error(
                    id,
                    format!("pen {name}: colour is {text:?}; write it like #ff6600"),
                )
            })?,
        };
        profile.pens[index] = PenSettings {
            mode,
            power: pen.power,
            speed: pen.speed,
            ppi: pen.ppi,
            passes: pen.passes.unwrap_or(1),
            colour,
        };
    }
    profile.validate().map_err(|e| error(id, e))?;
    Ok(profile)
}

fn profile_to_file(profile: &Profile) -> FileProfile {
    let defaults = Profile::default();
    let differs = |changed: bool| changed.then_some(());
    FileProfile {
        name: Some(profile.name.clone()),
        note: (!profile.note.is_empty()).then(|| profile.note.clone()),
        dpi: differs(profile.dpi != defaults.dpi).map(|()| profile.dpi),
        dither: differs(profile.dither != defaults.dither)
            .map(|()| words::dither(profile.dither).to_owned()),
        raster_direction: differs(profile.raster_direction != defaults.raster_direction)
            .map(|()| words::direction(profile.raster_direction).to_owned()),
        engrave_from: profile.from_bottom.then(|| "bottom".to_owned()),
        cut_order: differs(profile.cut_order != defaults.cut_order)
            .map(|()| words::cut_order(profile.cut_order).to_owned()),
        clipart: profile.clipart.then_some(true),
        mirror: profile.mirror.then_some(true),
        invert: profile.invert.then_some(true),
        hairline_mils: differs(profile.hairline_mils != defaults.hairline_mils)
            .map(|()| profile.hairline_mils),
        vector_scale: differs(profile.vector_scale != defaults.vector_scale)
            .map(|()| [profile.vector_scale.0, profile.vector_scale.1]),
        bidirectional_offset_mils: differs(profile.bidirectional_offset_mils != 0)
            .map(|()| profile.bidirectional_offset_mils),
        pens: profile
            .pens
            .iter()
            .enumerate()
            .filter(|(_, pen)| pen.mode != PenMode::Skip)
            .map(|(i, pen)| {
                let file_pen = FilePen {
                    mode: pen.mode.as_str().to_owned(),
                    power: pen.power,
                    speed: pen.speed,
                    ppi: pen.ppi,
                    passes: (pen.passes != 1).then_some(pen.passes),
                    colour: (pen.colour != PEN_COLOURS[i]).then(|| words::colour(pen.colour)),
                };
                (PEN_NAMES[i].to_owned(), file_pen)
            })
            .collect(),
    }
}

impl ProfileSet {
    /// Reads a profiles file.
    pub fn from_toml(text: &str) -> Result<Self, ProfileError> {
        let file: FileSet = toml::from_str(text).map_err(|e| ProfileError(e.to_string()))?;
        if file.profiles.is_empty() {
            return Err(ProfileError("the file defines no profiles".into()));
        }
        let mut profiles = BTreeMap::new();
        for (id, profile) in file.profiles {
            if !valid_identifier(&id) {
                return Err(ProfileError(format!(
                    "profile identifier {id:?}: use up to 30 lower-case letters, digits and hyphens"
                )));
            }
            profiles.insert(id.clone(), profile_from_file(&id, profile)?);
        }
        let default = match file.default {
            Some(id) if profiles.contains_key(&id) => id,
            Some(id) => {
                return Err(ProfileError(format!(
                    "default is {id:?}, which is not a profile"
                )));
            }
            None => profiles.keys().next().expect("not empty").clone(),
        };
        Ok(ProfileSet { profiles, default })
    }

    /// The profiles that ship with the driver.
    pub fn defaults() -> Self {
        Self::from_toml(DEFAULT_PROFILES).expect("the built-in profiles are valid")
    }

    /// Writes the profiles as a file that [`ProfileSet::from_toml`] reads back.
    pub fn to_toml(&self) -> String {
        let file = FileSet {
            default: Some(self.default.clone()),
            profiles: self
                .profiles
                .iter()
                .map(|(id, p)| (id.clone(), profile_to_file(p)))
                .collect(),
        };
        toml::to_string(&file).expect("profiles always serialise")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_profiles_are_valid_and_complete() {
        let set = ProfileSet::defaults();
        assert_eq!(set.default, "wood");
        assert_eq!(set.profiles.len(), 18);
        let wood = &set.profiles["wood"];
        assert_eq!(wood.name, "Wood");
        // The M-300 manual's 25 W wood settings, confirmed on the machine.
        assert_eq!(
            (wood.pens[0].mode, wood.pens[0].power, wood.pens[0].speed),
            (PenMode::Engrave, 100.0, 33.0)
        );
        assert_eq!(
            (
                wood.pens[1].mode,
                wood.pens[1].power,
                wood.pens[1].speed,
                wood.pens[1].ppi
            ),
            (PenMode::Cut, 50.0, 1.3, 250)
        );
        assert_eq!(wood.pens[4].mode, PenMode::Cut, "blue scores");
        assert_eq!(
            wood.pens[2].mode,
            PenMode::Skip,
            "no deeper engraving setting for wood"
        );
        for (id, profile) in &set.profiles {
            assert!(profile.pens[0].mode.engraves(), "{id}: black engraves");
            assert!(
                profile.note.contains("25 W") || id == "test",
                "{id}: says which laser"
            );
        }
    }

    #[test]
    fn a_set_survives_writing_and_reading() {
        let mut set = ProfileSet::defaults();
        let custom = set.profiles.get_mut("wood").unwrap();
        custom.dpi = 250;
        custom.dither = Dither::ErrorDiffusion;
        custom.raster_direction = RasterDirection::East;
        custom.from_bottom = true;
        custom.cut_order = CutOrder::AsDrawn;
        custom.mirror = true;
        custom.vector_scale = (1.003, 0.998);
        custom.bidirectional_offset_mils = -3;
        custom.pens[7] = PenSettings {
            mode: PenMode::EngraveAndCut,
            power: 12.5,
            speed: 0.4,
            ppi: 1000,
            passes: 3,
            colour: [10, 20, 30],
        };
        let text = set.to_toml();
        assert_eq!(ProfileSet::from_toml(&text).unwrap(), set, "{text}");
    }

    #[test]
    fn a_minimal_file_uses_defaults() {
        let set = ProfileSet::from_toml(
            "[profiles.card]\n[profiles.card.pens]\nred = { mode = \"cut\", power = 20, speed = 5, ppi = 300 }\n",
        )
        .unwrap();
        assert_eq!(set.default, "card");
        let card = &set.profiles["card"];
        assert_eq!(
            (card.name.as_str(), card.dpi, card.pens[1].passes),
            ("card", 500, 1)
        );
        assert_eq!(card.pens[1].colour, [255, 0, 0]);
        assert_eq!(card.pens[0].mode, PenMode::Skip);
    }

    #[test]
    fn mistakes_are_explained() {
        let pen = "red = { mode = \"cut\", power = 20, speed = 5, ppi = 300 }";
        let cases = [
            (String::new(), "no profiles"),
            ("[profiles.Bad_Name]".into(), "lower-case letters"),
            (format!("default = \"x\"\n[profiles.a.pens]\n{pen}"), "not a profile"),
            ("[profiles.a.pens]\npurple = { mode = \"cut\", power = 1, speed = 1, ppi = 100 }".into(), "no pen \"purple\""),
            ("[profiles.a.pens]\nred = { mode = \"burn\", power = 1, speed = 1, ppi = 100 }".into(), "mode is \"burn\""),
            ("[profiles.a.pens]\nred = { mode = \"cut\", power = 120, speed = 1, ppi = 100 }".into(), "profile a: pen red: power is 120"),
            ("[profiles.a.pens]\nred = { mode = \"cut\", power = 1, speed = 1, ppi = 100, colour = \"red\" }".into(), "write it like #ff6600"),
            (format!("[profiles.a]\ndither = \"dots\"\n[profiles.a.pens]\n{pen}"), "dither is \"dots\""),
            (format!("[profiles.a]\nraster-direction = \"up\"\n[profiles.a.pens]\n{pen}"), "raster-direction is \"up\""),
            (format!("[profiles.a]\nengrave-from = \"left\"\n[profiles.a.pens]\n{pen}"), "engrave-from is \"left\""),
            (format!("[profiles.a]\ncut-order = \"random\"\n[profiles.a.pens]\n{pen}"), "cut-order is \"random\""),
            (format!("[profiles.a]\ndpi = 300\n[profiles.a.pens]\n{pen}"), "dpi is 300"),
            (format!("[profiles.a]\nspeed = 3\n[profiles.a.pens]\n{pen}"), "unknown field"),
            (format!("[profiles.a]\nname = \"\"\n[profiles.a.pens]\n{pen}"), "name must be"),
            ("profiles = 3".into(), "invalid type"),
        ];
        for (text, message) in cases {
            let error = ProfileSet::from_toml(&text).unwrap_err().to_string();
            assert!(
                error.contains(message),
                "{text:?}: {error:?} should contain {message:?}"
            );
        }
    }

    #[test]
    fn option_words_round_trip() {
        for value in [Dither::Halftone, Dither::ErrorDiffusion, Dither::Threshold] {
            assert_eq!(words::parse_dither(words::dither(value)), Some(value));
        }
        for value in [
            RasterDirection::Both,
            RasterDirection::East,
            RasterDirection::West,
        ] {
            assert_eq!(words::parse_direction(words::direction(value)), Some(value));
        }
        for value in [CutOrder::Optimized, CutOrder::AsDrawn] {
            assert_eq!(words::parse_cut_order(words::cut_order(value)), Some(value));
        }
        assert_eq!(
            words::parse_colour(&words::colour([255, 102, 0])),
            Some([255, 102, 0])
        );
        assert_eq!(words::parse_colour("ff6600"), Some([255, 102, 0]));
        assert_eq!(words::parse_colour("#ff66"), None);
        assert_eq!(words::parse_colour("#ff66zz"), None);
    }
}
