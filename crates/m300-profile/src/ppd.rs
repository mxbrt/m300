//! The PPD file: what tells CUPS and the print dialog about the driver, and
//! what carries the profiles to the filter.
//!
//! A CUPS filter runs in a sandbox and may read little besides its PPD, so
//! the profiles are embedded in it as `*m300Profile` entries.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use m300_core::protocol::M300;

use crate::file::{ProfileSet, valid_identifier, words};
use crate::model::{PenMode, PenSettings, Profile, ProfileError};
use crate::options::FROM_PROFILE;

/// The MIME type of an M-300 job stream.
pub const JOB_MIME_TYPE: &str = "application/vnd.uls-m300";

/// Keyword of the bed's page size: the Adobe name for 24 x 12 in without margins.
pub const BED_PAGE_SIZE: &str = "12x24Rotated.Fullbleed";

/// Page sizes offered besides the bed: name, label, width and height in points.
const EXTRA_PAGE_SIZES: [(&str, &str, u32, u32); 4] = [
    ("A4.Fullbleed", "A4", 595, 842),
    ("A4Rotated.Fullbleed", "A4 landscape", 842, 595),
    ("Letter.Fullbleed", "US Letter", 612, 792),
    ("LetterRotated.Fullbleed", "US Letter landscape", 792, 612),
];

/// A dialog option: keyword, label, and choices as (keyword, label).
type DialogOption = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The dialog options. Every option also gets the choice "Profile".
const OPTIONS: [DialogOption; 8] = [
    (
        "EngraveDPI",
        "Engraving resolution",
        &[
            ("1000", "1000 dpi"),
            ("500", "500 dpi"),
            ("333", "333 dpi"),
            ("250", "250 dpi"),
            ("200", "200 dpi"),
        ],
    ),
    (
        "Dither",
        "Shades",
        &[
            ("Halftone", "Halftone pattern"),
            ("ErrorDiffusion", "Error diffusion"),
            ("Threshold", "Black and white"),
        ],
    ),
    (
        "RasterDirection",
        "Engraving direction",
        &[
            ("Both", "Both directions"),
            ("LeftToRight", "Left to right"),
            ("RightToLeft", "Right to left"),
        ],
    ),
    (
        "EngraveFrom",
        "Engrave from",
        &[("Top", "Top"), ("Bottom", "Bottom")],
    ),
    (
        "CutOrder",
        "Cutting order",
        &[("Optimized", "Inner shapes first"), ("AsDrawn", "As drawn")],
    ),
    ("Clipart", "Clipart mode", &[("On", "On"), ("Off", "Off")]),
    ("Mirror", "Mirror", &[("On", "On"), ("Off", "Off")]),
    ("Invert", "Invert", &[("On", "On"), ("Off", "Off")]),
];

fn number(value: f64) -> String {
    format!("{value}")
}

/// Writes a profile as the text embedded in the PPD.
fn encode(profile: &Profile) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "name={}", ascii(&profile.name).replace('"', " "));
    let _ = writeln!(out, "note={}", ascii(&profile.note).replace('"', " "));
    let _ = writeln!(
        out,
        "dpi={} dither={} direction={} from={} order={} clipart={} mirror={} invert={} hairline={} xscale={} yscale={} offset={}",
        profile.dpi,
        words::dither(profile.dither),
        words::direction(profile.raster_direction),
        if profile.from_bottom { "bottom" } else { "top" },
        words::cut_order(profile.cut_order),
        u8::from(profile.clipart),
        u8::from(profile.mirror),
        u8::from(profile.invert),
        number(profile.hairline_mils),
        number(profile.vector_scale.0),
        number(profile.vector_scale.1),
        profile.bidirectional_offset_mils,
    );
    for (i, pen) in profile.pens.iter().enumerate() {
        let _ = writeln!(
            out,
            "{} {} {} {} {} {} {}",
            i + 1,
            pen.mode.as_str(),
            number(pen.power),
            number(pen.speed),
            pen.ppi,
            pen.passes,
            &words::colour(pen.colour)[1..],
        );
    }
    out
}

fn decode(id: &str, text: &str) -> Result<Profile, ProfileError> {
    let bad = |what: &str| ProfileError(format!("the PPD's profile {id} is damaged: {what}"));
    let mut profile = Profile::default();
    let mut pens_seen = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(name) = line.strip_prefix("name=") {
            profile.name = name.to_owned();
        } else if let Some(note) = line.strip_prefix("note=") {
            profile.note = note.to_owned();
        } else if line.starts_with("dpi=") {
            for token in line.split_whitespace() {
                let (key, value) = token
                    .split_once('=')
                    .ok_or_else(|| bad("an option without a value"))?;
                let flag = || Ok::<bool, ProfileError>(value == "1");
                let float = || value.parse::<f64>().map_err(|_| bad("a number"));
                match key {
                    "dpi" => profile.dpi = value.parse().map_err(|_| bad("dpi"))?,
                    "dither" => {
                        profile.dither = words::parse_dither(value).ok_or_else(|| bad("dither"))?
                    }
                    "direction" => {
                        profile.raster_direction =
                            words::parse_direction(value).ok_or_else(|| bad("direction"))?;
                    }
                    "from" => profile.from_bottom = value == "bottom",
                    "order" => {
                        profile.cut_order =
                            words::parse_cut_order(value).ok_or_else(|| bad("order"))?
                    }
                    "clipart" => profile.clipart = flag()?,
                    "mirror" => profile.mirror = flag()?,
                    "invert" => profile.invert = flag()?,
                    "hairline" => profile.hairline_mils = float()?,
                    "xscale" => profile.vector_scale.0 = float()?,
                    "yscale" => profile.vector_scale.1 = float()?,
                    "offset" => {
                        profile.bidirectional_offset_mils =
                            value.parse().map_err(|_| bad("offset"))?
                    }
                    _ => {} // written by a newer version
                }
            }
        } else {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [number, mode, power, speed, ppi, passes, colour] = fields[..] else {
                return Err(bad("a pen line"));
            };
            let index = number
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=8).contains(n))
                .ok_or_else(|| bad("a pen number"))?
                - 1;
            profile.pens[index] = PenSettings {
                mode: PenMode::parse(mode).ok_or_else(|| bad("a pen mode"))?,
                power: power.parse().map_err(|_| bad("a pen power"))?,
                speed: speed.parse().map_err(|_| bad("a pen speed"))?,
                ppi: ppi.parse().map_err(|_| bad("a pen pulse rate"))?,
                passes: passes.parse().map_err(|_| bad("a pen pass count"))?,
                colour: words::parse_colour(colour).ok_or_else(|| bad("a pen colour"))?,
            };
            pens_seen += 1;
        }
    }
    if pens_seen != 8 {
        return Err(bad("it does not list eight pens"));
    }
    profile
        .validate()
        .map_err(|e| ProfileError(format!("the PPD's profile {id}: {e}")))?;
    Ok(profile)
}

/// Encodes PPD text for writing to a file. PPD files are Latin-1; characters
/// outside it become question marks.
pub fn to_bytes(ppd: &str) -> Vec<u8> {
    ppd.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// Decodes the bytes of a PPD file.
pub fn from_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// Writes text in plain ASCII, as PPD files for English must be: common
/// accented letters are spelled out, anything else becomes a question mark.
fn ascii(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            ' '..='~' => out.push(c),
            '\u{e4}' => out.push_str("ae"),
            '\u{f6}' => out.push_str("oe"),
            '\u{fc}' => out.push_str("ue"),
            '\u{c4}' => out.push_str("Ae"),
            '\u{d6}' => out.push_str("Oe"),
            '\u{dc}' => out.push_str("Ue"),
            '\u{df}' => out.push_str("ss"),
            '\u{e0}'..='\u{e5}' => out.push('a'),
            '\u{e8}'..='\u{eb}' => out.push('e'),
            '\u{ec}'..='\u{ef}' => out.push('i'),
            '\u{f2}'..='\u{f5}' => out.push('o'),
            '\u{f9}'..='\u{fb}' => out.push('u'),
            '\u{e7}' => out.push('c'),
            '\u{f1}' => out.push('n'),
            _ => out.push('?'),
        }
    }
    out
}

/// Makes text safe for a PPD translation string.
fn label(text: &str) -> String {
    ascii(text)
        .chars()
        .map(|c| {
            if matches!(c, ':' | '"' | '<' | '>' | '/') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// Writes the PPD file for a set of profiles.
///
/// `filter` is the filter program as CUPS should run it: a bare name if it
/// is installed in CUPS's filter directory, otherwise an absolute path.
pub fn generate(set: &ProfileSet, filter: &str) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let bed_width = M300.bed_width_mils as u32 * 72 / 1000;
    let bed_height = M300.bed_height_mils as u32 * 72 / 1000;
    let mut ppd = String::new();
    let mut line = |text: std::fmt::Arguments<'_>| {
        let _ = writeln!(ppd, "{text}");
    };

    line(format_args!("*PPD-Adobe: \"4.3\""));
    line(format_args!(
        "*% Universal Laser Systems M-300, generated by m300 {version}."
    ));
    line(format_args!(
        "*% Do not edit: change the profiles file and regenerate with `m300 setup`."
    ));
    line(format_args!("*FormatVersion: \"4.3\""));
    // A PPD's FileVersion may hold only digits and dots, so a pre-release
    // suffix such as "-rc.1" is left out here. The NickName has it in full.
    let file_version = version.split(['-', '+']).next().unwrap_or(version);
    line(format_args!("*FileVersion: \"{file_version}\""));
    line(format_args!("*LanguageVersion: English"));
    line(format_args!("*LanguageEncoding: ISOLatin1"));
    line(format_args!("*PCFileName: \"M300.PPD\""));
    line(format_args!("*Manufacturer: \"Universal Laser Systems\""));
    line(format_args!("*Product: \"(M-300)\""));
    line(format_args!(
        "*ModelName: \"Universal Laser Systems M-300\""
    ));
    line(format_args!("*ShortNickName: \"ULS M-300\""));
    line(format_args!(
        "*NickName: \"Universal Laser Systems M-300, m300 {version}\""
    ));
    line(format_args!("*PSVersion: \"(3010.000) 0\""));
    line(format_args!("*LanguageLevel: \"3\""));
    line(format_args!("*ColorDevice: True"));
    line(format_args!("*DefaultColorSpace: RGB"));
    line(format_args!("*FileSystem: False"));
    line(format_args!("*Throughput: \"1\""));
    line(format_args!("*LandscapeOrientation: Plus90"));
    line(format_args!("*TTRasterizer: Type42"));
    line(format_args!("*cupsVersion: 2.2"));
    line(format_args!("*cupsModelNumber: 300"));
    line(format_args!("*cupsManualCopies: False"));
    line(format_args!("*cupsLanguages: \"en\""));
    line(format_args!("*cupsFilter: \"application/pdf 0 {filter}\""));
    line(format_args!(
        "*cupsFilter2: \"application/pdf {JOB_MIME_TYPE} 0 {filter}\""
    ));
    line(format_args!("*DefaultResolution: 500dpi"));
    line(format_args!(""));

    // Page sizes. The bed is the default; smaller pages sit in its top-left corner.
    let mut sizes = vec![(
        BED_PAGE_SIZE,
        "Bed 24 x 12 in".to_owned(),
        bed_width,
        bed_height,
    )];
    sizes.extend(
        EXTRA_PAGE_SIZES
            .iter()
            .map(|&(k, l, w, h)| (k, l.to_owned(), w, h)),
    );
    for (keyword, order) in [("PageSize", 10), ("PageRegion", 10)] {
        line(format_args!("*OpenUI *{keyword}/Page Size: PickOne"));
        line(format_args!(
            "*OrderDependency: {order} AnySetup *{keyword}"
        ));
        line(format_args!("*Default{keyword}: {BED_PAGE_SIZE}"));
        for (name, text, width, height) in &sizes {
            line(format_args!(
                "*{keyword} {name}/{text}: \"<</PageSize[{width} {height}]/ImagingBBox null>>setpagedevice\""
            ));
        }
        line(format_args!("*CloseUI: *{keyword}"));
    }
    line(format_args!("*DefaultImageableArea: {BED_PAGE_SIZE}"));
    for (name, text, width, height) in &sizes {
        line(format_args!(
            "*ImageableArea {name}/{text}: \"0 0 {width} {height}\""
        ));
    }
    line(format_args!("*DefaultPaperDimension: {BED_PAGE_SIZE}"));
    for (name, text, width, height) in &sizes {
        line(format_args!(
            "*PaperDimension {name}/{text}: \"{width} {height}\""
        ));
    }
    line(format_args!("*MaxMediaWidth: \"{bed_width}\""));
    line(format_args!("*MaxMediaHeight: \"{bed_height}\""));
    line(format_args!("*HWMargins: 0 0 0 0"));
    line(format_args!(
        "*CustomPageSize True: \"pop pop pop <</PageSize[5 -2 roll]/ImagingBBox null>>setpagedevice\""
    ));
    line(format_args!(
        "*ParamCustomPageSize Width: 1 points 36 {bed_width}"
    ));
    line(format_args!(
        "*ParamCustomPageSize Height: 2 points 36 {bed_height}"
    ));
    line(format_args!(
        "*ParamCustomPageSize WidthOffset: 3 points 0 0"
    ));
    line(format_args!(
        "*ParamCustomPageSize HeightOffset: 4 points 0 0"
    ));
    line(format_args!("*ParamCustomPageSize Orientation: 5 int 0 0"));
    line(format_args!(""));

    // Laser options.
    line(format_args!("*OpenGroup: Laser/Laser"));
    line(format_args!("*OpenUI *Profile/Material profile: PickOne"));
    line(format_args!("*OrderDependency: 20 AnySetup *Profile"));
    line(format_args!("*DefaultProfile: {}", set.default));
    for (id, profile) in &set.profiles {
        line(format_args!("*Profile {id}/{}: \"\"", label(&profile.name)));
    }
    line(format_args!("*CloseUI: *Profile"));
    for (order, (keyword, text, choices)) in OPTIONS.iter().enumerate() {
        line(format_args!("*OpenUI *{keyword}/{text}: PickOne"));
        line(format_args!(
            "*OrderDependency: {} AnySetup *{keyword}",
            21 + order
        ));
        line(format_args!("*Default{keyword}: {FROM_PROFILE}"));
        line(format_args!(
            "*{keyword} {FROM_PROFILE}/As in the profile: \"\""
        ));
        for (choice, choice_text) in *choices {
            line(format_args!("*{keyword} {choice}/{choice_text}: \"\""));
        }
        line(format_args!("*CloseUI: *{keyword}"));
    }
    line(format_args!("*CloseGroup: Laser"));
    line(format_args!(""));

    line(format_args!("*DefaultFont: Courier"));
    line(format_args!(
        "*Font Courier: Standard \"(1.05)\" Standard ROM"
    ));
    line(format_args!(""));

    line(format_args!(
        "*% The profiles, read by the filter. Format: see m300-profile/src/ppd.rs."
    ));
    for (id, profile) in &set.profiles {
        line(format_args!(
            "*m300Profile {id}: \"{}\"",
            encode(profile).trim_end()
        ));
        line(format_args!("*End"));
    }
    ppd
}

/// What the filter learns from a queue's PPD.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueSettings {
    /// The embedded profiles.
    pub profiles: ProfileSet,
    /// The queue's default choice for each option, by option keyword.
    pub defaults: BTreeMap<String, String>,
}

/// Reads the profiles and option defaults back from a PPD.
pub fn read(ppd: &str) -> Result<QueueSettings, ProfileError> {
    let mut profiles = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    let mut lines = ppd.lines();
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix("*m300Profile ") {
            let (id, value) = rest
                .split_once(':')
                .ok_or_else(|| ProfileError("the PPD has a damaged profile entry".into()))?;
            let id = id.trim();
            if !valid_identifier(id) {
                return Err(ProfileError(format!(
                    "the PPD has a profile with the invalid identifier {id:?}"
                )));
            }
            let mut text = value
                .trim_start()
                .strip_prefix('"')
                .unwrap_or("")
                .to_owned();
            // The value runs to the closing quote, possibly lines later.
            while !text.contains('"') {
                let next = lines
                    .next()
                    .ok_or_else(|| ProfileError(format!("the PPD's profile {id} is cut off")))?;
                text.push('\n');
                text.push_str(next);
            }
            let text = &text[..text.find('"').expect("checked above")];
            profiles.insert(id.to_owned(), decode(id, text)?);
        } else if let Some(rest) = line.strip_prefix("*Default")
            && let Some((keyword, value)) = rest.split_once(':')
        {
            defaults.insert(keyword.trim().to_owned(), value.trim().to_owned());
        }
    }
    if profiles.is_empty() {
        return Err(ProfileError(
            "the PPD contains no profiles; regenerate it with `m300 setup`".into(),
        ));
    }
    let default = match defaults.get("Profile") {
        Some(id) if profiles.contains_key(id) => id.clone(),
        _ => profiles.keys().next().expect("not empty").clone(),
    };
    Ok(QueueSettings {
        profiles: ProfileSet { profiles, default },
        defaults,
    })
}

impl QueueSettings {
    /// Works out the settings for one job: the chosen profile with the
    /// queue's defaults and then the job's own options applied.
    ///
    /// Returns the profile's identifier and the resulting settings.
    pub fn resolve(
        &self,
        job_options: &[(String, String)],
    ) -> Result<(String, Profile), ProfileError> {
        let chosen = job_options
            .iter()
            .rev()
            .find(|(name, _)| name.eq_ignore_ascii_case("Profile"))
            .map_or(self.profiles.default.as_str(), |(_, value)| value.as_str());
        let mut profile = self.profiles.profiles.get(chosen).cloned().ok_or_else(|| {
            let known: Vec<&str> = self.profiles.profiles.keys().map(String::as_str).collect();
            ProfileError(format!(
                "there is no profile {chosen:?}; the profiles are {}",
                known.join(", ")
            ))
        })?;
        for (name, value) in self
            .defaults
            .iter()
            .chain(job_options.iter().map(|(n, v)| (n, v)))
        {
            crate::options::apply(&mut profile, name, value)?;
        }
        profile.validate()?;
        Ok((chosen.to_owned(), profile))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m300_pdf::Dither;

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    #[test]
    fn profiles_survive_the_trip_through_a_ppd() {
        let mut set = ProfileSet::defaults();
        let wood = set.profiles.get_mut("wood").unwrap();
        wood.name = "Holz: 3 mm / hell".into();
        wood.dither = Dither::ErrorDiffusion;
        wood.from_bottom = true;
        wood.vector_scale = (1.0031, 0.9987);
        wood.bidirectional_offset_mils = -2;
        wood.pens[7] = PenSettings {
            mode: PenMode::EngraveAndCut,
            power: 12.5,
            speed: 0.4,
            ppi: 1000,
            passes: 3,
            colour: [1, 2, 3],
        };
        let ppd = generate(&set, "pdftom300");
        let queue = read(&ppd).unwrap();
        assert_eq!(queue.profiles, set);
        assert_eq!(queue.defaults["Profile"], "wood");
        assert_eq!(queue.defaults["EngraveDPI"], "Profile");
    }

    #[test]
    fn the_ppd_declares_the_filter_the_bed_and_the_options() {
        let ppd = generate(&ProfileSet::defaults(), "/Library/Printers/M300/pdftom300");
        for needle in [
            "*PPD-Adobe: \"4.3\"",
            "*cupsFilter2: \"application/pdf application/vnd.uls-m300 0 /Library/Printers/M300/pdftom300\"",
            "*DefaultPageSize: 12x24Rotated.Fullbleed",
            "*PageSize 12x24Rotated.Fullbleed/Bed 24 x 12 in: \"<</PageSize[1728 864]",
            "*PaperDimension 12x24Rotated.Fullbleed/Bed 24 x 12 in: \"1728 864\"",
            "*MaxMediaWidth: \"1728\"",
            "*DefaultProfile: wood",
            "*Profile wood/Wood: \"\"",
            "*Profile acrylic/Acrylic, cast and extruded: \"\"",
            "*OpenUI *EngraveDPI/Engraving resolution: PickOne",
            "*EngraveDPI 333/333 dpi: \"\"",
            "*Dither ErrorDiffusion/Error diffusion: \"\"",
            "*Mirror Profile/As in the profile: \"\"",
            "*m300Profile wood: \"name=Wood",
        ] {
            assert!(ppd.contains(needle), "the PPD lacks {needle:?}");
        }
        assert!(
            ppd.lines().all(|l| l.len() <= 255),
            "PPD lines may be 255 characters at most"
        );
    }

    #[test]
    fn the_file_version_is_numeric_also_for_pre_releases() {
        let ppd = generate(&ProfileSet::defaults(), "pdftom300");
        let version = ppd
            .lines()
            .find_map(|l| l.strip_prefix("*FileVersion: "))
            .unwrap()
            .trim_matches('"');
        assert!(
            !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.'),
            "{version}"
        );
        assert!(env!("CARGO_PKG_VERSION").starts_with(version));
    }

    #[test]
    fn names_are_written_in_ascii() {
        let mut set = ProfileSet::defaults();
        set.profiles.get_mut("wood").unwrap().name = "Holz d\u{fc}nn \u{2014} gro\u{df}".into();
        let ppd = generate(&set, "pdftom300");
        assert!(ppd.is_ascii());
        assert!(
            ppd.contains("*Profile wood/Holz duenn ? gross: \"\""),
            "{ppd}"
        );
        assert_eq!(
            read(&ppd).unwrap().profiles.profiles["wood"].name,
            "Holz duenn ? gross"
        );
        assert_eq!(from_bytes(&to_bytes(&ppd)), ppd);
    }

    #[test]
    fn every_dialog_choice_is_understood_by_the_filter() {
        let set = ProfileSet::defaults();
        let queue = read(&generate(&set, "pdftom300")).unwrap();
        for (keyword, _, choices) in OPTIONS {
            for (choice, _) in choices.iter().chain([&(FROM_PROFILE, "")]) {
                let result = queue.resolve(&[pair(keyword, choice)]);
                assert!(result.is_ok(), "{keyword}={choice}: {result:?}");
            }
        }
    }

    #[test]
    fn a_job_uses_the_queue_defaults_then_its_own_options() {
        let ppd = generate(&ProfileSet::defaults(), "pdftom300")
            .replace("*DefaultProfile: wood", "*DefaultProfile: cork")
            .replace("*DefaultEngraveDPI: Profile", "*DefaultEngraveDPI: 250")
            .replace("*DefaultMirror: Profile", "*DefaultMirror: On");
        let queue = read(&ppd).unwrap();

        let (id, profile) = queue.resolve(&[]).unwrap();
        assert_eq!(
            (id.as_str(), profile.dpi, profile.mirror),
            ("cork", 250, true)
        );

        let job = [
            pair("Profile", "leather"),
            pair("EngraveDPI", "1000"),
            pair("copies", "2"),
            pair("pen-red-power", "55"),
        ];
        let (id, profile) = queue.resolve(&job).unwrap();
        assert_eq!(
            (id.as_str(), profile.dpi, profile.mirror),
            ("leather", 1000, true)
        );
        assert_eq!(profile.pens[1].power, 55.0);
        assert_eq!(profile.name, "Leather");
    }

    #[test]
    fn problems_are_reported_in_plain_words() {
        let queue = read(&generate(&ProfileSet::defaults(), "pdftom300")).unwrap();
        let unknown = queue
            .resolve(&[pair("Profile", "granite")])
            .unwrap_err()
            .to_string();
        assert!(
            unknown.contains("no profile \"granite\"") && unknown.contains("wood"),
            "{unknown}"
        );
        let invalid = queue
            .resolve(&[pair("pen-red-power", "400")])
            .unwrap_err()
            .to_string();
        assert!(invalid.contains("pen red: power is 400"), "{invalid}");

        assert!(
            read("*PPD-Adobe: \"4.3\"\n")
                .unwrap_err()
                .to_string()
                .contains("no profiles")
        );
        assert!(
            read("*m300Profile wood: \"name=Wood\n")
                .unwrap_err()
                .to_string()
                .contains("cut off")
        );
        assert!(
            read("*m300Profile wood: \"name=Wood\"\n*End\n")
                .unwrap_err()
                .to_string()
                .contains("eight pens")
        );
        assert!(
            read("*m300Profile Wood!: \"\"\n")
                .unwrap_err()
                .to_string()
                .contains("invalid identifier")
        );
        let ppd = generate(&ProfileSet::defaults(), "pdftom300")
            .replace("1 engrave 100 33 500", "1 engrave 100 33 5");
        assert!(read(&ppd).unwrap_err().to_string().contains("ppi is 5"));
        let ppd = generate(&ProfileSet::defaults(), "pdftom300")
            .replace("1 engrave 100 33 500 1 000000", "1 engrave lots");
        assert!(read(&ppd).unwrap_err().to_string().contains("damaged"));
    }
}
