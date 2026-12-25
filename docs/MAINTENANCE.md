# Maintenance Runner (`docs/MAINTENANCE.md`)

`brain maintenance` executes deterministic, one-shot maintenance without a background daemon (`brain-storage::maintenance::MaintenanceRunner`).

## Commands
- `brain maintenance status` — Show policy path, last run summary, and bounded history count (max 50 entries).
- `brain maintenance plan` — Dry-run weekly maintenance preview.
- `brain maintenance run --daily|--weekly|--monthly [--dry-run]` — Execute cadence checks with cross-process locking.
- `brain maintenance report` — Display the latest persisted maintenance report.
- `brain maintenance schedule [--dry-run] [--confirm]` — Preview or install opt-in systemd user timers.
- `brain maintenance disable --confirm` — Disable and remove managed systemd user timers.
