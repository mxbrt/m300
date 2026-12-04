//! Per-job options: what the user picks in the print dialog or passes with
//! `lp -o`, applied on top of a profile.

use crate::file::words;
use crate::model::{PEN_NAMES, PenMode, Profile, ProfileError};

/// The value that means "keep what the profile says".
pub const FROM_PROFILE: &str = "Profile";

/// Splits a CUPS option string into name and value pairs.
///
/// Follows `cupsParseOptions`: options are separated by spaces, values may be
/// quoted with `'` or `"`, a backslash keeps the next character, a bare
/// `name` means true and a bare `noname` means `name` is false.
pub fn parse(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut name = String::new();
        while let Some(&c) = chars.peek() {
            if c == '=' || c.is_whitespace() {
                break;
            }
            name.push(c);
            chars.next();
        }
        if chars.peek() != Some(&'=') {
            match name.strip_prefix("no") {
                Some(rest) if !rest.is_empty() => out.push((rest.to_owned(), "false".to_owned())),
                _ => out.push((name, "true".to_owned())),
            }
            continue;
        }
        chars.next(); // the '='
        let mut value = String::new();
        let mut quote: Option<char> = None;
        while let Some(&c) = chars.peek() {
            match (quote, c) {
                (None, c) if c.is_whitespace() => break,
                (None, '\'' | '"') => quote = Some(c),
                (Some(q), c) if c == q => quote = None,
                (_, '\\') => {
                    chars.next();
                    if let Some(&escaped) = chars.peek() {
                        value.push(escaped);
                    }
                }
                (_, c) => value.push(c),
            }
            chars.next();
        }
        if !name.is_empty() {
            out.push((name, value));
        }
    }
    out
}

fn on_off(name: &str, value: &str) -> Result<bool, ProfileError> {
    match value.to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "1" => Ok(true),
        "off" | "false" | "no" | "0" => Ok(false),
        _ => Err(ProfileError(format!(
            "option {name}={value}: use On or Off"
        ))),
    }
}

/// Turns a PPD choice such as `ErrorDiffusion` into the profile word
/// `error-diffusion`; profile words pass through unchanged.
fn word(choice: &str) -> String {
    let mut out = String::new();
    for (i, c) in choice.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Finds the pen an option such as `pen-red-power` or `pen2-power` names.
/// Returns the pen index and the setting name.
fn pen_option(name: &str) -> Option<(usize, &str)> {
    let rest = name.strip_prefix("pen")?;
    let rest = rest.strip_prefix('-').unwrap_or(rest);
    let (pen, setting) = rest.split_once('-')?;
    let index = match PEN_NAMES.iter().position(|n| *n == pen) {
        Some(index) => index,
        None => pen.parse::<usize>().ok().filter(|n| (1..=8).contains(n))? - 1,
    };
    Some((index, setting))
}

/// Applies one option to a profile.
///
/// Returns whether the option is one of the driver's. Other options, such
/// as `media` or `copies`, are left to CUPS.
pub fn apply(profile: &mut Profile, name: &str, value: &str) -> Result<bool, ProfileError> {
    let bad = |expected: &str| ProfileError(format!("option {name}={value}: use {expected}"));
    let lower = name.to_ascii_lowercase();

    if let Some((index, setting)) = pen_option(&lower) {
        let pen = &mut profile.pens[index];
        match setting {
            "power" => pen.power = value.parse().map_err(|_| bad("a number from 0 to 100"))?,
            "speed" => pen.speed = value.parse().map_err(|_| bad("a number up to 100"))?,
            "ppi" => pen.ppi = value.parse().map_err(|_| bad("a number from 10 to 1000"))?,
            "passes" => pen.passes = value.parse().map_err(|_| bad("a number from 1 to 20"))?,
            "mode" => {
                pen.mode = PenMode::parse(&value.to_ascii_lowercase())
                    .ok_or_else(|| bad("engrave+cut, engrave, cut or skip"))?;
            }
            _ => {
                return Err(ProfileError(format!(
                    "option {name}: there is no pen setting {setting:?}"
                )));
            }
        }
        return Ok(true);
    }

    let known = matches!(
        lower.as_str(),
        "engravedpi"
            | "dither"
            | "rasterdirection"
            | "engravefrom"
            | "cutorder"
            | "clipart"
            | "mirror"
            | "invert"
    );
    if !known {
        return Ok(false);
    }
    if value == FROM_PROFILE {
        return Ok(true);
    }
    match lower.as_str() {
        "engravedpi" => {
            profile.dpi = value
                .parse()
                .map_err(|_| bad("1000, 500, 333, 250 or 200"))?
        }
        "dither" => {
            profile.dither = words::parse_dither(&word(value))
                .ok_or_else(|| bad("Halftone, ErrorDiffusion or Threshold"))?;
        }
        "rasterdirection" => {
            profile.raster_direction = words::parse_direction(&word(value))
                .ok_or_else(|| bad("Both, LeftToRight or RightToLeft"))?;
        }
        "engravefrom" => {
            profile.from_bottom = match word(value).as_str() {
                "top" => false,
                "bottom" => true,
                _ => return Err(bad("Top or Bottom")),
            };
        }
        "cutorder" => {
            profile.cut_order =
                words::parse_cut_order(&word(value)).ok_or_else(|| bad("Optimized or AsDrawn"))?;
        }
        "clipart" => profile.clipart = on_off(name, value)?,
        "mirror" => profile.mirror = on_off(name, value)?,
        "invert" => profile.invert = on_off(name, value)?,
        _ => unreachable!("checked above"),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProfileSet;
    use crate::model::CutOrder;
    use m300_core::protocol::RasterDirection;
    use m300_pdf::Dither;

    fn pairs(text: &str) -> Vec<(String, String)> {
        parse(text)
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    #[test]
    fn option_strings_are_split_like_cups_does() {
        assert_eq!(
            pairs("Profile=wood EngraveDPI=250  media=Bed"),
            vec![
                pair("Profile", "wood"),
                pair("EngraveDPI", "250"),
                pair("media", "Bed")
            ]
        );
        assert_eq!(
            pairs("job-name='My part' title=\"a b\" path=a\\ b"),
            vec![
                pair("job-name", "My part"),
                pair("title", "a b"),
                pair("path", "a b")
            ]
        );
        assert_eq!(
            pairs("Mirror nocollate no"),
            vec![
                pair("Mirror", "true"),
                pair("collate", "false"),
                pair("no", "true")
            ]
        );
        assert_eq!(
            pairs("empty= next=1"),
            vec![pair("empty", ""), pair("next", "1")]
        );
        assert!(pairs("   ").is_empty());
    }

    #[test]
    fn dialog_choices_override_the_profile() {
        let mut profile = ProfileSet::defaults().profiles["wood"].clone();
        for (name, value) in [
            ("EngraveDPI", "250"),
            ("Dither", "ErrorDiffusion"),
            ("RasterDirection", "LeftToRight"),
            ("EngraveFrom", "Bottom"),
            ("CutOrder", "AsDrawn"),
            ("Clipart", "On"),
            ("Mirror", "true"),
            ("Invert", "On"),
        ] {
            assert_eq!(apply(&mut profile, name, value), Ok(true), "{name}");
        }
        assert_eq!(profile.dpi, 250);
        assert_eq!(profile.dither, Dither::ErrorDiffusion);
        assert_eq!(profile.raster_direction, RasterDirection::East);
        assert_eq!(profile.cut_order, CutOrder::AsDrawn);
        assert!(profile.from_bottom && profile.clipart && profile.mirror && profile.invert);
    }

    #[test]
    fn the_profile_choice_keeps_the_profile_value() {
        let original = ProfileSet::defaults().profiles["wood"].clone();
        let mut profile = original.clone();
        for name in [
            "EngraveDPI",
            "Dither",
            "RasterDirection",
            "EngraveFrom",
            "CutOrder",
            "Clipart",
            "Mirror",
            "Invert",
        ] {
            assert_eq!(apply(&mut profile, name, FROM_PROFILE), Ok(true));
        }
        assert_eq!(profile, original);
    }

    #[test]
    fn pens_can_be_adjusted_by_name_or_number() {
        let mut profile = ProfileSet::defaults().profiles["wood"].clone();
        assert_eq!(apply(&mut profile, "pen-red-power", "80"), Ok(true));
        assert_eq!(apply(&mut profile, "pen-red-speed", "2.5"), Ok(true));
        assert_eq!(apply(&mut profile, "pen2-ppi", "300"), Ok(true));
        assert_eq!(apply(&mut profile, "pen-2-passes", "2"), Ok(true));
        assert_eq!(
            apply(&mut profile, "pen-green-mode", "engrave+cut"),
            Ok(true)
        );
        let red = profile.pens[1];
        assert_eq!(
            (red.power, red.speed, red.ppi, red.passes),
            (80.0, 2.5, 300, 2)
        );
        assert_eq!(profile.pens[2].mode, PenMode::EngraveAndCut);
    }

    #[test]
    fn other_options_are_left_alone() {
        let mut profile = ProfileSet::defaults().profiles["wood"].clone();
        for name in [
            "media",
            "copies",
            "PageSize",
            "Profile",
            "penguin",
            "pen9-power",
            "pen-pink-power",
        ] {
            assert_eq!(apply(&mut profile, name, "x"), Ok(false), "{name}");
        }
    }

    #[test]
    fn bad_values_are_explained() {
        let mut profile = ProfileSet::defaults().profiles["wood"].clone();
        let cases = [
            ("EngraveDPI", "fine", "use 1000, 500, 333, 250 or 200"),
            (
                "Dither",
                "Dots",
                "use Halftone, ErrorDiffusion or Threshold",
            ),
            (
                "RasterDirection",
                "Up",
                "use Both, LeftToRight or RightToLeft",
            ),
            ("EngraveFrom", "Left", "use Top or Bottom"),
            ("CutOrder", "Random", "use Optimized or AsDrawn"),
            ("Mirror", "maybe", "use On or Off"),
            ("pen-red-power", "lots", "a number from 0 to 100"),
            ("pen-red-speed", "fast", "a number up to 100"),
            ("pen-red-ppi", "x", "a number from 10 to 1000"),
            ("pen-red-passes", "-1", "a number from 1 to 20"),
            ("pen-red-mode", "burn", "engrave+cut, engrave, cut or skip"),
            ("pen-red-colour", "blue", "no pen setting \"colour\""),
        ];
        for (name, value, message) in cases {
            let error = apply(&mut profile, name, value).unwrap_err().to_string();
            assert!(error.contains(message), "{name}={value}: {error:?}");
        }
    }
}
