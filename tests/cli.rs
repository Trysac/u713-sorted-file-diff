use std::process::Command;

// CLI usage: sorted-file-diff a.csv b.csv --key id --format text|jsonl
#[test]
fn cli_exit_codes() {
    let bin = env!("CARGO_BIN_EXE_sorted-file-diff");

    // Create temp files
    let dir = tempfile::tempdir().unwrap();
    let left_path = dir.path().join("left.csv");
    let right_path = dir.path().join("right.csv");
    let no_diff_path = dir.path().join("no_diff.csv");

    std::fs::write(&left_path, "id,value\n1,10\n2,20\n").unwrap();
    std::fs::write(&right_path, "id,value\n1,15\n3,30\n").unwrap();
    std::fs::write(&no_diff_path, "id,value\n1,10\n2,20\n").unwrap();

    // Test exit code 0 (no differences)
    let output = Command::new(bin)
        .args([
            left_path.to_str().unwrap(),
            no_diff_path.to_str().unwrap(),
            "--key",
            "id",
            "--format",
            "jsonl",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, Vec::<u8>::new());

    // Test exit code 1 (differences)
    let output = Command::new(bin)
        .args([
            left_path.to_str().unwrap(),
            right_path.to_str().unwrap(),
            "--key",
            "id",
            "--format",
            "text",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_ne!(output.stdout, Vec::<u8>::new());

    // Test exit code 2 (error: missing file)
    let output = Command::new(bin)
        .args([
            "nonexistent.csv",
            right_path.to_str().unwrap(),
            "--key",
            "id",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_ne!(output.stderr, Vec::<u8>::new());

    // Test exit code 2 (unsorted)
    let unsorted_path = dir.path().join("unsorted.csv");
    std::fs::write(&unsorted_path, "id\n2\n1\n").unwrap();
    let output = Command::new(bin)
        .args([
            unsorted_path.to_str().unwrap(),
            no_diff_path.to_str().unwrap(),
            "--key",
            "id",
            "--format",
            "jsonl",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_ne!(output.stderr, Vec::<u8>::new());
}
