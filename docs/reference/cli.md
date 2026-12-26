# CLI Reference

> Auto-generated from `brain --help` by `scripts/gen_docs.py`. Do not edit manually.

## Global Usage

```text
Universal local-first Second Brain CLI & MCP server

Usage: brain [OPTIONS] <COMMAND>

Commands:
  init         Initialize vault (if missing), state directory, and SQLite migrations
  doctor       Inspect vault, index, and 6-harness compatibility
  status       Show vault and derived SQLite index status
  index        Incrementally index (or rebuild) the vault into SQLite FTS5
  search       Search notes using FTS5 with filters and ripgrep fallback
  recall       Recall a specific note by vault-relative path or id
  remember     Create a new canonical Markdown memory note
  update       Update an existing memory note with optimistic revision check
  context      Assemble token-budgeted context for the current project
  checkpoint   Save an atomic per-session checkpoint
  resume       Resume latest (or specific) session checkpoint and evaluate live drift
  backup       Create and verify a BLAKE3-manifested vault + operational state backup
  restore      Verify and restore a backup (dry-run by default; requires --confirm to mutate)
  benchmark    Run quick in-process indexing and search latency benchmark
  serve        Start the MCP stdio server
  models       Manage local embedding models (explicit install/verify only)
  embeddings   Inspect or build incremental chunk embeddings
  graph        Query the derived SQLite relationship graph
  evaluate     Run reproducible retrieval evaluation suite
  self-bin     Manage stable user-local brain executable (~/.local/bin/brain)
  harness      Manage universal harness integrations (AGY, Claude, Codex, OpenCode, Hermes, Pi)
  tasks        List persistent tasks
  task         Manage individual persistent tasks and cooperative leases
  session      Manage persistent harness sessions
  handoff      Manage cross-harness handover packages
  learn        Manage continuous learning candidates
  memory       Memory consolidation, conflicts, duplicates, and staleness
  feedback     Submit retrieval usefulness feedback
  skills       Universal skill registry, compatibility, and synchronization
  maintenance  Deterministic daily/weekly/monthly maintenance and opt-in user timers
  workflows    Declarative engineering workflows
  health       Combined vault, index, and continuous learning health report
  help         Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
  -V, --version                  Print version
```

## Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General / I/O / internal error |
| `2` | Invalid input or missing `--confirm` |
| `3` | Read-only / capability / path-traversal / symlink-escape violation |
| `4` | Revision conflict, external conflict, or not found |

## Subcommands

### `brain init`

Initialize vault (if missing), state directory, and SQLite migrations

```text
Initialize vault (if missing), state directory, and SQLite migrations

Usage: brain init [OPTIONS]

Options:
      --dry-run                  
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --no-starter               
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain doctor`

Inspect vault, index, and 6-harness compatibility

```text
Inspect vault, index, and 6-harness compatibility

Usage: brain doctor [OPTIONS]

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain status`

Show vault and derived SQLite index status

```text
Show vault and derived SQLite index status

Usage: brain status [OPTIONS]

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain index`

Incrementally index (or rebuild) the vault into SQLite FTS5

```text
Incrementally index (or rebuild) the vault into SQLite FTS5

Usage: brain index [OPTIONS]

Options:
      --rebuild                  
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain search`

Search notes using FTS5 with filters and ripgrep fallback

```text
Search notes using FTS5 with filters and ripgrep fallback

Usage: brain search [OPTIONS] <QUERY>

Arguments:
  <QUERY>  

Options:
      --project <PROJECT>          
      --vault <VAULT>              Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --memory-type <MEMORY_TYPE>  
      --state-dir <STATE_DIR>      Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                       Emit structured JSON to stdout
      --tag <TAG>                  
      --read-only                  Enforce read-only mode (reject all mutating operations)
      --status <STATUS>            
      --after <AFTER>              
      --capability <CAPABILITY>    Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
      --before <BEFORE>            
      --exact                      
      --limit <LIMIT>              [default: 10]
      --mode <MODE>                
      --explain                    
  -h, --help                       Print help
```

### `brain recall`

Recall a specific note by vault-relative path or id

```text
Recall a specific note by vault-relative path or id

Usage: brain recall [OPTIONS] <PATH_OR_ID>

Arguments:
  <PATH_OR_ID>  

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain remember`

Create a new canonical Markdown memory note

```text
Create a new canonical Markdown memory note

Usage: brain remember [OPTIONS] --path <PATH> --title <TITLE> --content <CONTENT>

Options:
      --path <PATH>                
      --vault <VAULT>              Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>      Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --title <TITLE>              
      --content <CONTENT>          
      --json                       Emit structured JSON to stdout
      --memory-type <MEMORY_TYPE>  [default: semantic]
      --read-only                  Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>    Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
      --scope <SCOPE>              [default: global]
      --project <PROJECT>          
      --tag <TAGS>                 
      --harness <HARNESS>          
  -h, --help                       Print help
```

### `brain update`

Update an existing memory note with optimistic revision check

```text
Update an existing memory note with optimistic revision check

Usage: brain update [OPTIONS] --path <PATH> --revision <REVISION>

Options:
      --path <PATH>
          
      --vault <VAULT>
          Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --revision <REVISION>
          
      --state-dir <STATE_DIR>
          Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json
          Emit structured JSON to stdout
      --title <TITLE>
          
      --content <CONTENT>
          
      --read-only
          Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>
          Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
      --verification-status <VERIFICATION_STATUS>
          
      --archived <ARCHIVED>
          [possible values: true, false]
  -h, --help
          Print help
```

### `brain context`

Assemble token-budgeted context for the current project

```text
Assemble token-budgeted context for the current project

Usage: brain context [OPTIONS]

Options:
      --cwd <CWD>                
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --objective <OBJECTIVE>    
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --query <QUERY>            
      --max-tokens <MAX_TOKENS>  [default: 2000]
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
      --profile <PROFILE>        
      --budget <BUDGET>          
      --startup                  Compact startup context mode (<= 700 tokens and <= 3000 chars)
  -h, --help                     Print help
```

### `brain checkpoint`

Save an atomic per-session checkpoint

```text
Save an atomic per-session checkpoint

Usage: brain checkpoint [OPTIONS] --harness <HARNESS> --session <SESSION> --objective <OBJECTIVE>

Options:
      --cwd <CWD>                
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --harness <HARNESS>        
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --session <SESSION>        
      --objective <OBJECTIVE>    
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
      --next <NEXT_ACTIONS>      
      --blocker <BLOCKERS>       
      --file <MODIFIED_FILES>    
  -h, --help                     Print help
```

### `brain resume`

Resume latest (or specific) session checkpoint and evaluate live drift

```text
Resume latest (or specific) session checkpoint and evaluate live drift

Usage: brain resume [OPTIONS]

Options:
      --cwd <CWD>                
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --session <SESSION>        
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain backup`

Create and verify a BLAKE3-manifested vault + operational state backup

```text
Create and verify a BLAKE3-manifested vault + operational state backup

Usage: brain backup [OPTIONS]

Options:
      --dest <DEST>              
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --verify <VERIFY>          
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain restore`

Verify and restore a backup (dry-run by default; requires --confirm to mutate)

```text
Verify and restore a backup (dry-run by default; requires --confirm to mutate)

Usage: brain restore [OPTIONS] --from <FROM>

Options:
      --from <FROM>              
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --target <TARGET>          
      --dry-run                  
      --json                     Emit structured JSON to stdout
      --confirm                  
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain benchmark`

Run quick in-process indexing and search latency benchmark

```text
Run quick in-process indexing and search latency benchmark

Usage: brain benchmark [OPTIONS]

Options:
      --query <QUERY>            [default: brain]
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --iterations <ITERATIONS>  [default: 20]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain serve`

Start the MCP stdio server

```text
Start the MCP stdio server

Usage: brain serve [OPTIONS]

Options:
      --profile <PROFILE>        [default: full]
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain models`

Manage local embedding models (explicit install/verify only)

```text
Manage local embedding models (explicit install/verify only)

Usage: brain models [OPTIONS] <COMMAND>

Commands:
  list     
  verify   
  install  
  help     Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain embeddings`

Inspect or build incremental chunk embeddings

```text
Inspect or build incremental chunk embeddings

Usage: brain embeddings [OPTIONS] <COMMAND>

Commands:
  status   
  index    
  rebuild  
  help     Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain graph`

Query the derived SQLite relationship graph

```text
Query the derived SQLite relationship graph

Usage: brain graph [OPTIONS] <COMMAND>

Commands:
  neighbors  
  path       
  stats      
  help       Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain evaluate`

Run reproducible retrieval evaluation suite

```text
Run reproducible retrieval evaluation suite

Usage: brain evaluate [OPTIONS]

Options:
      --real-bge                 
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --model-dir <MODEL_DIR>    
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --split <SPLIT>            
      --dataset <DATASET>        Versioned JSON dataset outside the repository is accepted
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain self-bin`

Manage stable user-local brain executable (~/.local/bin/brain)

```text
Manage stable user-local brain executable (~/.local/bin/brain)

Usage: brain self-bin [OPTIONS] <COMMAND>

Commands:
  status    
  install   
  rollback  
  help      Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain harness`

Manage universal harness integrations (AGY, Claude, Codex, OpenCode, Hermes, Pi)

```text
Manage universal harness integrations (AGY, Claude, Codex, OpenCode, Hermes, Pi)

Usage: brain harness [OPTIONS] <COMMAND>

Commands:
  list       
  inspect    
  plan       
  install    
  status     
  test       
  repair     
  uninstall  
  rollback   
  bootstrap  
  help       Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain tasks`

List persistent tasks

```text
List persistent tasks

Usage: brain tasks [OPTIONS]

Options:
      --project <PROJECT>        
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --cwd <CWD>                
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain task`

Manage individual persistent tasks and cooperative leases

```text
Manage individual persistent tasks and cooperative leases

Usage: brain task [OPTIONS] <COMMAND>

Commands:
  show      
  create    
  claim     
  release   
  block     
  complete  
  help      Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain session`

Manage persistent harness sessions

```text
Manage persistent harness sessions

Usage: brain session [OPTIONS] <COMMAND>

Commands:
  start    
  status   
  list     
  recover  
  help     Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain handoff`

Manage cross-harness handover packages

```text
Manage cross-harness handover packages

Usage: brain handoff [OPTIONS] <COMMAND>

Commands:
  create   
  inspect  
  accept   
  reject   
  help     Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain learn`

Manage continuous learning candidates

```text
Manage continuous learning candidates

Usage: brain learn [OPTIONS] <COMMAND>

Commands:
  submit   
  list     
  inspect  
  verify   
  approve  
  reject   
  promote  
  status   
  help     Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain memory`

Memory consolidation, conflicts, duplicates, and staleness

```text
Memory consolidation, conflicts, duplicates, and staleness

Usage: brain memory [OPTIONS] <COMMAND>

Commands:
  conflicts    
  duplicates   
  stale        
  consolidate  
  history      
  help         Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain feedback`

Submit retrieval usefulness feedback

```text
Submit retrieval usefulness feedback

Usage: brain feedback [OPTIONS] <COMMAND>

Commands:
  submit  
  help    Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain skills`

Universal skill registry, compatibility, and synchronization

```text
Universal skill registry, compatibility, and synchronization

Usage: brain skills [OPTIONS] <COMMAND>

Commands:
  discover   
  list       
  search     
  inspect    
  recommend  
  deps       
  approve    
  sync       
  rollback   
  stats      
  improve    
  help       Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain maintenance`

Deterministic daily/weekly/monthly maintenance and opt-in user timers

```text
Deterministic daily/weekly/monthly maintenance and opt-in user timers

Usage: brain maintenance [OPTIONS] <COMMAND>

Commands:
  status    
  plan      
  run       
  report    
  schedule  
  disable   
  help      Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain workflows`

Declarative engineering workflows

```text
Declarative engineering workflows

Usage: brain workflows [OPTIONS] <COMMAND>

Commands:
  list       
  inspect    
  recommend  
  help       Print this message or the help of the given subcommand(s)

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```

### `brain health`

Combined vault, index, and continuous learning health report

```text
Combined vault, index, and continuous learning health report

Usage: brain health [OPTIONS]

Options:
      --vault <VAULT>            Path to the Obsidian Markdown vault [env: BRAIN_VAULT=] [default: ~/Documents/Brain]
      --state-dir <STATE_DIR>    Override XDG state directory for SQLite index, locks, checkpoints, and backups [env: BRAIN_STATE_DIR=]
      --json                     Emit structured JSON to stdout
      --read-only                Enforce read-only mode (reject all mutating operations)
      --capability <CAPABILITY>  Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
  -h, --help                     Print help
```
