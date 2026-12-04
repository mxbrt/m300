//! Parses an M-300 job stream back into commands.
//!
//! Works on our own output and on captures from the Windows driver. The
//! simulator and the tests are built on it.

use std::fmt;

use crate::protocol::Direction;
use crate::rle::{self, RleError};

/// One element of a job stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// A run of zero bytes.
    Padding {
        /// Number of bytes.
        length: usize,
    },
    /// `ESC j`: a comment.
    Comment(String),
    /// `ESC t`: the job name with its counter.
    JobName(String),
    /// `ESC l`: one engraved line.
    Scanline(Scanline),
    /// Any other escape command with its numeric arguments.
    Escape {
        /// The letter after `ESC`.
        letter: char,
        /// What the command does.
        name: &'static str,
        /// Its arguments.
        arguments: Vec<u16>,
    },
    /// An HPGL instruction such as `PU`, `PA` or `IN`.
    Hpgl {
        /// The two-letter mnemonic.
        name: String,
        /// Its numeric arguments; coordinates alternate x, y.
        numbers: Vec<i32>,
    },
    /// The HPGL label terminator definition `DT`.
    LabelTerminator(char),
    /// Coordinates that continue the preceding `PD`.
    Coordinates(Vec<i32>),
}

/// One engraved line as found in the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanline {
    /// Start position in mils.
    pub x: u16,
    /// Vertical position in mils, measured from the bottom of the bed.
    pub y: u16,
    /// Travel direction.
    pub direction: Direction,
    /// Whether the data was compressed in the stream.
    pub compressed: bool,
    /// Packed pixels in travel order, uncompressed.
    pub data: Vec<u8>,
}

/// A command with its position in the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// Byte offset of the command.
    pub offset: usize,
    /// The command.
    pub command: Command,
}

/// Why a job stream could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The stream ends in the middle of a command.
    Truncated {
        /// Offset of the command.
        offset: usize,
    },
    /// An escape command this decoder does not know.
    UnknownEscape {
        /// Offset of the command.
        offset: usize,
        /// The byte after `ESC`.
        byte: u8,
    },
    /// A scanline whose direction byte is not E or W.
    BadDirection {
        /// Offset of the command.
        offset: usize,
        /// The direction byte.
        byte: u8,
    },
    /// A scanline whose compressed data is malformed.
    BadCompression {
        /// Offset of the command.
        offset: usize,
        /// What is wrong with it.
        error: RleError,
    },
    /// A compressed scanline that expands to a different length than declared.
    LengthMismatch {
        /// Offset of the command.
        offset: usize,
        /// Length in the header.
        declared: usize,
        /// Length after expanding.
        actual: usize,
    },
    /// Text that is not valid HPGL.
    BadHpgl {
        /// Offset of the text.
        offset: usize,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Truncated { offset } => {
                write!(f, "the command at byte {offset:#x} is cut off")
            }
            DecodeError::UnknownEscape { offset, byte } => {
                write!(
                    f,
                    "unknown command ESC {:?} at byte {offset:#x}",
                    char::from(*byte)
                )
            }
            DecodeError::BadDirection { offset, byte } => {
                write!(
                    f,
                    "scanline at byte {offset:#x} has direction byte {byte:#04x}"
                )
            }
            DecodeError::BadCompression { offset, error } => {
                write!(f, "scanline at byte {offset:#x}: {error}")
            }
            DecodeError::LengthMismatch {
                offset,
                declared,
                actual,
            } => write!(
                f,
                "scanline at byte {offset:#x} expands to {actual} bytes, header says {declared}"
            ),
            DecodeError::BadHpgl { offset } => write!(f, "unexpected text at byte {offset:#x}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Argument layout of the fixed-size escape commands: name and byte widths.
fn fixed_escape(letter: u8) -> Option<(&'static str, &'static [usize])> {
    Some(match letter {
        b'Z' => ("reset", &[]),
        b'U' => ("vector_mode", &[]),
        b'e' => ("end_job", &[]),
        b'x' => ("machine_id", &[1]),
        b'r' => ("raster_step", &[1]),
        b's' => ("ppi", &[1]),
        b'a' => ("air_assist", &[1]),
        b'Y' => ("unknown_Y", &[1]),
        b'b' => ("page_begin", &[2]),
        b'v' => ("speed", &[2]),
        b'p' => ("power", &[2]),
        b'd' => ("deflection", &[2]),
        b'^' => ("unknown_caret", &[2]),
        b'R' => ("image_density", &[2]),
        b'z' => ("z_pos", &[2]),
        b'#' => ("laser_calib", &[1, 1]),
        b'&' => ("head_offset", &[1, 1]),
        _ => return None,
    })
}

fn read_u16(data: &[u8], at: usize, offset: usize) -> Result<u16, DecodeError> {
    match data.get(at..at + 2) {
        Some(b) => Ok(u16::from_be_bytes([b[0], b[1]])),
        None => Err(DecodeError::Truncated { offset }),
    }
}

/// Parses a whole job stream.
pub fn parse(data: &[u8]) -> Result<Vec<Located>, DecodeError> {
    let mut out = Vec::new();
    let n = data.len();
    let mut i = 0;
    while i < n {
        let offset = i;
        match data[i] {
            0 => {
                while i < n && data[i] == 0 {
                    i += 1;
                }
                let command = Command::Padding { length: i - offset };
                out.push(Located { offset, command });
            }
            0x1B => {
                let letter = *data.get(i + 1).ok_or(DecodeError::Truncated { offset })?;
                i += 2;
                let command = match letter {
                    b'j' => {
                        let length = usize::from(read_u16(data, i, offset)?);
                        let body = data
                            .get(i + 2..i + 2 + length)
                            .ok_or(DecodeError::Truncated { offset })?;
                        i += 2 + length;
                        let text: String = body.iter().map(|&b| char::from(b)).collect();
                        Command::Comment(
                            text.trim_matches(|c| matches!(c, '\r' | '\n' | '<' | '>'))
                                .to_owned(),
                        )
                    }
                    b't' => {
                        let length = data[i..]
                            .iter()
                            .position(|&b| b == b'~')
                            .ok_or(DecodeError::Truncated { offset })?;
                        let name = data[i..i + length].iter().map(|&b| char::from(b)).collect();
                        i += length + 1;
                        Command::JobName(name)
                    }
                    b'l' => {
                        let length = usize::from(read_u16(data, i, offset)?);
                        let body = data
                            .get(i + 2..i + 2 + length)
                            .ok_or(DecodeError::Truncated { offset })?;
                        i += 2 + length;
                        Command::Scanline(parse_scanline(body, offset)?)
                    }
                    _ => {
                        let (name, widths) =
                            fixed_escape(letter).ok_or(DecodeError::UnknownEscape {
                                offset,
                                byte: letter,
                            })?;
                        let mut arguments = Vec::with_capacity(widths.len());
                        for &width in widths {
                            if width == 1 {
                                let byte = data.get(i).ok_or(DecodeError::Truncated { offset })?;
                                arguments.push(u16::from(*byte));
                            } else {
                                arguments.push(read_u16(data, i, offset)?);
                            }
                            i += width;
                        }
                        Command::Escape {
                            letter: char::from(letter),
                            name,
                            arguments,
                        }
                    }
                };
                out.push(Located { offset, command });
            }
            _ => {
                while i < n && data[i] != 0x1B && data[i] != 0 {
                    i += 1;
                }
                parse_hpgl(&data[offset..i], offset, &mut out)?;
            }
        }
    }
    Ok(out)
}

fn parse_scanline(body: &[u8], offset: usize) -> Result<Scanline, DecodeError> {
    if body.len() < 6 {
        return Err(DecodeError::Truncated { offset });
    }
    let x = u16::from_be_bytes([body[0], body[1]]);
    let y = u16::from_be_bytes([body[2], body[3]]);
    let direction_byte = body[5];
    let compressed = direction_byte & 0x20 != 0;
    let direction = match direction_byte & !0x20 {
        b'E' => Direction::East,
        b'W' => Direction::West,
        _ => {
            return Err(DecodeError::BadDirection {
                offset,
                byte: direction_byte,
            });
        }
    };
    let data = if compressed {
        let declared = usize::from(read_u16(body, 6, offset)?);
        let raw = rle::decompress(&body[8..])
            .map_err(|error| DecodeError::BadCompression { offset, error })?;
        if raw.len() != declared {
            return Err(DecodeError::LengthMismatch {
                offset,
                declared,
                actual: raw.len(),
            });
        }
        raw
    } else {
        body[6..].to_vec()
    };
    Ok(Scanline {
        x,
        y,
        direction,
        compressed,
        data,
    })
}

/// Reads a run of numbers separated by commas or spaces, starting at `i`.
/// Returns the numbers and the index after them.
fn read_numbers(text: &[u8], mut i: usize) -> (Vec<i32>, usize) {
    let starts_number = |b: u8| b.is_ascii_digit() || b == b'-';
    let start = i;
    while i < text.len() && (starts_number(text[i]) || text[i] == b',' || text[i] == b' ') {
        // A space only continues the run when a number follows it.
        if text[i] == b' ' && !text.get(i + 1).is_some_and(|&b| starts_number(b)) {
            break;
        }
        i += 1;
    }
    let numbers = text[start..i]
        .split(|&b| b == b',' || b == b' ')
        .filter_map(|part| std::str::from_utf8(part).ok()?.parse().ok())
        .collect();
    (numbers, i)
}

fn parse_hpgl(text: &[u8], base: usize, out: &mut Vec<Located>) -> Result<(), DecodeError> {
    let mut i = 0;
    while i < text.len() {
        let byte = text[i];
        if matches!(byte, b' ' | b';' | b'\r' | b'\n') {
            i += 1;
        } else if byte.is_ascii_alphabetic() && text.get(i + 1).is_some_and(u8::is_ascii_alphabetic)
        {
            let offset = base + i;
            let name: String = text[i..i + 2].iter().map(|&b| char::from(b)).collect();
            i += 2;
            if name == "DT" {
                let terminator = *text.get(i).ok_or(DecodeError::Truncated { offset })?;
                i += 1;
                let command = Command::LabelTerminator(char::from(terminator));
                out.push(Located { offset, command });
                continue;
            }
            let (numbers, end) = read_numbers(text, i);
            i = end;
            out.push(Located {
                offset,
                command: Command::Hpgl { name, numbers },
            });
        } else if byte.is_ascii_digit() || byte == b'-' {
            let offset = base + i;
            let (numbers, end) = read_numbers(text, i);
            if end == i {
                return Err(DecodeError::BadHpgl { offset });
            }
            i = end;
            out.push(Located {
                offset,
                command: Command::Coordinates(numbers),
            });
        } else {
            return Err(DecodeError::BadHpgl { offset: base + i });
        }
    }
    Ok(())
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Command::Padding { length } => write!(f, "padding  bytes={length}"),
            Command::Comment(text) => write!(f, "ESC j    comment={text}"),
            Command::JobName(name) => write!(f, "ESC t    job_name={name}"),
            Command::Scanline(line) => write!(
                f,
                "ESC l    x={} y={} dir={} compressed={} bytes={} dots={}",
                line.x,
                line.y,
                char::from(line.direction.letter()),
                line.compressed,
                line.data.len(),
                line.data.iter().map(|b| b.count_ones()).sum::<u32>()
            ),
            Command::Escape {
                letter,
                name,
                arguments,
            } => {
                write!(f, "ESC {letter}    {name}")?;
                for argument in arguments {
                    write!(f, " {argument}")?;
                }
                Ok(())
            }
            Command::Hpgl { name, numbers } => {
                write!(f, "{name:<8}")?;
                write_numbers(f, numbers)
            }
            Command::LabelTerminator(c) => write!(f, "DT       terminator={c}"),
            Command::Coordinates(numbers) => {
                write!(f, "coords  ")?;
                write_numbers(f, numbers)
            }
        }
    }
}

fn write_numbers(f: &mut fmt::Formatter<'_>, numbers: &[i32]) -> fmt::Result {
    for (i, number) in numbers.iter().enumerate() {
        write!(f, "{}{number}", if i % 2 == 0 { " " } else { "," })?;
    }
    Ok(())
}

impl fmt::Display for Located {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x}  {}", self.offset, self.command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(data: &[u8]) -> Vec<Command> {
        parse(data)
            .unwrap()
            .into_iter()
            .map(|l| l.command)
            .collect()
    }

    #[test]
    fn hpgl_paths_split_into_move_and_coordinates() {
        let got = commands(b"PUPA10,20PD30,40 50,-60PU;\r\n");
        assert_eq!(
            got,
            vec![
                Command::Hpgl {
                    name: "PU".into(),
                    numbers: vec![]
                },
                Command::Hpgl {
                    name: "PA".into(),
                    numbers: vec![10, 20]
                },
                Command::Hpgl {
                    name: "PD".into(),
                    numbers: vec![30, 40, 50, -60]
                },
                Command::Hpgl {
                    name: "PU".into(),
                    numbers: vec![]
                },
            ]
        );
    }

    #[test]
    fn errors_name_the_offset() {
        assert_eq!(parse(b"\x1b"), Err(DecodeError::Truncated { offset: 0 }));
        assert_eq!(
            parse(b"PU\x1b?"),
            Err(DecodeError::UnknownEscape {
                offset: 2,
                byte: b'?'
            })
        );
        assert_eq!(
            parse(b"\x1bv\x01"),
            Err(DecodeError::Truncated { offset: 0 })
        );
        assert_eq!(parse(b"PU*"), Err(DecodeError::BadHpgl { offset: 2 }));
        assert_eq!(
            parse(b"\x1bl\x00\x06\x00\x01\x00\x02\x00X"),
            Err(DecodeError::BadDirection {
                offset: 0,
                byte: b'X'
            })
        );
    }

    #[test]
    fn listing_is_readable() {
        let listing: Vec<String> = parse(b"\x1bv\x13\x88PA1,2")
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            listing,
            ["00000000  ESC v    speed 5000", "00000004  PA       1,2"]
        );
    }
}
