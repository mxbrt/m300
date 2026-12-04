//! Job format, planner and simulator for the Universal Laser Systems M-300.
//!
//! The byte-level format is described in `docs/protocol.md`.

/// Width of the M-300 work area in mils (1/1000 inch): 24 in.
pub const BED_WIDTH_MILS: u32 = 24_000;

/// Height of the M-300 work area in mils (1/1000 inch): 12 in.
pub const BED_HEIGHT_MILS: u32 = 12_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bed_is_24_by_12_inches() {
        assert_eq!(BED_WIDTH_MILS, 24 * 1000);
        assert_eq!(BED_HEIGHT_MILS, 12 * 1000);
    }
}
