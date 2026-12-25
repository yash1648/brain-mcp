# Reliability & Concurrency (`docs/RELIABILITY.md`)

- **Cross-process locking**: `FileLock::acquire_exclusive` uses `fs4::FileExt::try_lock` with a bounded 5-second timeout (`10ms` backoff), returning `StorageError::Lock` instead of deadlocking indefinitely.
- **Atomic writes**: `atomic_write` writes to a `NamedTempFile` in the target directory, calls `file.sync_all()`, `persist()`s over the target, and issues a best-effort parent directory `sync_all()`. Note: OS/filesystem/disk write caches mean power-loss durability is bounded by host kernel and hardware guarantees.
- **Cooperative task ownership**: Tasks use monotonic `ownership_generation` fencing tokens and `revision` checks; stale owners are rejected.
- **No duplicate promotion / double acceptance**: Enforced via exclusive file lock + state-transition validation.
