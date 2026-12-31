# Streaming differ with bounded memory

Status: accepted (generated, pending human review)

## Context

Need to compare large sorted files (>50M rows) without loading them into memory.

## Decision

Implement a streaming algorithm that reads one row at a time per side, groups duplicates only when keys match, and uses external merge sort for pre-sorting files if needed.

## Consequences

Memory usage is bounded by the size of the largest duplicate group; for typical unique keys, peak buffered rows is 1 per side. Requires input to be sorted; unsorted input is detected with line numbers. External sort uses temporary files that are cleaned up.
