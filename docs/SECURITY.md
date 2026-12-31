# Security notes

## Threat model

`sorted-file-diff` reads local files named on the command line, or readers supplied by a library caller, and writes changes to a caller-provided sink or to standard output. It contains no network code, no database access, no shell execution and no compressed-file handling.

Defended:

- Malformed CSV returns `DiffError::Parse` for invalid UTF-8, unterminated quoted fields, unexpected characters after a closing quote, empty input and rows whose field count does not match the header. JSONL returns `DiffError::Parse` for invalid JSON, non-object rows and missing key pointers.
- Inputs that are not sorted return `DiffError::NotSorted { side, line }` at the first offending row rather than producing a false difference.
- Repeated keys return `DiffError::DuplicateKey { side, line }` when `Duplicates::Error` is active.
- `sort_file` creates a temporary directory with mode `0700` on Unix, creates chunk files with `create_new` and mode `0600` on Unix, and removes temporary files on success and on drop after errors.
- The library code in the repository uses no `unsafe` blocks. The CLI does not spawn processes or construct shell commands.

Not defended:

- The process opens the paths supplied on the command line with the caller's filesystem privileges. There is no sandbox, path allow-list, authentication or authorization.
- There are no limits on input file size, row size, field length, column count, duplicate-group size or memory used by the differ. A duplicate-key group is fully buffered to pair or report its rows.
- `sort_file` holds each line whole, so one line longer than `memory_limit` uses more memory than the limit.
- `sort_file` can use temporary disk space proportional to the input and to the number of chunks. Disk-full and other I/O failures are returned as `DiffError::Io`.
- Temporary-directory names use `RandomState` mixed with process id, a counter and the system time; the token is not a cryptographic random value. The private directory mode and `create_new` file creation protect against other users only to the extent the operating system enforces those modes.
- Output values are copied from the input. The tool does not escape or neutralise data for downstream consumers beyond CSV quoting and JSON serialization.
- The crate depends on `serde_json`; development tests depend on `proptest` and `tempfile`. Dependency and build-chain security is outside this document.

## Publishing

Releases are git tags; publishing to crates.io needs a registry token, which is never stored in the repository.

To report a vulnerability, see the repository security policy.
