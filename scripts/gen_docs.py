#!/usr/bin/env python3
"""Generate and verify authoritative CLI & MCP reference docs from source + binary."""

import argparse
import os
import pathlib
import re
import subprocess
import sys


ROOT = pathlib.Path(__file__).resolve().parent.parent
MCP_RS = ROOT / "crates/brain-cli/src/mcp.rs"
CLI_OUT = ROOT / "docs/reference/cli.md"
MCP_OUT = ROOT / "docs/reference/mcp.md"


def find_brain_bin() -> str:
    env_bin = os.environ.get("BRAIN_BIN")
    if env_bin and pathlib.Path(env_bin).is_file():
        return env_bin
    for candidate in [
        ROOT / "target/release/brain",
        ROOT / "target/debug/brain",
    ]:
        if candidate.is_file():
            return str(candidate)
    raise FileNotFoundError(
        "No compiled brain binary found in target/release/brain or target/debug/brain"
    )


def run_help(bin_path: str, args: list[str]) -> str:
    env = os.environ.copy()
    env["HOME"] = "/home/user"
    env.pop("BRAIN_VAULT", None)
    env.pop("BRAIN_STATE_DIR", None)
    out = subprocess.check_output([bin_path, *args, "--help"], env=env, text=True)
    return out.replace("/home/user", "~").rstrip()


def generate_cli_md(bin_path: str) -> str:
    top_help = run_help(bin_path, [])
    commands: list[tuple[str, str]] = []
    in_cmds = False
    for line in top_help.splitlines():
        if line.strip() == "Commands:":
            in_cmds = True
            continue
        if in_cmds:
            if not line.strip():
                break
            m = re.match(r"^\s{2}([a-z0-9-]+)\s+(.*)$", line)
            if m and m.group(1) != "help":
                commands.append((m.group(1), m.group(2).strip()))

    parts = [
        "# CLI Reference",
        "",
        "> Auto-generated from `brain --help` by `scripts/gen_docs.py`. Do not edit manually.",
        "",
        "## Global Usage",
        "",
        "```text",
        top_help,
        "```",
        "",
        "## Exit Codes",
        "",
        "| Code | Meaning |",
        "|---|---|",
        "| `0` | Success |",
        "| `1` | General / I/O / internal error |",
        "| `2` | Invalid input or missing `--confirm` |",
        "| `3` | Read-only / capability / path-traversal / symlink-escape violation |",
        "| `4` | Revision conflict, external conflict, or not found |",
        "",
        "## Subcommands",
        "",
    ]

    for cmd, summary in commands:
        sub_help = run_help(bin_path, [cmd])
        parts.extend(
            [
                f"### `brain {cmd}`",
                "",
                f"{summary}",
                "",
                "```text",
                sub_help,
                "```",
                "",
            ]
        )
    return "\n".join(parts).rstrip() + "\n"


def generate_mcp_md() -> str:
    src = MCP_RS.read_text()

    # Parse profiles
    profiles: dict[str, list[str]] = {}
    prof_block = re.search(
        r"pub fn allows_tool\(self, name: &str\) -> bool \{(.*?)\n    \}", src, re.S
    )
    if prof_block:
        for pname in ["Core", "Development", "Learning", "Skills"]:
            m = re.search(
                rf"Self::{pname}\s*=>\s*matches!\((.*?)\)", prof_block.group(1), re.S
            )
            if m:
                profiles[pname.lower()] = re.findall(
                    r'"(brain_[a-z0-9_]+)"', m.group(1)
                )

    # Parse parameter structs
    structs: dict[str, list[tuple[str, str]]] = {}
    for sname, body in re.findall(r"pub struct (\w+Params)\s*\{(.*?)\n\}", src, re.S):
        fields = []
        for fname, ftype in re.findall(r"pub (\w+):\s*([^,\n]+)", body):
            fields.append((fname, ftype.strip()))
        structs[sname] = fields

    # Parse #[tool(...)] definitions
    tool_pattern = re.compile(
        r"#\[tool\((.*?)\)\]\s*async fn\s+(\w+)\s*\((.*?)\)\s*->\s*Result<CallToolResult",
        re.S,
    )
    tools: list[dict] = []
    for meta, fn_name, sig in tool_pattern.findall(src):
        name_m = re.search(r'name\s*=\s*"([^"]+)"', meta)
        desc_m = re.search(r'description\s*=\s*"([^"]+)"', meta)
        param_m = re.search(r"Parameters<(\w+)>", sig)
        tname = name_m.group(1) if name_m else fn_name
        tdesc = desc_m.group(1) if desc_m else ""
        ptype = param_m.group(1) if param_m else None
        tools.append(
            {
                "name": tname,
                "description": tdesc,
                "param_type": ptype,
                "fields": structs.get(ptype, []) if ptype else [],
            }
        )

    all_names = [t["name"] for t in tools]
    profiles["full"] = all_names

    parts = [
        "# MCP Tools & Profiles Reference",
        "",
        "> Auto-generated from `crates/brain-cli/src/mcp.rs` by `scripts/gen_docs.py`. Do not edit manually.",
        "",
        f"Total registered MCP tools: **{len(tools)}**.",
        "",
        "## Profiles",
        "",
        "| Profile | Tool Count | Intended Use |",
        "|---|---|---|",
        f"| `core` | {len(profiles.get('core', []))} | Lean search, recall, context, checkpoint/resume, project, health, remember/update |",
        f"| `development` | {len(profiles.get('development', []))} | Daily coding: core read + tasks, sessions, handovers, learning, feedback |",
        f"| `learning` | {len(profiles.get('learning', []))} | Learning candidate submission, feedback, conflicts, review |",
        f"| `skills` | {len(profiles.get('skills', []))} | Universal skill discovery, inspection, recommendation, workflows |",
        f"| `full` | {len(profiles.get('full', []))} | All {len(tools)} tools (default when `--profile` is omitted) |",
        "",
        "Start the server over stdio:",
        "",
        "```bash",
        "brain serve --read-only --profile core",
        "brain serve --read-only --profile development",
        "brain serve --read-only --profile full",
        "```",
        "",
        "## Tool Catalog",
        "",
        "| Tool | Profiles | Parameters | Description |",
        "|---|---|---|---|",
    ]

    for t in tools:
        in_profs = [
            p
            for p in ["core", "development", "learning", "skills", "full"]
            if t["name"] in profiles.get(p, [])
        ]
        if t["fields"]:
            pstr = ", ".join(f"`{fn}`" for fn, _ in t["fields"])
        else:
            pstr = "*(none)*"
        desc = t["description"].replace("|", "\\|")
        parts.append(f"| `{t['name']}` | {', '.join(in_profs)} | {pstr} | {desc} |")

    parts.extend(
        [
            "",
            "## Authorization & Error Handling",
            "",
            "- `--read-only` (default in harness adapters) sets `CapabilityScope::Read` and rejects all mutating tools.",
            "- Operational mutations (`brain_session_start`, `brain_checkpoint`, `brain_task_claim`, `brain_task_update`, `brain_handoff`, `brain_handoff_accept`) require `operational-write` and valid server-bound session (`sbt_…`) / handover (`hot_…`) tokens.",
            "- Learning mutations (`brain_learn`, `brain_memory_feedback`, `brain_memory_review`) require `candidate-memory-write` and bind to the server's pinned project directory.",
            "- Direct vault note writes (`brain_remember`, `brain_update`) require `trusted-memory-write` and are not granted to ordinary harness registrations.",
            "- Responses are capped at `32,000` characters (`MAX_MCP_RESPONSE_CHARS`), and retrieved text is sanitized.",
            "",
        ]
    )
    return "\n".join(parts)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--check", action="store_true", help="Verify docs match generated output"
    )
    args = parser.parse_args()

    bin_path = find_brain_bin()
    cli_md = generate_cli_md(bin_path)
    mcp_md = generate_mcp_md()

    if args.check:
        ok = True
        for path, expected in [(CLI_OUT, cli_md), (MCP_OUT, mcp_md)]:
            if not path.exists() or path.read_text() != expected:
                print(f"OUT OF DATE: {path.relative_to(ROOT)}", file=sys.stderr)
                ok = False
        if not ok:
            print("Run: python3 scripts/gen_docs.py", file=sys.stderr)
            return 1
        print("OK: CLI and MCP references match implementation.")
        return 0

    CLI_OUT.parent.mkdir(parents=True, exist_ok=True)
    CLI_OUT.write_text(cli_md)
    MCP_OUT.write_text(mcp_md)
    print(f"Generated {CLI_OUT.relative_to(ROOT)} and {MCP_OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
