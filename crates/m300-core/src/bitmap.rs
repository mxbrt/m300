//! A one-bit-per-pixel image: the dots the laser fires for one pen.

/// A rectangular grid of dots, stored one bit per pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: usize,
    height: usize,
    stride: usize,
    data: Vec<u8>,
}

impl Bitmap {
    /// Creates an empty bitmap.
    pub fn new(width: usize, height: usize) -> Self {
        let stride = width.div_ceil(8);
        Bitmap {
            width,
            height,
            stride,
            data: vec![0; stride * height],
        }
    }

    /// Builds a bitmap from rows of packed bits (most significant bit first).
    /// Rows shorter than the width are padded with empty pixels.
    pub fn from_packed_rows(width: usize, rows: &[Vec<u8>]) -> Self {
        let mut bitmap = Bitmap::new(width, rows.len());
        for (y, row) in rows.iter().enumerate() {
            let n = row.len().min(bitmap.stride);
            bitmap.data[y * bitmap.stride..y * bitmap.stride + n].copy_from_slice(&row[..n]);
        }
        bitmap.clear_padding();
        bitmap
    }

    /// Clears the unused bits at the end of every row.
    fn clear_padding(&mut self) {
        let used = self.width % 8;
        if used == 0 || self.stride == 0 {
            return;
        }
        let mask = 0xFFu8 << (8 - used);
        for y in 0..self.height {
            self.data[y * self.stride + self.stride - 1] &= mask;
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Whether the pixel is a dot. Pixels outside the bitmap are empty.
    pub fn get(&self, x: usize, y: usize) -> bool {
        x < self.width
            && y < self.height
            && self.data[y * self.stride + (x >> 3)] & (0x80 >> (x & 7)) != 0
    }

    /// Sets or clears a pixel. Pixels outside the bitmap are ignored.
    pub fn set(&mut self, x: usize, y: usize, dot: bool) {
        if x >= self.width || y >= self.height {
            return;
        }
        let byte = &mut self.data[y * self.stride + (x >> 3)];
        if dot {
            *byte |= 0x80 >> (x & 7);
        } else {
            *byte &= !(0x80 >> (x & 7));
        }
    }

    /// Columns of the first and last dot in a row, or `None` if it is empty.
    pub fn row_span(&self, y: usize) -> Option<(usize, usize)> {
        if y >= self.height {
            return None;
        }
        let row = &self.data[y * self.stride..(y + 1) * self.stride];
        let first_byte = row.iter().position(|&b| b != 0)?;
        let last_byte = row.iter().rposition(|&b| b != 0)?;
        let first = first_byte * 8 + row[first_byte].leading_zeros() as usize;
        let last = last_byte * 8 + 7 - row[last_byte].trailing_zeros() as usize;
        Some((first, last))
    }

    /// Copies the rectangle from `(left, top)` to `(right, bottom)`, inclusive.
    pub fn crop(&self, left: usize, top: usize, right: usize, bottom: usize) -> Bitmap {
        let mut out = Bitmap::new(right + 1 - left, bottom + 1 - top);
        for y in top..=bottom {
            if let Some((first, last)) = self.row_span(y) {
                for x in first.max(left)..=last.min(right) {
                    if self.get(x, y) {
                        out.set(x - left, y - top, true);
                    }
                }
            }
        }
        out
    }

    /// Whether the bitmap has no dots at all.
    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|&b| b == 0)
    }

    /// Number of dots.
    pub fn count_dots(&self) -> usize {
        self.data.iter().map(|b| b.count_ones() as usize).sum()
    }

    /// Smallest rectangle holding all dots: `(left, top, right, bottom)`,
    /// inclusive, or `None` if the bitmap is empty.
    pub fn bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let mut bounds: Option<(usize, usize, usize, usize)> = None;
        for y in 0..self.height {
            if let Some((first, last)) = self.row_span(y) {
                bounds = Some(match bounds {
                    None => (first, y, last, y),
                    Some((l, t, r, _)) => (l.min(first), t, r.max(last), y),
                });
            }
        }
        bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_and_spans() {
        let mut b = Bitmap::new(20, 3);
        assert!(b.is_empty());
        assert_eq!(b.row_span(1), None);
        b.set(3, 1, true);
        b.set(17, 1, true);
        b.set(9, 2, true);
        b.set(99, 1, true); // ignored
        assert!(b.get(3, 1) && b.get(17, 1) && !b.get(4, 1) && !b.get(99, 1));
        assert_eq!(b.row_span(1), Some((3, 17)));
        assert_eq!(b.bounds(), Some((3, 1, 17, 2)));
        assert_eq!(b.count_dots(), 3);
        b.set(3, 1, false);
        assert_eq!(b.row_span(1), Some((17, 17)));
    }

    #[test]
    fn crop_keeps_only_the_rectangle() {
        let mut b = Bitmap::new(20, 5);
        b.set(2, 1, true);
        b.set(10, 2, true);
        b.set(19, 4, true);
        let c = b.crop(2, 1, 10, 2);
        assert_eq!((c.width(), c.height(), c.count_dots()), (9, 2, 2));
        assert!(c.get(0, 0) && c.get(8, 1));
    }

    #[test]
    fn packed_rows_ignore_padding_bits() {
        let b = Bitmap::from_packed_rows(4, &[vec![0xFF], vec![]]);
        assert_eq!(b.row_span(0), Some((0, 3)));
        assert_eq!(b.count_dots(), 4);
        assert_eq!(b.height(), 2);
    }
}
