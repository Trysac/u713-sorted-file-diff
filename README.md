# sorted-file-diff

Compares two sorted CSV or JSON Lines files by key using a streaming merge over the two sorted inputs. It reports added, removed and changed rows as `Change` values and returns a `Summary` with exact added, removed, changed and matched counts plus `peak_buffered_rows`. Rows are buffered only within a duplicate-key group; with unique keys the merge holds at most one row per side.

## Installation

This crate is not yet published. Install from the repository:

```bash
cargo install --git https://github.com/Trysac/u713-sorted-file-diff
```

## Usage

### Library

```rust
use std::io::Cursor;
use sorted_file_diff::{Change, DiffConfig, Differ};
let config = DiffConfig::csv().key("id");
let mut changes = Vec::new();
let summary = Differ::new(config).compare(
    Cursor::new("id,name\n1,Alice\n2,Bob\n"),
    Cursor::new("id,name\n1,Alicia\n3,Carol\n"),
    |change: Change| { changes.push(change); Ok(()) },
).unwrap();
assert_eq!((summary.added, summary.removed, summary.changed), (1, 1, 1));
```

### Command line

```bash
sorted-file-diff a.csv b.csv --key id --format text|jsonl
```

Exit codes: 0 (no differences), 1 (differences), 2 (error). If the reader of the output closes it early (`| head`), the command stops quietly with 1.

### External sort

```rust
use sorted_file_diff::sort_file;
let input = std::io::Cursor::new("3\n1\n2\n");
let mut output = Vec::new();
sort_file(input, &mut output, 1024 * 1024).unwrap();
assert_eq!(output, b"1\n2\n3\n");
```

## Public API

- `DiffConfig::csv()` and `DiffConfig::jsonl()` select the input format. Builder methods are `key(column)`, `key_with_order(column, KeyOrder::{Bytes, Numeric, CaseInsensitive})`, `ignore(column)`, `tolerance(column, f64)` and `duplicates(Duplicates::{Error, PairInOrder})`. CSV keys are header names; JSONL keys are JSON Pointers such as `/user/id`, with `~1` for `/` and `~0` for `~` inside a name. A tolerance must be finite and not negative, and a `KeyOrder::Numeric` key must not be NaN. Numeric keys compare integers exactly and other numbers as `f64`, so beyond 2^53 do not mix integers with fractions or exponents in one key. Multiple keys are allowed, each with its own order.
- `Differ::new(config).compare(left, right, sink)` reads two `Read` inputs and calls `sink` with `Change::Added { row }`, `Change::Removed { row }` or `Change::Changed { left, right, fields }`, where `fields` is in name order. It returns `Result<Summary, DiffError>`; `Summary` contains `added`, `removed`, `changed`, `matched` and `peak_buffered_rows`.
- `sort_file(input, output, memory_limit)` performs an external merge sort. `memory_limit` must be greater than zero. Temporary files are created in a private temporary directory and removed on success and when the temporary-file guard is dropped.
- `cli::run(args, stdin, stdout, stderr) -> i32` expects `args` to include the program name. Options are `--key <col>` (repeatable), `--ignore <col>`, `--tolerance <col>:<f64>`, `--input-format csv|jsonl`, `--output-format text|jsonl` (`--format` is an alias), and `--duplicates error|pair`. The CLI currently supports only `KeyOrder::Bytes`.
- Errors are `DiffError::Io`, `DiffError::NotSorted { side, line }`, `DiffError::DuplicateKey { side, line }` and `DiffError::Parse(String)`. Unsorted input is reported at the first out-of-order row. Duplicate keys return `DuplicateKey` by default; `Duplicates::PairInOrder` pairs same-key rows by position.
- Limits: the differ streams sorted inputs but buffers all rows in a duplicate-key group (`Summary::peak_buffered_rows` records the largest such group). `sort_file` buffers chunks up to `memory_limit` bytes (a single longer line is held whole), reads at most 64 temporary files at once and writes temporary files whose total size is proportional to the input. Inputs are uncompressed CSV or JSON Lines only; there are no database inputs and no three-way merges. CSV parsing follows RFC 4180, rejects invalid UTF-8 and malformed quoting, and requires every row to have the header's field count. JSONL rows must be JSON objects.

Security notes are in [docs/SECURITY.md](docs/SECURITY.md).

## How to verify

Run the test suite:

```bash
cargo test
```

Run the quality gates:

```bash
cargo run --locked --manifest-path scripts/check/Cargo.toml
```
