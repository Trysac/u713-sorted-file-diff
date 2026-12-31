#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

/// Command-line interface for `sorted-file-diff`.
pub mod cli;
mod config;
mod differ;
mod error;
mod sort_file;

pub use config::{DiffConfig, Duplicates, Format, KeyOrder, KeySpec};
pub use differ::{Change, Differ, Row, Summary};
pub use error::{DiffError, Side};
pub use sort_file::sort_file;
