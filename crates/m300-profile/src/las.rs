//! Imports settings saved by the vendor's Windows driver (`.LAS` files).

use std::collections::BTreeMap;

use m300_core::protocol::{M300, RasterDirection, Resolution};
use m300_pdf::PEN_COLOURS;

use crate::model::{CutOrder, PenMode, PenSettings, Profile, ProfileError};

/// The result of importing a `.LAS` file.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// The settings as a profile.
    pub profile: Profile,
    /// Settings in the file that have no counterpart here, for the user to know.
    pub notes: Vec<String>,
}

/// Settings that are read from the file.
const USED: [&str; 17] = [
    "PenPowers",
    "PenSpeedsCips",
    "PenRates",
    "PenMode",
    "PenColorValue",
    "Resolution",
    "ScanResolution",
    "RasterDir",
    "PrintDir",
    "Mirror",
    "InvertColor",
    "VectorXScale",
    "VectorYScale",
    "LLTweak",
    "VectorOptimizer",
    "PrintMode",
    "Rotary",
];

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Reads a `.LAS` file into a profile with the given name.
pub fn import(text: &str, name: &str) -> Result<Imported, ProfileError> {
    let mut values: BTreeMap<&str, &str> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim(), value.trim());
        }
    }
    let missing =
        |key: &str| ProfileError(format!("this is not a ULS settings file: {key} is missing"));
    let list = |key: &'static str| -> Result<Vec<i64>, ProfileError> {
        let numbers: Vec<i64> = values
            .get(key)
            .ok_or_else(|| missing(key))?
            .split_whitespace()
            .map(|n| {
                n.parse()
                    .map_err(|_| ProfileError(format!("{key} holds {n:?}, which is not a number")))
            })
            .collect::<Result<_, _>>()?;
        if numbers.len() < 8 {
            return Err(ProfileError(format!(
                "{key} lists {} pens, expected 8",
                numbers.len()
            )));
        }
        Ok(numbers)
    };
    let number = |key: &str| values.get(key).and_then(|v| v.parse::<i64>().ok());

    let powers = list("PenPowers")?;
    let speeds = list("PenSpeedsCips")?;
    let rates = list("PenRates")?;
    let modes = list("PenMode")?;
    let colours = match values.contains_key("PenColorValue") {
        true => Some(list("PenColorValue")?),
        false => None,
    };

    let mut profile = Profile {
        name: name.to_owned(),
        note: "Imported from a ULS settings file".into(),
        ..Profile::default()
    };
    for i in 0..8 {
        let colour = match &colours {
            // A Windows COLORREF: 0x00BBGGRR.
            Some(list) => [list[i] as u8, (list[i] >> 8) as u8, (list[i] >> 16) as u8],
            None => PEN_COLOURS[i],
        };
        profile.pens[i] = PenSettings {
            mode: match modes[i] {
                0 => PenMode::EngraveAndCut,
                1 => PenMode::Engrave,
                2 | 4 => PenMode::Cut,
                _ => PenMode::Skip,
            },
            power: powers[i] as f64 / 10.0,
            speed: round2(speeds[i] as f64 / f64::from(M300.max_speed_cips) * 100.0),
            ppi: rates[i].clamp(10, 1000) as u16,
            passes: 1,
            colour,
        };
    }

    let mut notes = Vec::new();
    if let Some(dpi) = number("ScanResolution").or_else(|| number("Resolution")) {
        profile.dpi = Resolution::from_dpi(dpi.clamp(1, 1000) as u32)
            .effective_dpi()
            .max(200);
    }
    match values.get("RasterDir").copied() {
        Some("E") => profile.raster_direction = RasterDirection::East,
        Some("W") => profile.raster_direction = RasterDirection::West,
        _ => profile.raster_direction = RasterDirection::Both,
    }
    profile.from_bottom = number("PrintDir") == Some(i64::from(b'U'));
    profile.mirror = number("Mirror") == Some(1);
    profile.invert = number("InvertColor") == Some(1);
    if let (Some(x), Some(y)) = (number("VectorXScale"), number("VectorYScale")) {
        profile.vector_scale = (x as f64 / 10_000.0, y as f64 / 10_000.0);
    }
    profile.bidirectional_offset_mils = number("LLTweak").unwrap_or(0) as i32;
    profile.cut_order = if number("VectorOptimizer") == Some(0) {
        CutOrder::AsDrawn
    } else {
        CutOrder::Optimized
    };

    if number("PrintMode").unwrap_or(0) != 0 {
        notes.push("the file selects a special print mode (clipart, 3D or stamp); set clipart by hand if wanted".into());
    }
    if number("Rotary") == Some(1) {
        notes.push("the rotary attachment is not supported".into());
    }
    if let Some(dither) = values.get("DitherType") {
        notes.push(format!(
            "DitherType={dither} was not imported; choose the dither method by hand"
        ));
    }
    let ignored = values
        .keys()
        .filter(|k| !USED.contains(k) && **k != "DitherType")
        .count();
    if ignored > 0 {
        notes.push(format!(
            "{ignored} other settings in the file do not apply to this driver"
        ));
    }

    // Skipped pens may carry values this driver would reject; make them harmless.
    for pen in &mut profile.pens {
        if pen.mode == PenMode::Skip {
            *pen = PenSettings::skipped(pen.colour);
        }
    }
    profile.validate()?;
    Ok(Imported { profile, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use m300_core::protocol::Pen;

    fn capture() -> String {
        let path = format!(
            "{}/../../tests/fixtures/windows-capture.las",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn the_capture_settings_import_to_the_values_the_driver_sent() {
        let imported = import(&capture(), "Capture").unwrap();
        let profile = &imported.profile;
        assert_eq!(profile.name, "Capture");
        assert_eq!(profile.dpi, 500);
        assert_eq!(profile.raster_direction, RasterDirection::Both);
        assert!(!profile.from_bottom && !profile.mirror && !profile.invert);
        assert_eq!(profile.vector_scale, (1.0, 1.0));
        assert_eq!(profile.cut_order, CutOrder::AsDrawn);

        let modes: Vec<PenMode> = profile.pens.iter().map(|p| p.mode).collect();
        use PenMode::{Cut, EngraveAndCut};
        assert_eq!(
            modes,
            [
                EngraveAndCut,
                Cut,
                EngraveAndCut,
                EngraveAndCut,
                Cut,
                EngraveAndCut,
                EngraveAndCut,
                EngraveAndCut
            ]
        );
        assert_eq!(profile.pens[7].colour, [255, 102, 0], "orange");
        assert_eq!(profile.pens[4].colour, [0, 0, 255], "blue");

        // The same machine units the Windows driver stored: 33 %, 8.3 % and 1.3 % speed.
        let pens = profile.machine_pens();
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
                power: 800,
                speed: 374,
                ppi: 500
            }
        );
        assert_eq!(
            pens[&5],
            Pen {
                power: 500,
                speed: 59,
                ppi: 250
            }
        );

        assert!(
            imported.notes.iter().any(|n| n.contains("DitherType=1")),
            "{:?}",
            imported.notes
        );
        assert!(imported.notes.iter().any(|n| n.contains("other settings")));
    }

    #[test]
    fn other_files_are_rejected_with_a_reason() {
        assert!(
            import("hello", "x")
                .unwrap_err()
                .to_string()
                .contains("PenPowers is missing")
        );
        let short = "PenPowers=1 2 3\nPenSpeedsCips=1\nPenRates=1\nPenMode=1";
        assert!(
            import(short, "x")
                .unwrap_err()
                .to_string()
                .contains("lists 3 pens")
        );
        let text = capture().replace("PenPowers=1000", "PenPowers=lots");
        assert!(
            import(&text, "x")
                .unwrap_err()
                .to_string()
                .contains("not a number")
        );
    }

    #[test]
    fn options_are_translated() {
        let text = capture()
            .replace("RasterDir=B", "RasterDir=E")
            .replace("PrintDir=68", "PrintDir=85")
            .replace("Mirror=0", "Mirror=1")
            .replace("VectorXScale=10000", "VectorXScale=10030")
            .replace("VectorOptimizer=0", "VectorOptimizer=1")
            .replace("ScanResolution=500", "ScanResolution=250")
            .replace("PenMode=0 2", "PenMode=3 1")
            .replace("Rotary=0", "Rotary=1")
            .replace("PrintMode=0", "PrintMode=2");
        let imported = import(&text, "x").unwrap();
        let profile = imported.profile;
        assert_eq!(profile.raster_direction, RasterDirection::East);
        assert!(profile.from_bottom && profile.mirror);
        assert_eq!(profile.vector_scale, (1.003, 1.0));
        assert_eq!(profile.cut_order, CutOrder::Optimized);
        assert_eq!(profile.dpi, 250);
        assert_eq!(
            (profile.pens[0].mode, profile.pens[1].mode),
            (PenMode::Skip, PenMode::Engrave)
        );
        assert!(imported.notes.iter().any(|n| n.contains("rotary")));
        assert!(
            imported
                .notes
                .iter()
                .any(|n| n.contains("special print mode"))
        );
    }
}
