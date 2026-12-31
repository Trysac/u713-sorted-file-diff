# Project record

## Objective

Compare two sorted files larger than memory by key and stream added, removed and changed rows with exact counts. The motivating case is comparing two exports of 50 million rows where an in-memory comparison fails and a line-oriented diff does not understand keys.

## Scope

- Provide the Rust library and the `sorted-file-diff` binary described in [README.md](../README.md): `Differ`, `DiffConfig`, `Change`, `Summary`, `KeyOrder`, `Duplicates`, `sort_file`, `DiffError` and `cli::run`.
- Support sorted CSV input (RFC 4180, header-name matching) and sorted JSON Lines input (JSON Pointer keys), with multiple keys, per-key ordering, ignored fields, numeric tolerance, duplicate-key handling and streaming summary counts.
- Keep the public API covered by deterministic integration tests in `tests/api.rs` and by CLI tests in `tests/cli.rs` and `tests/cli_run.rs`.
- Out of scope: compressed files, databases as input and three-way merges.

## Timeline

| Date | Event                                                 |
| ---- | ----------------------------------------------------- |
| 2026 | Repository created from the factory utility template. |

## Effort metrics

Measured values only; a value that has not been measured stays "pending measurement".

| Metric                  | Value               |
| ----------------------- | ------------------- |
| Tokens (input / output) | 5008537 / 200618    |
| Hours (human)           | pending measurement |
| Cost (USD)              | 0.2430              |
