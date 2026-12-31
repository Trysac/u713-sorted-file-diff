//! Alone in its test binary: it looks at the shared temporary directory, where the sorts of
//! other tests running at the same time would show up.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::Cursor;

use sorted_file_diff::sort_file;

struct FailingWriter;

impl std::io::Write for FailingWriter {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("fail"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("fail"))
    }
}

fn sort_directories() -> BTreeSet<OsString> {
    std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .filter(|name| name.to_string_lossy().starts_with("sorted_file_diff_"))
        .collect()
}

#[test]
fn temporary_files_are_removed_on_success_and_on_error() {
    let before = sort_directories();

    let mut output = Vec::new();
    sort_file(Cursor::new("3\n1\n2\n"), &mut output, 2).unwrap();
    assert_eq!(output, b"1\n2\n3\n");
    assert_eq!(sort_directories(), before);

    // One chunk per line, so the merge passes leave files behind them too.
    let many = "x\n".repeat(200);
    assert!(sort_file(Cursor::new(many), FailingWriter, 1).is_err());
    assert_eq!(sort_directories(), before);
}
