use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

static TEMP_FILE_COUNTER: AtomicUsize = AtomicUsize::new(0);

use crate::error::DiffError;

/// Most chunk files open at once; more chunks are merged in several passes, so a large
/// input with a small memory limit does not run out of file descriptors.
const MAX_OPEN_CHUNKS: usize = 64;

/// Sorts a text file externally using a merge sort, with limited memory.
///
/// The input is read, split into chunks small enough to fit in `memory_limit` bytes,
/// sorted in memory, and written to temporary files. The temporary files are then
/// merged to produce the sorted output. Temporary files are removed on success and
/// on error. At most 64 temporary files are read at the same time.
///
/// A line is never split: one line longer than `memory_limit` is held whole in memory.
///
/// # Errors
///
/// Returns [`DiffError`] if any I/O error occurs.
pub fn sort_file<R: Read, W: Write>(
    input: R,
    output: W,
    memory_limit: usize,
) -> Result<(), DiffError> {
    if memory_limit == 0 {
        return Err(DiffError::Parse(
            "memory_limit must be greater than zero".to_string(),
        ));
    }

    let mut temp_files = TempFiles::new()?;
    let mut chunk: Vec<String> = Vec::new();
    let mut chunk_bytes = 0usize;
    let mut file_counter = 0usize;

    let reader = BufReader::new(input);
    for line in reader.lines() {
        let line = line?;
        chunk_bytes += line.len() + 1;
        chunk.push(line);
        if chunk_bytes >= memory_limit {
            flush_chunk(&mut temp_files, file_counter, &mut chunk)?;
            file_counter += 1;
            chunk_bytes = 0;
        }
    }

    if !chunk.is_empty() {
        flush_chunk(&mut temp_files, file_counter, &mut chunk)?;
        file_counter += 1;
    }

    if file_counter == 0 {
        return Ok(());
    }

    let mut pending = temp_files.paths.clone();
    while pending.len() > MAX_OPEN_CHUNKS {
        let mut merged = Vec::with_capacity(pending.len().div_ceil(MAX_OPEN_CHUNKS));
        for batch in pending.chunks(MAX_OPEN_CHUNKS) {
            let path = temp_files.new_temp_path(file_counter);
            file_counter += 1;
            merge_chunks(batch, create_private_file(&path)?)?;
            for path in batch {
                fs::remove_file(path)?;
            }
            merged.push(path);
        }
        pending = merged;
    }

    merge_chunks(&pending, output)?;
    temp_files.remove_all()?;
    Ok(())
}

fn flush_chunk(
    temp_files: &mut TempFiles,
    counter: usize,
    chunk: &mut Vec<String>,
) -> Result<(), DiffError> {
    chunk.sort();
    let path = temp_files.new_temp_path(counter);
    write_chunk_to_file(&path, chunk)?;
    chunk.clear();
    Ok(())
}

fn merge_chunks<W: Write>(paths: &[PathBuf], output: W) -> Result<(), DiffError> {
    let mut readers = Vec::with_capacity(paths.len());
    for path in paths {
        readers.push(BufReader::new(File::open(path)?));
    }

    let mut heap: BinaryHeap<Reverse<HeapItem>> = BinaryHeap::new();
    for (idx, reader) in readers.iter_mut().enumerate() {
        if let Some(line) = read_line_from_reader(reader)? {
            heap.push(Reverse(HeapItem {
                line,
                file_idx: idx,
            }));
        }
    }

    let mut writer = BufWriter::new(output);
    while let Some(Reverse(item)) = heap.pop() {
        writeln!(writer, "{}", item.line)?;
        if let Some(line) = read_line_from_reader(&mut readers[item.file_idx])? {
            heap.push(Reverse(HeapItem {
                line,
                file_idx: item.file_idx,
            }));
        }
    }
    writer.flush()?;
    Ok(())
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct HeapItem {
    line: String,
    file_idx: usize,
}

fn read_line_from_reader<R: BufRead>(reader: &mut R) -> Result<Option<String>, DiffError> {
    let mut buf = String::new();
    let bytes = reader.read_line(&mut buf)?;
    if bytes == 0 {
        return Ok(None);
    }
    if buf.ends_with('\n') {
        buf.pop();
        if buf.ends_with('\r') {
            buf.pop();
        }
    }
    Ok(Some(buf))
}

fn create_private_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn write_chunk_to_file(path: &Path, chunk: &[String]) -> Result<(), DiffError> {
    let mut writer = BufWriter::new(create_private_file(path)?);
    for line in chunk {
        writeln!(writer, "{line}")?;
    }
    writer.flush()?;
    Ok(())
}

struct TempFiles {
    dir: PathBuf,
    paths: Vec<PathBuf>,
    removed: bool,
}

impl TempFiles {
    fn new() -> Result<Self, DiffError> {
        let base = std::env::temp_dir();
        for _ in 0..16 {
            let dir = base.join(format!("sorted_file_diff_{}", random_token()));
            match create_private_dir(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        dir,
                        paths: Vec::new(),
                        removed: false,
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err.into()),
            }
        }
        Err(DiffError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not create private temporary directory",
        )))
    }

    fn new_temp_path(&mut self, counter: usize) -> PathBuf {
        let path = self.dir.join(format!("chunk_{counter}.tmp"));
        self.paths.push(path.clone());
        path
    }

    fn remove_all(&mut self) -> Result<(), DiffError> {
        if self.removed {
            return Ok(());
        }
        for path in &self.paths {
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
        if self.dir.exists() {
            fs::remove_dir(&self.dir)?;
        }
        self.removed = true;
        Ok(())
    }
}

impl Drop for TempFiles {
    fn drop(&mut self) {
        if !self.removed {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(unix)]
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir(path)
}

fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};

    let pid = u64::from(std::process::id());
    let counter =
        u64::try_from(TEMP_FILE_COUNTER.fetch_add(1, AtomicOrdering::Relaxed)).unwrap_or(u64::MAX);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let mut token = String::new();
    for i in 0..4u64 {
        let state = RandomState::new();
        let mut hasher = state.build_hasher();
        hasher.write_u64(pid);
        hasher.write_u64(counter);
        hasher.write_u64(i);
        hasher.write_u128(nanos);
        write!(token, "{:016x}", hasher.finish()).ok();
    }
    token
}
