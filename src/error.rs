use std::fmt;
use std::io;

/// The side of a diff operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Left input.
    Left,
    /// Right input.
    Right,
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Side::Left => write!(f, "left"),
            Side::Right => write!(f, "right"),
        }
    }
}

/// Errors that can occur while comparing sorted files.
#[derive(Debug)]
pub enum DiffError {
    /// An I/O error occurred.
    Io(io::Error),
    /// Input is not sorted.
    NotSorted {
        /// Which side is unsorted.
        side: Side,
        /// The line number where the unsorted row was found.
        line: u64,
    },
    /// A duplicate key was encountered when duplicates are disallowed.
    DuplicateKey {
        /// Which side has the duplicate.
        side: Side,
        /// The line number of the duplicate.
        line: u64,
    },
    /// Parsing failed (e.g., invalid CSV or JSON).
    Parse(String),
}

impl fmt::Display for DiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiffError::Io(err) => write!(f, "I/O error: {err}"),
            DiffError::NotSorted { side, line } => {
                write!(f, "{side} side is not sorted at line {line}")
            }
            DiffError::DuplicateKey { side, line } => {
                write!(f, "duplicate key on {side} side at line {line}")
            }
            DiffError::Parse(msg) => write!(f, "parse error: {msg}"),
        }
    }
}

impl std::error::Error for DiffError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DiffError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for DiffError {
    fn from(err: io::Error) -> Self {
        DiffError::Io(err)
    }
}
