use std::cmp::Ordering;
use std::collections::{BTreeSet, HashSet};
use std::io::{BufRead, BufReader, Read};

use serde_json::{Map, Number, Value};

use crate::config::{DiffConfig, Duplicates, Format, KeyOrder, KeySpec};
use crate::error::{DiffError, Side};

/// A row of data, represented as a map from column name (CSV) or top-level field (JSONL) to value.
pub type Row = Map<String, Value>;

/// A change detected between the two inputs.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// A row present only on the right side.
    Added {
        /// The row.
        row: Row,
    },
    /// A row present only on the left side.
    Removed {
        /// The row.
        row: Row,
    },
    /// A row present on both sides but with differences.
    Changed {
        /// The left version.
        left: Row,
        /// The right version.
        right: Row,
        /// Fields that differ (excluding keys and ignored fields).
        fields: Vec<String>,
    },
}

/// Statistics collected during a diff operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    /// Number of added rows.
    pub added: usize,
    /// Number of removed rows.
    pub removed: usize,
    /// Number of changed rows.
    pub changed: usize,
    /// Number of rows with equal keys and no differences (matched).
    pub matched: usize,
    /// Maximum number of rows buffered on one side during duplicate grouping.
    pub peak_buffered_rows: usize,
}

/// A row reader abstraction over CSV or JSON Lines input.
trait RowReader {
    fn next_row(&mut self) -> Result<Option<(u64, Row)>, DiffError>;
}

struct CsvReader<R: BufRead> {
    reader: R,
    header: Vec<String>,
    line: u64,
}

impl<R: BufRead> CsvReader<R> {
    fn new(mut reader: R) -> Result<Self, DiffError> {
        let mut line = 1;
        let Some((header, _)) = Self::read_record(&mut reader, &mut line)? else {
            return Err(DiffError::Parse("empty CSV file".to_string()));
        };
        Ok(Self {
            reader,
            header,
            line,
        })
    }

    pub(crate) fn read_record(
        reader: &mut R,
        line: &mut u64,
    ) -> Result<Option<(Vec<String>, u64)>, DiffError> {
        let start_line = *line;
        let mut fields = Vec::new();
        let mut field = Vec::new();
        let mut in_quotes = false;
        let mut after_quote = false;
        let mut pending: Option<u8> = None;

        loop {
            let byte = if let Some(b) = pending.take() {
                Some(b)
            } else {
                read_byte(reader, line)?
            };
            let Some(byte) = byte else {
                if in_quotes {
                    return Err(DiffError::Parse("unterminated quoted field".to_string()));
                }
                if fields.is_empty() && field.is_empty() {
                    return Ok(None);
                }
                finish_field(&mut field, &mut fields)?;
                return Ok(Some((fields, start_line)));
            };

            if in_quotes {
                if byte == b'"' {
                    match read_byte(reader, line)? {
                        Some(b'"') => field.push(b'"'),
                        Some(other) => {
                            in_quotes = false;
                            after_quote = true;
                            pending = Some(other);
                        }
                        None => {
                            finish_field(&mut field, &mut fields)?;
                            return Ok(Some((fields, start_line)));
                        }
                    }
                } else {
                    field.push(byte);
                }
                continue;
            }

            match byte {
                b',' => {
                    finish_field(&mut field, &mut fields)?;
                    after_quote = false;
                }
                b'"' => {
                    if after_quote {
                        return Err(DiffError::Parse(
                            "unexpected quote after closing quote".to_string(),
                        ));
                    }
                    in_quotes = true;
                }
                b'\n' => {
                    finish_field(&mut field, &mut fields)?;
                    return Ok(Some((fields, start_line)));
                }
                b'\r' => {}
                _ => {
                    if after_quote {
                        return Err(DiffError::Parse(format!(
                            "unexpected character after closing quote: {}",
                            char::from(byte)
                        )));
                    }
                    field.push(byte);
                }
            }
        }
    }
}

fn finish_field(field: &mut Vec<u8>, fields: &mut Vec<String>) -> Result<(), DiffError> {
    let value = String::from_utf8(std::mem::take(field))
        .map_err(|e| DiffError::Parse(format!("invalid UTF-8 in CSV: {e}")))?;
    fields.push(value);
    Ok(())
}

impl<R: BufRead> RowReader for CsvReader<R> {
    fn next_row(&mut self) -> Result<Option<(u64, Row)>, DiffError> {
        let Some((fields, line)) = Self::read_record(&mut self.reader, &mut self.line)? else {
            return Ok(None);
        };

        if fields.len() != self.header.len() {
            return Err(DiffError::Parse(format!(
                "CSV row has {} fields but header has {} at line {}",
                fields.len(),
                self.header.len(),
                line
            )));
        }

        let mut row = Map::new();
        for (i, name) in self.header.iter().enumerate() {
            row.insert(name.clone(), Value::String(fields[i].clone()));
        }
        Ok(Some((line, row)))
    }
}

struct JsonReader<R: BufRead> {
    reader: R,
    line: u64,
}

impl<R: BufRead> JsonReader<R> {
    fn new(reader: R) -> Self {
        Self { reader, line: 0 }
    }
}

impl<R: BufRead> RowReader for JsonReader<R> {
    fn next_row(&mut self) -> Result<Option<(u64, Row)>, DiffError> {
        loop {
            let mut line_buf = String::new();
            let bytes = self.reader.read_line(&mut line_buf)?;
            if bytes == 0 {
                return Ok(None);
            }
            self.line += 1;
            let line_no = self.line;
            let trimmed = line_buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(trimmed).map_err(|e| {
                DiffError::Parse(format!("JSON parse error at line {line_no}: {e}"))
            })?;
            return match value {
                Value::Object(map) => Ok(Some((line_no, map))),
                _ => Err(DiffError::Parse(format!(
                    "JSONL row at line {line_no} is not an object"
                ))),
            };
        }
    }
}

fn read_byte<R: BufRead>(reader: &mut R, line: &mut u64) -> Result<Option<u8>, DiffError> {
    let buf = reader.fill_buf()?;
    if buf.is_empty() {
        return Ok(None);
    }
    let byte = buf[0];
    reader.consume(1);
    if byte == b'\n' {
        *line += 1;
    }
    Ok(Some(byte))
}

fn make_row_reader<'a, R: BufRead + 'a>(
    format: Format,
    reader: R,
) -> Result<Box<dyn RowReader + 'a>, DiffError> {
    match format {
        Format::Csv => Ok(Box::new(CsvReader::new(reader)?)),
        Format::JsonLines => Ok(Box::new(JsonReader::new(reader))),
    }
}

/// Read only the header record of a CSV input, preserving its column order.
pub(crate) fn read_csv_header<R: BufRead>(reader: &mut R) -> Result<Vec<String>, DiffError> {
    let mut line = 1;
    match CsvReader::<R>::read_record(reader, &mut line)? {
        Some((header, _)) => Ok(header),
        None => Err(DiffError::Parse("empty CSV file".to_string())),
    }
}

/// A row reader that supports peeking.
struct PeekableRowReader<'a> {
    inner: Box<dyn RowReader + 'a>,
    peeked: Option<(u64, Row)>,
}

impl<'a> PeekableRowReader<'a> {
    fn new(inner: Box<dyn RowReader + 'a>) -> Self {
        Self {
            inner,
            peeked: None,
        }
    }

    fn peek(&mut self) -> Result<Option<&(u64, Row)>, DiffError> {
        if self.peeked.is_none() {
            self.peeked = self.inner.next_row()?;
        }
        Ok(self.peeked.as_ref())
    }

    fn next(&mut self) -> Result<Option<(u64, Row)>, DiffError> {
        if let Some(p) = self.peeked.take() {
            Ok(Some(p))
        } else {
            self.inner.next_row()
        }
    }
}

struct SortedReader<'a> {
    inner: PeekableRowReader<'a>,
    last_key: Option<Vec<Value>>,
    side: Side,
}

impl<'a> SortedReader<'a> {
    fn new(inner: PeekableRowReader<'a>, side: Side) -> Self {
        Self {
            inner,
            last_key: None,
            side,
        }
    }

    fn peek(&mut self) -> Result<Option<&(u64, Row)>, DiffError> {
        self.inner.peek()
    }

    fn next(&mut self, config: &DiffConfig) -> Result<Option<(u64, Row)>, DiffError> {
        let item = self.inner.next()?;
        if let Some((line, row)) = &item {
            let key = get_key(row, config)?;
            if let Some(prev) = &self.last_key
                && compare_key_vectors(&key, prev, config)? == Ordering::Less
            {
                return Err(DiffError::NotSorted {
                    side: self.side,
                    line: *line,
                });
            }
            self.last_key = Some(key);
        }
        Ok(item)
    }
}

/// The differ that compares two sorted inputs and streams changes.
pub struct Differ {
    config: DiffConfig,
}

impl Differ {
    /// Create a new differ with the given configuration.
    #[must_use]
    pub fn new(config: DiffConfig) -> Self {
        Self { config }
    }

    /// Compare two readers and call `sink` for each detected change.
    ///
    /// Returns a [`Summary`] of the comparison.
    ///
    /// # Errors
    ///
    /// Returns [`DiffError`] if the inputs are not sorted, have duplicate keys (when
    /// [`Duplicates::Error`] is set), or have parsing errors, and when a tolerance is
    /// negative or not finite.
    pub fn compare<R1: Read, R2: Read, F: FnMut(Change) -> Result<(), DiffError>>(
        &self,
        left: R1,
        right: R2,
        sink: F,
    ) -> Result<Summary, DiffError> {
        self.check_tolerances()?;
        let left_reader = make_row_reader(self.config.format, BufReader::new(left))?;
        let right_reader = make_row_reader(self.config.format, BufReader::new(right))?;

        let mut left_stream = SortedReader::new(PeekableRowReader::new(left_reader), Side::Left);
        let mut right_stream = SortedReader::new(PeekableRowReader::new(right_reader), Side::Right);

        let mut left_peek = left_stream.next(&self.config)?;
        let mut right_peek = right_stream.next(&self.config)?;
        let mut processor = GroupProcessor {
            config: &self.config,
            summary: Summary::default(),
            sink,
        };

        loop {
            match (left_peek.is_some(), right_peek.is_some()) {
                (false, false) => break,
                (true, false) => {
                    if let Some(first) = left_peek.take() {
                        let key = get_key(&first.1, &self.config)?;
                        processor.remove_group(first, &key, &mut left_stream)?;
                    }
                    left_peek = left_stream.next(&self.config)?;
                }
                (false, true) => {
                    if let Some(first) = right_peek.take() {
                        let key = get_key(&first.1, &self.config)?;
                        processor.add_group(first, &key, &mut right_stream)?;
                    }
                    right_peek = right_stream.next(&self.config)?;
                }
                (true, true) => {
                    let (Some(l), Some(r)) = (left_peek.as_ref(), right_peek.as_ref()) else {
                        continue;
                    };
                    let left_key = get_key(&l.1, &self.config)?;
                    let right_key = get_key(&r.1, &self.config)?;
                    match compare_key_vectors(&left_key, &right_key, &self.config)? {
                        Ordering::Less => {
                            if let Some(first) = left_peek.take() {
                                processor.remove_group(first, &left_key, &mut left_stream)?;
                            }
                            left_peek = left_stream.next(&self.config)?;
                        }
                        Ordering::Greater => {
                            if let Some(first) = right_peek.take() {
                                processor.add_group(first, &right_key, &mut right_stream)?;
                            }
                            right_peek = right_stream.next(&self.config)?;
                        }
                        Ordering::Equal => {
                            if let (Some(left), Some(right)) = (left_peek.take(), right_peek.take())
                            {
                                processor.process(
                                    left,
                                    right,
                                    &mut left_stream,
                                    &mut right_stream,
                                )?;
                            }
                            left_peek = left_stream.next(&self.config)?;
                            right_peek = right_stream.next(&self.config)?;
                        }
                    }
                }
            }
        }

        Ok(processor.summary)
    }

    fn check_tolerances(&self) -> Result<(), DiffError> {
        for (field, tolerance) in &self.config.tolerance {
            if !tolerance.is_finite() || *tolerance < 0.0 {
                return Err(DiffError::Parse(format!(
                    "tolerance for '{field}' must be a finite number of zero or more"
                )));
            }
        }
        Ok(())
    }
}

struct GroupProcessor<'a, F> {
    config: &'a DiffConfig,
    summary: Summary,
    sink: F,
}

impl<F: FnMut(Change) -> Result<(), DiffError>> GroupProcessor<'_, F> {
    fn removed(&mut self, row: Row) -> Result<(), DiffError> {
        self.summary.removed += 1;
        (self.sink)(Change::Removed { row })
    }

    fn added(&mut self, row: Row) -> Result<(), DiffError> {
        self.summary.added += 1;
        (self.sink)(Change::Added { row })
    }

    fn remove_group(
        &mut self,
        first: (u64, Row),
        key: &[Value],
        stream: &mut SortedReader<'_>,
    ) -> Result<(), DiffError> {
        let mut group = vec![first];
        collect_group(stream, key, self.config, &mut group)?;
        if group.len() > self.summary.peak_buffered_rows {
            self.summary.peak_buffered_rows = group.len();
        }
        self.check_duplicates(&group, &[])?;
        for (_, row) in group {
            self.removed(row)?;
        }
        Ok(())
    }

    fn add_group(
        &mut self,
        first: (u64, Row),
        key: &[Value],
        stream: &mut SortedReader<'_>,
    ) -> Result<(), DiffError> {
        let mut group = vec![first];
        collect_group(stream, key, self.config, &mut group)?;
        if group.len() > self.summary.peak_buffered_rows {
            self.summary.peak_buffered_rows = group.len();
        }
        self.check_duplicates(&[], &group)?;
        for (_, row) in group {
            self.added(row)?;
        }
        Ok(())
    }

    fn process(
        &mut self,
        left: (u64, Row),
        right: (u64, Row),
        left_stream: &mut SortedReader<'_>,
        right_stream: &mut SortedReader<'_>,
    ) -> Result<(), DiffError> {
        let left_key = get_key(&left.1, self.config)?;
        let right_key = get_key(&right.1, self.config)?;
        let mut left_group = vec![left];
        let mut right_group = vec![right];
        collect_group(left_stream, &left_key, self.config, &mut left_group)?;
        collect_group(right_stream, &right_key, self.config, &mut right_group)?;

        let max_group = left_group.len().max(right_group.len());
        if max_group > self.summary.peak_buffered_rows {
            self.summary.peak_buffered_rows = max_group;
        }

        self.check_duplicates(&left_group, &right_group)?;

        let max = left_group.len().max(right_group.len());
        for i in 0..max {
            self.process_pair(left_group.get(i), right_group.get(i))?;
        }
        Ok(())
    }

    fn check_duplicates(
        &self,
        left_group: &[(u64, Row)],
        right_group: &[(u64, Row)],
    ) -> Result<(), DiffError> {
        if self.config.duplicates == Duplicates::Error {
            if left_group.len() > 1 {
                return Err(DiffError::DuplicateKey {
                    side: Side::Left,
                    line: left_group[1].0,
                });
            }
            if right_group.len() > 1 {
                return Err(DiffError::DuplicateKey {
                    side: Side::Right,
                    line: right_group[1].0,
                });
            }
        }
        Ok(())
    }

    fn process_pair(
        &mut self,
        left: Option<&(u64, Row)>,
        right: Option<&(u64, Row)>,
    ) -> Result<(), DiffError> {
        match (left, right) {
            (Some(l), Some(r)) => {
                let fields = compute_changed_fields(&l.1, &r.1, self.config);
                if fields.is_empty() {
                    self.summary.matched += 1;
                } else {
                    self.summary.changed += 1;
                    (self.sink)(Change::Changed {
                        left: l.1.clone(),
                        right: r.1.clone(),
                        fields,
                    })?;
                }
            }
            (Some(l), None) => self.removed(l.1.clone())?,
            (None, Some(r)) => self.added(r.1.clone())?,
            (None, None) => {}
        }
        Ok(())
    }
}

fn collect_group(
    stream: &mut SortedReader<'_>,
    key: &[Value],
    config: &DiffConfig,
    group: &mut Vec<(u64, Row)>,
) -> Result<(), DiffError> {
    loop {
        let same_key = match stream.peek()? {
            Some((_, row)) => {
                let next_key = get_key(row, config)?;
                compare_key_vectors(&next_key, key, config)? == Ordering::Equal
            }
            None => false,
        };
        if !same_key {
            break;
        }
        if let Some(item) = stream.next(config)? {
            group.push(item);
        }
    }
    Ok(())
}

fn get_key(row: &Row, config: &DiffConfig) -> Result<Vec<Value>, DiffError> {
    let mut key = Vec::with_capacity(config.keys.len());
    for key_spec in &config.keys {
        let value = extract_value(row, key_spec, config.format)?;
        key.push(value);
    }
    Ok(key)
}

fn extract_value(row: &Row, key_spec: &KeySpec, format: Format) -> Result<Value, DiffError> {
    match format {
        Format::Csv => row
            .get(&key_spec.column)
            .cloned()
            .ok_or_else(|| DiffError::Parse(format!("column '{}' not found", key_spec.column))),
        Format::JsonLines => get_by_pointer_in_map(row, &key_spec.column)
            .cloned()
            .ok_or_else(|| {
                DiffError::Parse(format!("JSON pointer '{}' not found", key_spec.column))
            }),
    }
}

fn get_by_pointer_in_map<'a>(map: &'a Map<String, Value>, pointer: &str) -> Option<&'a Value> {
    let segments = pointer_segments(pointer);
    let (root, rest) = segments.split_first()?;
    let mut current: &Value = map.get(root)?;
    for seg in rest {
        current = match current {
            Value::Object(obj) => obj.get(seg)?,
            Value::Array(arr) => arr.get(seg.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// Splits a JSON Pointer into its unescaped reference tokens (RFC 6901).
///
/// A pointer that does not start with `/` has no tokens, so it matches no field.
fn pointer_segments(pointer: &str) -> Vec<String> {
    let Some(tokens) = pointer.strip_prefix('/') else {
        return Vec::new();
    };
    tokens
        .split('/')
        .map(|token| token.replace("~1", "/").replace("~0", "~"))
        .collect()
}

fn compare_key_vectors(
    a: &[Value],
    b: &[Value],
    config: &DiffConfig,
) -> Result<Ordering, DiffError> {
    for (i, key_spec) in config.keys.iter().enumerate() {
        if i >= a.len() || i >= b.len() {
            return Err(DiffError::Parse("key vector length mismatch".to_string()));
        }
        let cmp = compare_values(&a[i], &b[i], key_spec.order)?;
        if cmp != Ordering::Equal {
            return Ok(cmp);
        }
    }
    Ok(Ordering::Equal)
}

fn compare_values(a: &Value, b: &Value, order: KeyOrder) -> Result<Ordering, DiffError> {
    match order {
        KeyOrder::Bytes => Ok(
            compare_numbers(a, b).unwrap_or_else(|| value_to_string(a).cmp(&value_to_string(b)))
        ),
        KeyOrder::CaseInsensitive => Ok(compare_numbers(a, b).unwrap_or_else(|| {
            value_to_string(a)
                .to_lowercase()
                .cmp(&value_to_string(b).to_lowercase())
        })),
        KeyOrder::Numeric => {
            if let (Value::Number(_), Value::Number(_)) = (a, b)
                && let Some(ord) = compare_numbers(a, b)
            {
                return Ok(ord);
            }
            if let (Some(ia), Some(ib)) = (value_as_integer(a), value_as_integer(b)) {
                return Ok(ia.cmp(&ib));
            }
            let na = value_to_f64(a)?;
            let nb = value_to_f64(b)?;
            Ok(na.partial_cmp(&nb).unwrap_or(Ordering::Equal))
        }
    }
}

fn compare_numbers(a: &Value, b: &Value) -> Option<Ordering> {
    if let (Value::Number(na), Value::Number(nb)) = (a, b) {
        return compare_json_numbers(na, nb);
    }
    None
}

fn compare_json_numbers(na: &Number, nb: &Number) -> Option<Ordering> {
    if na == nb {
        return Some(Ordering::Equal);
    }
    if let (Some(a), Some(b)) = (na.as_i64(), nb.as_i64()) {
        return Some(a.cmp(&b));
    }
    if let (Some(a), Some(b)) = (na.as_u64(), nb.as_u64()) {
        return Some(a.cmp(&b));
    }
    if let (Some(a), Some(b)) = (na.as_i64(), nb.as_u64()) {
        if a < 0 {
            return Some(Ordering::Less);
        }
        return Some(u64::try_from(a).ok()?.cmp(&b));
    }
    if let (Some(a), Some(b)) = (na.as_u64(), nb.as_i64()) {
        if b < 0 {
            return Some(Ordering::Greater);
        }
        return Some(a.cmp(&u64::try_from(b).ok()?));
    }
    let fa = na.as_f64()?;
    let fb = nb.as_f64()?;
    Some(fa.partial_cmp(&fb).unwrap_or(Ordering::Equal))
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        Value::Array(_) | Value::Object(_) => serde_json::to_string(v).unwrap_or_default(),
    }
}

/// Reads integer text exactly; `f64` would make large neighbouring keys equal.
fn value_as_integer(v: &Value) -> Option<i128> {
    match v {
        Value::Number(n) => n
            .as_i64()
            .map(i128::from)
            .or_else(|| n.as_u64().map(i128::from)),
        Value::String(s) => {
            // `12.0` is the integer 12, so that it orders like `12`.
            let whole = match s.split_once('.') {
                Some((whole, zeros)) if !zeros.is_empty() && zeros.bytes().all(|b| b == b'0') => {
                    whole
                }
                _ => s,
            };
            whole.parse().ok()
        }
        _ => None,
    }
}

fn value_to_f64(v: &Value) -> Result<f64, DiffError> {
    let number = match v {
        Value::Number(n) => n
            .as_f64()
            .ok_or_else(|| DiffError::Parse("numeric value out of range".to_string())),
        Value::String(s) => s
            .parse::<f64>()
            .map_err(|e| DiffError::Parse(format!("cannot parse '{s}' as number: {e}"))),
        _ => Err(DiffError::Parse("value is not numeric".to_string())),
    }?;
    if number.is_nan() {
        return Err(DiffError::Parse(
            "a numeric key must not be NaN: it has no order".to_string(),
        ));
    }
    Ok(number)
}

fn value_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse::<f64>().ok().filter(|number| number.is_finite()),
        _ => None,
    }
}

fn json_values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(_), Value::Number(_)) => {
            compare_numbers(left, right) == Some(Ordering::Equal)
        }
        (Value::Array(la), Value::Array(ra)) => {
            la.len() == ra.len() && la.iter().zip(ra).all(|(a, b)| json_values_equal(a, b))
        }
        (Value::Object(lm), Value::Object(rm)) => {
            lm.len() == rm.len()
                && lm
                    .iter()
                    .all(|(k, lv)| rm.get(k).is_some_and(|rv| json_values_equal(lv, rv)))
        }
        _ => left == right,
    }
}

fn values_equal(left: &Value, right: &Value, tolerance: Option<f64>) -> bool {
    if let Some(tol) = tolerance
        && let (Some(lf), Some(rf)) = (value_as_f64(left), value_as_f64(right))
    {
        return (lf - rf).abs() <= tol;
    }
    json_values_equal(left, right)
}

fn compute_changed_fields(left: &Row, right: &Row, config: &DiffConfig) -> Vec<String> {
    let key_set: HashSet<&str> = config.keys.iter().map(|k| k.column.as_str()).collect();
    let ignore_set: HashSet<&str> = config.ignore.iter().map(String::as_str).collect();

    let mut fields = Vec::new();
    // Ordered, so that the same input always gives the same output.
    let mut all_keys = BTreeSet::new();
    for k in left.keys() {
        all_keys.insert(k.clone());
    }
    for k in right.keys() {
        all_keys.insert(k.clone());
    }

    for field in all_keys {
        if ignore_set.contains(field.as_str()) {
            continue;
        }
        if config.format == Format::Csv && key_set.contains(field.as_str()) {
            continue;
        }

        let rel_paths: Vec<Vec<String>> = if config.format == Format::JsonLines {
            config
                .keys
                .iter()
                .filter_map(|k| {
                    let mut segments = pointer_segments(&k.column).into_iter();
                    let root = segments.next()?;
                    if root == field {
                        Some(segments.collect())
                    } else {
                        None
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        if config.format == Format::JsonLines && rel_paths.iter().any(Vec::is_empty) {
            // This top-level field is exactly a key pointer.
            continue;
        }

        let equal = match (left.get(&field), right.get(&field)) {
            (Some(l), Some(r)) => {
                let tolerance = config.tolerance.get(&field).copied();
                if config.format == Format::JsonLines && !rel_paths.is_empty() {
                    let masked_left = mask_paths(l, &rel_paths);
                    let masked_right = mask_paths(r, &rel_paths);
                    values_equal(&masked_left, &masked_right, tolerance)
                } else {
                    values_equal(l, r, tolerance)
                }
            }
            _ => false,
        };
        if !equal {
            fields.push(field);
        }
    }
    fields
}

fn mask_paths(value: &Value, paths: &[Vec<String>]) -> Value {
    let mut masked = value.clone();
    for path in paths {
        mask_path(&mut masked, path);
    }
    masked
}

fn mask_path(value: &mut Value, path: &[String]) {
    if path.is_empty() {
        *value = Value::Null;
        return;
    }
    match value {
        Value::Object(map) => {
            if let Some(child) = map.get_mut(&path[0]) {
                mask_path(child, &path[1..]);
            }
        }
        Value::Array(arr) => {
            if let Ok(index) = path[0].parse::<usize>()
                && let Some(child) = arr.get_mut(index)
            {
                mask_path(child, &path[1..]);
            }
        }
        _ => {}
    }
}
