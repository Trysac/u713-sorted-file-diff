use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};

use crate::config::{DiffConfig, Duplicates, KeyOrder};
use crate::differ::{Change, Differ};
use crate::error::DiffError;

/// Run the command-line interface.
///
/// # Arguments
///
/// * `args` - Process arguments, including program name.
/// * `stdin` - Standard input (unused for now).
/// * `stdout` - Standard output.
/// * `stderr` - Standard error.
///
/// # Returns
///
/// Exit code: 0 for no differences, 1 for differences, 2 for errors. A reader that closes
/// standard output early, such as `head`, ends the run quietly with 1.
pub fn run(
    args: Vec<String>,
    _stdin: impl Read,
    stdout: impl Write,
    mut stderr: impl Write,
) -> i32 {
    let args: Vec<String> = args.into_iter().skip(1).collect();
    let parsed = match parse_args(&args) {
        Ok(p) => p,
        Err(e) => {
            writeln!(stderr, "Error: {e}").ok();
            writeln!(
                stderr,
                "Usage: sorted-file-diff <left> <right> --key <col> [options]"
            )
            .ok();
            return 2;
        }
    };

    let left_file = match File::open(&parsed.left) {
        Ok(f) => f,
        Err(e) => {
            writeln!(stderr, "Error opening {}: {e}", parsed.left).ok();
            return 2;
        }
    };
    let right_file = match File::open(&parsed.right) {
        Ok(f) => f,
        Err(e) => {
            writeln!(stderr, "Error opening {}: {e}", parsed.right).ok();
            return 2;
        }
    };

    let (left_header, right_header) = match parsed.input_format {
        InputFormat::Csv => {
            let left_header = match read_csv_header_from_path(&parsed.left) {
                Ok(header) => header,
                Err(e) => {
                    writeln!(stderr, "Diff error: {e}").ok();
                    return 2;
                }
            };
            let right_header = match read_csv_header_from_path(&parsed.right) {
                Ok(header) => header,
                Err(e) => {
                    writeln!(stderr, "Diff error: {e}").ok();
                    return 2;
                }
            };
            (left_header, right_header)
        }
        InputFormat::JsonLines => (Vec::new(), Vec::new()),
    };

    let differ = Differ::new(build_config(&parsed));
    let mut change_count = 0usize;
    let mut output = BufWriter::new(stdout);
    let result = differ.compare(
        BufReader::new(left_file),
        BufReader::new(right_file),
        |change| {
            change_count += 1;
            emit_change(change, &parsed, &left_header, &right_header, &mut output)
        },
    );

    // Flush on failure too: the changes found before the error stay visible.
    let flushed = output.flush().map_err(DiffError::from);
    match result.and(flushed) {
        Ok(()) if change_count == 0 => 0,
        Ok(()) => 1,
        Err(DiffError::Io(e)) if e.kind() == ErrorKind::BrokenPipe => 1,
        Err(e) => {
            writeln!(stderr, "Diff error: {e}").ok();
            2
        }
    }
}

fn read_csv_header_from_path(path: &str) -> Result<Vec<String>, DiffError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    crate::differ::read_csv_header(&mut reader)
}

fn build_config(parsed: &ParsedArgs) -> DiffConfig {
    let mut config = match parsed.input_format {
        InputFormat::Csv => DiffConfig::csv(),
        InputFormat::JsonLines => DiffConfig::jsonl(),
    };
    config = config.duplicates(match parsed.duplicates {
        DuplicatesMode::Error => Duplicates::Error,
        DuplicatesMode::PairInOrder => Duplicates::PairInOrder,
    });
    for key in &parsed.keys {
        config = config.key_with_order(key, KeyOrder::Bytes); // CLI only supports bytes for now
    }
    for ignore in &parsed.ignore {
        config = config.ignore(ignore);
    }
    for (col, tol) in &parsed.tolerance {
        config = config.tolerance(col, *tol);
    }
    config
}

fn emit_change(
    change: Change,
    parsed: &ParsedArgs,
    left_header: &[String],
    right_header: &[String],
    stdout: &mut impl Write,
) -> Result<(), DiffError> {
    match parsed.output_format {
        OutputFormat::Text => match change {
            Change::Added { row } => {
                writeln!(
                    stdout,
                    "Added: {}",
                    row_to_string(&row, parsed.input_format, right_header)
                )?;
            }
            Change::Removed { row } => {
                writeln!(
                    stdout,
                    "Removed: {}",
                    row_to_string(&row, parsed.input_format, left_header)
                )?;
            }
            Change::Changed {
                left,
                right,
                fields,
            } => {
                writeln!(
                    stdout,
                    "Changed [{}]: {} -> {}",
                    fields.join(", "),
                    row_to_string(&left, parsed.input_format, left_header),
                    row_to_string(&right, parsed.input_format, right_header)
                )?;
            }
        },
        OutputFormat::JsonLines => {
            let json = match change {
                Change::Added { row } => serde_json::json!({
                    "type": "added",
                    "data": row,
                }),
                Change::Removed { row } => serde_json::json!({
                    "type": "removed",
                    "data": row,
                }),
                Change::Changed {
                    left,
                    right,
                    fields,
                } => serde_json::json!({
                    "type": "changed",
                    "data": {
                        "left": left,
                        "right": right,
                        "fields": fields,
                    },
                }),
            };
            writeln!(stdout, "{}", serde_json::to_string(&json).unwrap())?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum InputFormat {
    Csv,
    JsonLines,
}

#[derive(Debug, Clone, Copy)]
enum OutputFormat {
    Text,
    JsonLines,
}

#[derive(Debug, Clone, Copy)]
enum DuplicatesMode {
    Error,
    PairInOrder,
}

#[derive(Debug)]
struct ParsedArgs {
    left: String,
    right: String,
    keys: Vec<String>,
    ignore: Vec<String>,
    tolerance: HashMap<String, f64>,
    input_format: InputFormat,
    output_format: OutputFormat,
    duplicates: DuplicatesMode,
}

fn parse_args(args: &[String]) -> Result<ParsedArgs, String> {
    if args.len() < 3 {
        return Err("expected at least two file arguments and one --key".to_string());
    }
    let mut parsed = ParsedArgs {
        left: String::new(),
        right: String::new(),
        keys: Vec::new(),
        ignore: Vec::new(),
        tolerance: HashMap::new(),
        input_format: InputFormat::Csv,
        output_format: OutputFormat::Text,
        duplicates: DuplicatesMode::Error,
    };
    let mut positional = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !arg.starts_with('-') {
            positional.push(arg.to_string());
            i += 1;
            continue;
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("{arg} requires a value"))?;
        match arg {
            "--key" => parsed.keys.push(value.clone()),
            "--ignore" => parsed.ignore.push(value.clone()),
            "--tolerance" => parse_tolerance(value, &mut parsed.tolerance)?,
            "--input-format" => parsed.input_format = parse_input_format(value)?,
            "--output-format" | "--format" => parsed.output_format = parse_output_format(value)?,
            "--duplicates" => parsed.duplicates = parse_duplicates(value)?,
            _ => return Err(format!("unknown option: {arg}")),
        }
        i += 2;
    }
    if positional.len() > 2 {
        return Err("too many positional arguments".to_string());
    }
    let mut positional = positional.into_iter();
    parsed.left = positional.next().ok_or("missing left file")?;
    parsed.right = positional.next().ok_or("missing right file")?;
    if parsed.keys.is_empty() {
        return Err("at least one --key is required".to_string());
    }
    Ok(parsed)
}

fn parse_tolerance(value: &str, tolerance: &mut HashMap<String, f64>) -> Result<(), String> {
    let parts: Vec<&str> = value.splitn(2, ':').collect();
    if parts.len() != 2 {
        return Err("--tolerance must be in form column:tolerance".to_string());
    }
    let tol = parts[1]
        .parse::<f64>()
        .ok()
        .filter(|tol| tol.is_finite() && *tol >= 0.0)
        .ok_or("invalid tolerance value: expected a finite number of zero or more")?;
    tolerance.insert(parts[0].to_string(), tol);
    Ok(())
}

fn parse_input_format(value: &str) -> Result<InputFormat, String> {
    match value {
        "csv" => Ok(InputFormat::Csv),
        "jsonl" => Ok(InputFormat::JsonLines),
        _ => Err("invalid input format".to_string()),
    }
}

fn parse_output_format(value: &str) -> Result<OutputFormat, String> {
    match value {
        "text" => Ok(OutputFormat::Text),
        "jsonl" => Ok(OutputFormat::JsonLines),
        _ => Err("invalid output format".to_string()),
    }
}

fn parse_duplicates(value: &str) -> Result<DuplicatesMode, String> {
    match value {
        "error" => Ok(DuplicatesMode::Error),
        "pair" => Ok(DuplicatesMode::PairInOrder),
        _ => Err("invalid duplicates mode".to_string()),
    }
}

fn row_to_string(row: &crate::differ::Row, format: InputFormat, header: &[String]) -> String {
    match format {
        InputFormat::Csv => {
            let mut parts = Vec::new();
            if header.is_empty() {
                for (_, value) in row {
                    parts.push(csv_escape(value.as_str().unwrap_or("")));
                }
            } else {
                for column in header {
                    let value = row
                        .get(column)
                        .and_then(|value| value.as_str())
                        .unwrap_or("");
                    parts.push(csv_escape(value));
                }
            }
            parts.join(",")
        }
        InputFormat::JsonLines => serde_json::to_string(row).unwrap_or_default(),
    }
}

fn csv_escape(field: &str) -> String {
    if field.chars().any(|c| matches!(c, ',' | '"' | '\r' | '\n')) {
        let mut escaped = String::with_capacity(field.len() + 2);
        escaped.push('"');
        for ch in field.chars() {
            if ch == '"' {
                escaped.push('"');
            }
            escaped.push(ch);
        }
        escaped.push('"');
        escaped
    } else {
        field.to_string()
    }
}
