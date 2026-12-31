# Testing

## Running

```sh
cargo test                                                # integration and property tests
cargo llvm-cov                                            # the same with a coverage summary
cargo run --locked --manifest-path scripts/check/Cargo.toml   # the gates, as CI runs them
```

## Policy

- Integration tests in `tests/api.rs` exercise the public crate API only. They assert returned summaries, returned `Change` values and returned `DiffError` variants with their side and line numbers.
- CLI tests live in `tests/cli.rs` and `tests/cli_run.rs`. `tests/cli_run.rs` starts the built `sorted-file-diff` executable and checks exit codes and output.
- `tests/api.rs` uses `proptest` for property tests over small random inputs. The property compares the differ's result with a `BTreeMap` reference and checks that applying the reported changes to the left input reproduces the right input.
- Tests use in-memory readers, temporary files and local processes only: no network and no remote service.
- Each bug fix starts with a failing test that reproduces it.

## Tiers

The repository has one local test tier run by `cargo test`. The tests use in-memory readers and temporary directories, and they do not download tools or access the network.

## Layout

- `tests/api.rs`: library integration tests and property tests. Named cases cover added, removed and changed rows; changed-field listing; reordered CSV columns; unsorted input; duplicate keys with `Duplicates::Error` and `Duplicates::PairInOrder`; byte, numeric and case-insensitive key orders; multiple keys; quoted CSV newlines; JSON Pointer keys; numeric equivalence such as `1` and `1.0`; JSON member order; large integers; nested key masking; ignore and tolerance; `tests/api.rs` also includes `large_streams_peak_buffered_rows_at_most_2`, which compares two generated streams of 3,000,000 rows. Edge cases cover JSON Pointer escapes, NaN keys and tolerances, integer keys beyond 2^53 and `sort_file` with more chunks than it opens at once.
- `tests/temp_files.rs`: `sort_file` removes its temporary files on success and on error. It is alone in its binary because it looks at the shared temporary directory.
- `tests/cli.rs`: command-line interface tests.
- `tests/cli_run.rs`: built-executable tests for exit codes and output.
