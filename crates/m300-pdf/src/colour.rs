//! Maps colours to pens and shades to dots, following the vendor driver's
//! rules: a colour is handled by the pen colour it resembles most, and a
//! lighter shade of it is engraved as a pattern of dots.

/// An RGB colour.
pub type Rgb = [u8; 3];

/// The eight pen colours of the vendor driver, in pen order: black, red,
/// green, yellow, blue, magenta, cyan, orange.
pub const PEN_COLOURS: [Rgb; 8] = [
    [0, 0, 0],
    [255, 0, 0],
    [0, 255, 0],
    [255, 255, 0],
    [0, 0, 255],
    [255, 0, 255],
    [0, 255, 255],
    [255, 102, 0],
];

/// How shades between a pen colour and white become dots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dither {
    /// A regular dot pattern. Coarse but even; good for most materials.
    #[default]
    Halftone,
    /// Scattered dots that follow the image more closely; good for photos.
    ErrorDiffusion,
    /// No pattern: shades darker than half become solid, the rest nothing.
    Threshold,
}

/// How much of a pen's "ink" a colour contains: the amount removed from white.
fn ink(rgb: Rgb) -> [f64; 3] {
    [
        255.0 - f64::from(rgb[0]),
        255.0 - f64::from(rgb[1]),
        255.0 - f64::from(rgb[2]),
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The pen colours a job uses.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    colours: [Rgb; 8],
}

impl Default for Palette {
    fn default() -> Self {
        Palette {
            colours: PEN_COLOURS,
        }
    }
}

impl Palette {
    /// Creates a palette from the colours of pens 1 to 8.
    pub fn new(colours: [Rgb; 8]) -> Self {
        Palette { colours }
    }

    /// Finds the pen for a colour.
    ///
    /// Returns the pen index (0 for pen 1) and the shade: 1.0 for the pen
    /// colour itself, less for lighter shades of it. White has no pen.
    ///
    /// A colour that is not a pen colour goes to the pen whose colour has the
    /// most similar hue, so every grey goes to black and pink goes to red.
    pub fn pen_for(&self, rgb: Rgb) -> Option<(usize, f64)> {
        if rgb == [255, 255, 255] {
            return None;
        }
        if let Some(index) = self.colours.iter().position(|&c| c == rgb) {
            return Some((index, 1.0));
        }
        let colour_ink = ink(rgb);
        let length = dot(colour_ink, colour_ink).sqrt();
        let mut best: Option<(usize, f64, f64)> = None;
        for (index, &pen) in self.colours.iter().enumerate() {
            let pen_ink = ink(pen);
            let pen_length_squared = dot(pen_ink, pen_ink);
            if pen_length_squared == 0.0 {
                continue; // a white pen can never be matched
            }
            let along = dot(colour_ink, pen_ink);
            let similarity = along / (length * pen_length_squared.sqrt());
            if best.is_none_or(|(_, s, _)| similarity > s + 1e-12) {
                best = Some((
                    index,
                    similarity,
                    (along / pen_length_squared).clamp(0.0, 1.0),
                ));
            }
        }
        best.map(|(index, _, shade)| (index, shade))
    }

    /// Darkness of a colour for engraving everything with one pen: 0.0 for
    /// white, 1.0 for black.
    pub fn darkness(rgb: Rgb) -> f64 {
        let luminance =
            0.299 * f64::from(rgb[0]) + 0.587 * f64::from(rgb[1]) + 0.114 * f64::from(rgb[2]);
        1.0 - luminance / 255.0
    }
}

/// An 8 x 8 ordered-dither matrix with values 0..64.
const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Turns the shades of one pen into dots, row by row from the top.
#[derive(Debug, Clone)]
pub struct Ditherer {
    mode: Dither,
    /// Error carried into the current row and the next (error diffusion only).
    current: Vec<f32>,
    next: Vec<f32>,
}

impl Ditherer {
    /// Creates a ditherer for rows of `width` pixels.
    pub fn new(mode: Dither, width: usize) -> Self {
        let size = if mode == Dither::ErrorDiffusion {
            width + 2
        } else {
            0
        };
        Ditherer {
            mode,
            current: vec![0.0; size],
            next: vec![0.0; size],
        }
    }

    /// Decides whether the pixel at `(x, y)` with this shade becomes a dot.
    /// Within a row, pixels must be visited from left to right.
    pub fn dot(&mut self, x: usize, y: usize, shade: f64) -> bool {
        match self.mode {
            Dither::Threshold => shade >= 0.5,
            Dither::Halftone => shade * 64.0 > f64::from(BAYER[y & 7][x & 7]) + 0.5,
            Dither::ErrorDiffusion => {
                // Buffers are offset by one so x - 1 never underflows.
                let i = x + 1;
                let value = shade as f32 + self.current[i];
                let dot = value >= 0.5;
                let error = value - if dot { 1.0 } else { 0.0 };
                self.current[i + 1] += error * 7.0 / 16.0;
                self.next[i - 1] += error * 3.0 / 16.0;
                self.next[i] += error * 5.0 / 16.0;
                self.next[i + 1] += error / 16.0;
                dot
            }
        }
    }

    /// Finishes a row. Call once after every row, also empty ones.
    pub fn end_row(&mut self) {
        if self.mode == Dither::ErrorDiffusion {
            std::mem::swap(&mut self.current, &mut self.next);
            self.next.fill(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pen_colours_map_to_their_own_pen_at_full_shade() {
        let palette = Palette::default();
        for (index, &colour) in PEN_COLOURS.iter().enumerate() {
            assert_eq!(palette.pen_for(colour), Some((index, 1.0)));
        }
    }

    #[test]
    fn white_has_no_pen() {
        assert_eq!(Palette::default().pen_for([255, 255, 255]), None);
    }

    #[test]
    fn greys_go_to_black_in_proportion() {
        let palette = Palette::default();
        for grey in [1u8, 64, 128, 200, 254] {
            let (pen, shade) = palette.pen_for([grey; 3]).unwrap();
            assert_eq!(pen, 0, "grey {grey}");
            assert!(
                (shade - (1.0 - f64::from(grey) / 255.0)).abs() < 1e-9,
                "grey {grey}"
            );
        }
    }

    #[test]
    fn tints_go_to_the_pen_of_their_hue() {
        let palette = Palette::default();
        let cases: [(Rgb, usize); 6] = [
            ([255, 192, 203], 1), // pink -> red
            ([255, 128, 128], 1), // light red -> red
            ([128, 255, 128], 2), // light green -> green
            ([128, 128, 255], 4), // light blue -> blue
            ([255, 255, 128], 3), // light yellow -> yellow
            ([255, 178, 127], 7), // light orange -> orange
        ];
        for (colour, pen) in cases {
            let (got, shade) = palette.pen_for(colour).unwrap();
            assert_eq!(got, pen, "{colour:?}");
            assert!(shade > 0.0 && shade < 1.0, "{colour:?} shade {shade}");
        }
        let (_, half_red) = palette.pen_for([255, 128, 128]).unwrap();
        assert!((half_red - 127.0 / 255.0).abs() < 1e-9);
    }

    #[test]
    fn almost_pen_colours_keep_their_pen() {
        let palette = Palette::default();
        assert_eq!(palette.pen_for([254, 1, 1]).unwrap().0, 1);
        assert_eq!(palette.pen_for([2, 2, 250]).unwrap().0, 4);
        assert_eq!(palette.pen_for([10, 10, 10]).unwrap().0, 0);
    }

    #[test]
    fn darkness_runs_from_white_to_black() {
        assert_eq!(Palette::darkness([255, 255, 255]), 0.0);
        assert_eq!(Palette::darkness([0, 0, 0]), 1.0);
        assert!(Palette::darkness([255, 0, 0]) > Palette::darkness([255, 255, 0]));
    }

    /// Fraction of dots a ditherer makes for a flat area of one shade.
    fn coverage(mode: Dither, shade: f64) -> f64 {
        let (width, height) = (64, 64);
        let mut ditherer = Ditherer::new(mode, width);
        let mut dots = 0;
        for y in 0..height {
            for x in 0..width {
                dots += usize::from(ditherer.dot(x, y, shade));
            }
            ditherer.end_row();
        }
        dots as f64 / (width * height) as f64
    }

    #[test]
    fn dithered_coverage_follows_the_shade() {
        for mode in [Dither::Halftone, Dither::ErrorDiffusion] {
            for shade in [0.1, 0.25, 0.5, 0.75, 0.9] {
                let got = coverage(mode, shade);
                assert!((got - shade).abs() < 0.03, "{mode:?} shade {shade}: {got}");
            }
        }
    }

    #[test]
    fn solid_stays_solid_and_white_stays_empty() {
        for mode in [Dither::Halftone, Dither::ErrorDiffusion, Dither::Threshold] {
            assert_eq!(coverage(mode, 1.0), 1.0, "{mode:?}");
            assert_eq!(coverage(mode, 0.0), 0.0, "{mode:?}");
        }
    }

    #[test]
    fn threshold_splits_at_half() {
        assert_eq!(coverage(Dither::Threshold, 0.49), 0.0);
        assert_eq!(coverage(Dither::Threshold, 0.5), 1.0);
    }
}
