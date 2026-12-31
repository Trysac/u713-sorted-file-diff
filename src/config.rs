use std::collections::HashMap;

/// How keys should be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOrder {
    /// Byte-wise string comparison.
    Bytes,
    /// Numeric comparison: integers exactly, everything else as `f64`. Beyond 2^53, do not mix
    /// integers with fractions or exponents in one key, because `f64` rounds the latter.
    Numeric,
    /// Case-insensitive string comparison.
    CaseInsensitive,
}

/// Specification of one key column and its comparison order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySpec {
    /// Column name (CSV) or JSON pointer (JSONL), e.g. "/user/id".
    pub column: String,
    /// How to order this key.
    pub order: KeyOrder,
}

/// Input format of the files being compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Comma-separated values (RFC 4180).
    Csv,
    /// JSON Lines (one JSON object per line).
    JsonLines,
}

/// How to handle duplicate keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duplicates {
    /// Return an error on duplicate keys (default).
    Error,
    /// Pair duplicate rows in order of appearance.
    PairInOrder,
}

/// Configuration for the differ.
#[derive(Debug, Clone)]
pub struct DiffConfig {
    /// Input format.
    pub format: Format,
    /// Key columns/pointers and their orders.
    pub keys: Vec<KeySpec>,
    /// Fields to ignore when comparing rows.
    pub ignore: Vec<String>,
    /// Tolerance for numeric fields (absolute difference).
    pub tolerance: HashMap<String, f64>,
    /// Duplicate key handling.
    pub duplicates: Duplicates,
}

impl DiffConfig {
    /// Create a configuration for CSV input.
    #[must_use]
    pub fn csv() -> Self {
        Self {
            format: Format::Csv,
            keys: Vec::new(),
            ignore: Vec::new(),
            tolerance: HashMap::new(),
            duplicates: Duplicates::Error,
        }
    }

    /// Create a configuration for JSON Lines input.
    #[must_use]
    pub fn jsonl() -> Self {
        Self {
            format: Format::JsonLines,
            keys: Vec::new(),
            ignore: Vec::new(),
            tolerance: HashMap::new(),
            duplicates: Duplicates::Error,
        }
    }

    /// Add a key column with default [`KeyOrder::Bytes`].
    #[must_use]
    pub fn key(mut self, column: &str) -> Self {
        self.keys.push(KeySpec {
            column: column.to_string(),
            order: KeyOrder::Bytes,
        });
        self
    }

    /// Add a key column with a specific order.
    #[must_use]
    pub fn key_with_order(mut self, column: &str, order: KeyOrder) -> Self {
        self.keys.push(KeySpec {
            column: column.to_string(),
            order,
        });
        self
    }

    /// Add a field to ignore during comparison.
    #[must_use]
    pub fn ignore(mut self, column: &str) -> Self {
        self.ignore.push(column.to_string());
        self
    }

    /// Set a numeric tolerance for a field.
    #[must_use]
    pub fn tolerance(mut self, column: &str, tolerance: f64) -> Self {
        self.tolerance.insert(column.to_string(), tolerance);
        self
    }

    /// Set duplicate key handling.
    #[must_use]
    pub fn duplicates(mut self, mode: Duplicates) -> Self {
        self.duplicates = mode;
        self
    }
}
