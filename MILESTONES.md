# Append-only KV store milestones

Blueprint for building an append-only key-value store (inspired by Bitcask / Riak).
Build in any language (Python, Go, Rust, TypeScript, C). Work through these in
order; a milestone is done when its checks pass and you can explain the database
idea it demonstrates.

## Milestone 1: Basic Append-Only Log

Start with a single file `data.db`.

- `set(key, value)`: Append a record to the end of `data.db` and `flush()` / `fsync()`.
- `get(key)`: Scan `data.db` from start to finish and return the last value seen for
  `key` (newer writes override older ones).
- `delete(key)`: Append a special tombstone marker for `key` (e.g., a `TOMBSTONE`
  flag or value = null). When `get(key)` sees a tombstone last, return "not found".

What you learn: why append-only writes are fast (sequential I/O, no random disk
seeks) and why `get()` without an index is O(N).

## Milestone 2: In-Memory Hash Index (O(1) Reads)

Scanning the whole file on every read is too slow. Keep an in-memory map:

    index: Map<key, { offset: int, size: int }>

- On `set(key, value)`:
  1. Note the current file byte offset (`offset = file.size()`).
  2. Append the record and flush.
  3. Update `index[key] = { offset, size }`.
- On `delete(key)`:
  1. Append the tombstone record.
  2. Remove `key` from `index`.
- On `get(key)`:
  1. Look up `{ offset, size }` in `index`.
  2. `seek(offset)` in `data.db` and read `size` bytes directly.
- On startup: replay `data.db` from byte 0 to the end to rebuild `index` in memory.

What you learn: how real databases trade a bit of RAM for O(1) point lookups, and
why startup takes time proportional to log size.

## Milestone 3: Binary Record Format + Checksums

Text lines break if a value contains `\n`. Switch to a binary frame per record:

    [ crc32 (4B) | timestamp (8B) | key_len (4B) | val_len (4B) | tombstone (1B) | key bytes | value bytes ]

- On read, compute CRC32 over the payload and verify it matches the stored crc32.
- If the process crashed mid-write and left a partial/corrupted tail record during
  startup replay, detect the bad CRC/EOF and truncate/ignore the incomplete tail.

What you learn: framing, endianness, and crash-safety / partial-write detection.

## Milestone 4: Log Compaction & Segment Files

An append-only log grows forever even if you overwrite/delete keys.

- Split the log into segments (e.g., rotate to `seg_0002.db` once `seg_0001.db`
  hits 1 MB).
- Keep one active writable segment and older read-only segments.
- Compaction: periodically read old segments, keep only the latest live value for
  each key (dropping overwritten values and tombstones), write them to a new
  compacted segment, atomically swap/update the in-memory index (now storing
  `{ file_id, offset, size }`), and delete the old segment files.

What you learn: space reclamation, atomic file replacement, and why LSM/Bitcask
engines have write amplification.

## Milestone 5 (Bonus): Concurrency & Hint Files

- Concurrency: allow multiple concurrent readers while serializing writers with a
  mutex.
- Hint files: during compaction, also write a small `seg_0001.hint` file
  containing `(key, offset, size)` without the values so startup rebuilds the
  index 10x faster.

## Suggested Tests to Write

1. Overwrite & Delete: `set("a", "1")` → `set("a", "2")` → `get("a") == "2"` →
   `delete("a")` → `get("a") == None`.
2. Persistence: write 100 keys, close/recreate your DB instance, verify all 100
   keys still return the right values.
3. Crash simulation: truncate the last few bytes of `data.db` manually, restart,
   and verify it recovers cleanly without crashing.
4. Compaction: overwrite the same key 10,000 times, run compaction, verify file
   size drops dramatically and data is intact.
