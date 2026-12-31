# Architecture

## Overview

The crate is a streaming differ for large sorted CSV and JSON Lines inputs. The main public entry points are:

- `Differ` and `DiffConfig`: configure and run a comparison between two readers.
- `sort_file`: external merge sort utility.
- `cli::run`: command-line parser and runner used by the `sorted-file-diff` binary.

## Components

### `differ` module

Implements the comparison algorithm. `Differ::compare` wraps each input in a `BufReader`, creates a CSV or JSON Lines row reader, peeks rows, validates sorted order through `SortedReader`, groups rows with equal keys, and emits `Change` values through the sink. It returns a `Summary` with added, removed, changed and matched counts and `peak_buffered_rows` for the largest duplicate-key group.

### `config` module

Defines `DiffConfig` with the input format, ordered `KeySpec` values, ignored fields, per-field numeric tolerances and the `Duplicates` mode. Builder methods are `csv`, `jsonl`, `key`, `key_with_order`, `ignore`, `tolerance` and `duplicates`.

### `error` module

Defines `DiffError` with `Io`, `NotSorted { side, line }`, `DuplicateKey { side, line }` and `Parse(String)` variants. `Side` is `Left` or `Right`.

### `sort_file` module

External merge sort: reads input lines into a chunk bounded by `memory_limit` bytes, sorts each chunk, writes it to a private temporary directory, merges the chunk files with a `BinaryHeap` in passes of at most 64 open files, and removes temporary files on success and on drop after errors.

### `cli` module

Parses two positional paths and the options `--key`, `--ignore`, `--tolerance`, `--input-format`, `--output-format`/`--format` and `--duplicates`. CSV headers are read for output formatting. Changes are written as text or JSON Lines, and `run` returns exit code 0 for no differences, 1 for differences and 2 for errors.

## Design decisions

- Rows are represented as `serde_json::Map<String, Value>` for both CSV and JSON Lines.
- CSV parsing follows RFC 4180, including quoted fields and embedded newlines. Columns are matched by header name.
- JSON Lines keys use JSON Pointers. JSON numbers compare numerically, and object member order does not create changes.
- Duplicate-key pairing buffers rows with the same key; with unique keys the merge holds at most one row per side.
- The CLI currently supports only `KeyOrder::Bytes`.
