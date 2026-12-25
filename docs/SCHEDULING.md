# User-Local Scheduling (`docs/SCHEDULING.md`)

Brain MCP uses **opt-in systemd user timers** (`~/.config/systemd/user/brain-maintenance-{daily,weekly,monthly}.{service,timer}`), requiring no root privileges and no permanently running Brain daemon.

- **Properties**: `Type=oneshot`, `TimeoutStartSec=120`, `Persistent=false`, `WakeSystem=false`, `RandomizedDelaySec=300` (prevents waking suspended systems).
- **Install**: `brain maintenance schedule --confirm`
- **Preview**: `brain maintenance schedule --dry-run`
- **Disable & Remove**: `brain maintenance disable --confirm`
