use std::io::Cursor;

use sorted_file_diff::cli;

fn run_cli(args: &[&str]) -> (i32, String, String) {
    let mut command_args = vec!["sorted-file-diff".to_string()];
    command_args.extend(args.iter().map(|arg| (*arg).to_string()));
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = cli::run(command_args, Cursor::new(Vec::new()), &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn write_file(dir: &std::path::Path, name: &str, content: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn cli_emits_jsonl_and_text_output_for_all_change_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let left = write_file(dir.path(), "left.csv", "id,value\n1,10\n2,20\n");
    let right = write_file(dir.path(), "right.csv", "id,value\n1,15\n3,30\n");

    let (code, out, err) = run_cli(&[&left, &right, "--key", "id", "--format", "jsonl"]);
    assert_eq!(code, 1, "stderr: {err}");
    assert!(out.contains("\"added\""));
    assert!(out.contains("\"removed\""));
    assert!(out.contains("\"changed\""));

    let (code, out, err) = run_cli(&[&left, &right, "--key", "id", "--output-format", "text"]);
    assert_eq!(code, 1, "stderr: {err}");
    assert!(out.contains("Added:"));
    assert!(out.contains("Removed:"));
    assert!(out.contains("Changed [value]:"));
}

#[test]
fn cli_text_output_preserves_csv_column_order_and_quotes() {
    let dir = tempfile::tempdir().unwrap();
    let left = write_file(dir.path(), "left.csv", "value,id\n\"a,b\",1\n");
    let right = write_file(dir.path(), "right.csv", "value,id\n\"c,d\",2\n");

    let (code, out, err) = run_cli(&[&left, &right, "--key", "id", "--format", "text"]);
    assert_eq!(code, 1, "stderr: {err}");
    assert!(out.contains("Removed: \"a,b\",1"), "output: {out}");
    assert!(out.contains("Added: \"c,d\",2"), "output: {out}");
}

#[test]
fn cli_reads_jsonl_input_and_prints_text() {
    let dir = tempfile::tempdir().unwrap();
    let left = write_file(dir.path(), "left.jsonl", "{\"id\":1,\"v\":1}\n");
    let right = write_file(dir.path(), "right.jsonl", "{\"id\":1,\"v\":2}\n");

    let (code, out, err) = run_cli(&[
        &left,
        &right,
        "--input-format",
        "jsonl",
        "--key",
        "/id",
        "--format",
        "text",
    ]);
    assert_eq!(code, 1, "stderr: {err}");
    assert!(out.contains("Changed [v]"));
}

#[test]
fn cli_supports_ignore_tolerance_and_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let left = write_file(dir.path(), "l.csv", "id,v\n1,10.0\n1,11.0\n");
    let right = write_file(dir.path(), "r.csv", "id,v\n1,10.005\n1,12.0\n");

    let (code, _, err) = run_cli(&[&left, &right, "--key", "id", "--duplicates", "pair"]);
    assert_eq!(code, 1, "stderr: {err}");

    let (code, out, err) = run_cli(&[
        &left,
        &right,
        "--key",
        "id",
        "--duplicates",
        "pair",
        "--tolerance",
        "v:0.01",
    ]);
    assert_eq!(code, 1, "stderr: {err}");
    assert_ne!(out, "");

    let (code, out, err) = run_cli(&[
        &left,
        &right,
        "--key",
        "id",
        "--duplicates",
        "pair",
        "--ignore",
        "v",
    ]);
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(out, "");

    let (code, _, err) = run_cli(&[&left, &right, "--key", "id"]);
    assert_eq!(code, 2);
    assert!(err.contains("duplicate key"));

    let (code, _, err) = run_cli(&[&left, &right, "--key", "id", "--duplicates", "error"]);
    assert_eq!(code, 2);
    assert!(err.contains("duplicate key"));
}

#[test]
fn cli_reports_usage_and_option_errors() {
    let dir = tempfile::tempdir().unwrap();
    let left = write_file(dir.path(), "a.csv", "id\n1\n");
    let right = write_file(dir.path(), "b.csv", "id\n1\n");

    assert_eq!(run_cli(&[]).0, 2);
    assert_eq!(run_cli(&[&left]).0, 2);
    assert_eq!(run_cli(&[&left, &right]).0, 2);
    assert_eq!(run_cli(&[&left, &right, "--ignore", "v"]).0, 2);
    assert_eq!(run_cli(&[&left, &right, "extra", "--key", "id"]).0, 2);
    assert_eq!(run_cli(&[&left, &right, "--key"]).0, 2);
    assert_eq!(
        run_cli(&[&left, &right, "--key", "id", "--bogus", "x"]).0,
        2
    );
    assert_eq!(
        run_cli(&[&left, &right, "--key", "id", "--tolerance", "v"]).0,
        2
    );
    assert_eq!(
        run_cli(&[&left, &right, "--key", "id", "--tolerance", "v:abc"]).0,
        2
    );
    assert_eq!(
        run_cli(&[&left, &right, "--key", "id", "--input-format", "xml"]).0,
        2
    );
    assert_eq!(
        run_cli(&[&left, &right, "--key", "id", "--format", "xml"]).0,
        2
    );
    assert_eq!(
        run_cli(&[&left, &right, "--key", "id", "--duplicates", "nope"]).0,
        2
    );

    let (code, _, err) = run_cli(&[&left, &right, "--key", "id"]);
    assert_eq!(code, 0, "stderr: {err}");
}

struct ClosedPipe;

impl std::io::Write for ClosedPipe {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn cli_ends_quietly_when_the_reader_closes_the_pipe() {
    let dir = tempfile::tempdir().unwrap();
    let left = write_file(dir.path(), "left.csv", "id,v\n1,1\n");
    let right = write_file(dir.path(), "right.csv", "id,v\n1,2\n");
    let args = ["sorted-file-diff", &left, &right, "--key", "id"].map(str::to_string);
    let mut err = Vec::new();
    let code = cli::run(args.to_vec(), Cursor::new(Vec::new()), ClosedPipe, &mut err);
    assert_eq!(code, 1);
    assert!(err.is_empty(), "{}", String::from_utf8_lossy(&err));
}

#[test]
fn cli_prints_the_changes_found_before_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let left = write_file(dir.path(), "left.csv", "id,v\n1,1\n3,1\n2,1\n");
    let right = write_file(dir.path(), "right.csv", "id,v\n1,2\n");
    let (code, out, err) = run_cli(&[&left, &right, "--key", "id"]);
    assert_eq!(code, 2);
    assert!(out.contains("Changed [v]:"), "output: {out}");
    assert!(err.contains("not sorted"), "stderr: {err}");
}

#[test]
fn cli_rejects_a_tolerance_that_is_not_a_finite_positive_number() {
    for tolerance in ["v:nan", "v:inf", "v:-1", "v:x"] {
        let (code, _, err) = run_cli(&["a", "b", "--key", "id", "--tolerance", tolerance]);
        assert_eq!(code, 2);
        assert!(err.contains("invalid tolerance"), "stderr: {err}");
    }
}
