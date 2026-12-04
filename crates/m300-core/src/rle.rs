//! Run-length encoding of raster scanlines (`ESC l` with a lowercase direction).
//!
//! ```text
//! 0x03..=0x7F  v        repeat byte v, n times
//! 0x81..=0xFF  b1..bn   copy n = control - 0x80 literal bytes
//! ```
//!
//! [`compress`] reproduces the vendor driver's output byte for byte, including
//! where it splits long runs and literals.

const MAX_CHUNK: usize = 0x7F;

/// A malformed compressed stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RleError {
    /// A literal block claims more bytes than the input has left.
    LiteralOverrun {
        /// Offset of the control byte.
        offset: usize,
    },
    /// A run control byte is the last byte of the input.
    MissingRunValue {
        /// Offset of the control byte.
        offset: usize,
    },
}

impl std::fmt::Display for RleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RleError::LiteralOverrun { offset } => {
                write!(f, "literal block at byte {offset} runs past the end")
            }
            RleError::MissingRunValue { offset } => {
                write!(f, "run at byte {offset} has no value byte")
            }
        }
    }
}

impl std::error::Error for RleError {}

fn emit_literal(out: &mut Vec<u8>, data: &[u8]) {
    let mut size = data.len();
    if size == 0 {
        return;
    }
    let mut pos = 0;
    if size > MAX_CHUNK {
        let chunks = (size - 0x80) / MAX_CHUNK + 1;
        for _ in 0..chunks {
            out.push(0x80 + MAX_CHUNK as u8);
            out.extend_from_slice(&data[pos..pos + MAX_CHUNK]);
            pos += MAX_CHUNK;
        }
        size -= chunks * MAX_CHUNK;
    }
    out.push(0x80 + size as u8);
    out.extend_from_slice(&data[pos..pos + size]);
}

/// Compresses one packed scanline exactly like the vendor driver.
pub fn compress(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    let mut out = Vec::new();
    if n == 0 {
        return out;
    }

    let mut literal_start = 0;
    let mut i = 0;
    loop {
        let mut j = i + 1;
        while j < n && src[j] == src[i] {
            j += 1;
        }
        let mut run = j - i;
        if run > 2 {
            emit_literal(&mut out, &src[literal_start..i]);
            if run > MAX_CHUNK {
                let chunks = (run - 0x80) / MAX_CHUNK + 1;
                for _ in 0..chunks {
                    out.push(MAX_CHUNK as u8);
                    out.push(src[i]);
                }
                run -= chunks * MAX_CHUNK;
            }
            if run < 3 {
                // The leftover 1-2 bytes are scanned again as ordinary data.
                j -= run;
            } else {
                out.push(run as u8);
                out.push(src[i]);
            }
            literal_start = j;
        }
        i = j;
        if i >= n {
            break;
        }
    }

    emit_literal(&mut out, &src[literal_start..n]);
    out
}

/// Expands a compressed scanline. Accepts any well-formed stream.
pub fn decompress(data: &[u8]) -> Result<Vec<u8>, RleError> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let offset = i;
        let control = data[i];
        i += 1;
        if control & 0x80 != 0 {
            let count = usize::from(control - 0x80);
            let block = data
                .get(i..i + count)
                .ok_or(RleError::LiteralOverrun { offset })?;
            out.extend_from_slice(block);
            i += count;
        } else {
            let value = *data.get(i).ok_or(RleError::MissingRunValue { offset })?;
            out.extend(std::iter::repeat_n(value, usize::from(control)));
            i += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_gives_empty_output() {
        assert!(compress(&[]).is_empty());
        assert_eq!(decompress(&[]), Ok(vec![]));
    }

    #[test]
    fn short_runs_stay_literal() {
        assert_eq!(compress(&[7, 7]), vec![0x82, 7, 7]);
        assert_eq!(compress(&[7, 7, 7]), vec![3, 7]);
    }

    #[test]
    fn malformed_streams_are_rejected() {
        assert_eq!(
            decompress(&[0x83, 1]),
            Err(RleError::LiteralOverrun { offset: 0 })
        );
        assert_eq!(
            decompress(&[5]),
            Err(RleError::MissingRunValue { offset: 0 })
        );
    }
}
