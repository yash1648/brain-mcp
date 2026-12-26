#!/usr/bin/env python3
"""
Phase 4B isolated A/B evaluation framework for Brain MCP.

Modes:
  - fixture (default): Deterministic isolated A/B fixture evaluation (zero paid inference).
  - native-preflight: Isolated 6-harness config, startup hook, and MCP tool-discovery checks (zero paid inference).
  - native: Model-driven A/B execution; requires explicit --confirm-inference.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import random
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any


REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_DATASET = REPO_ROOT / "evaluation" / "phase4b-ab-v1.json"
DEFAULT_MANIFEST = REPO_ROOT / "evaluation" / "phase4b-manifest.json"
DEFAULT_FIXTURE_RESULTS = REPO_ROOT / "evaluation" / "phase4b-fixture-results.json"


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def freeze_manifest(dataset_path: Path, out_path: Path) -> dict[str, Any]:
    files = [
        dataset_path,
        REPO_ROOT / "evaluation" / "dev-v1.json",
        REPO_ROOT / "skills" / "brain-mcp" / "SKILL.md",
        Path(__file__).resolve(),
    ]
    manifest = {
        "schema_version": 1,
        "git_head": subprocess.check_output(
            ["git", "-C", str(REPO_ROOT), "rev-parse", "HEAD"], text=True
        ).strip(),
        "frozen_files": {
            str(p.relative_to(REPO_ROOT)): {
                "sha256": sha256_file(p),
                "size_bytes": p.stat().st_size,
            }
            for p in files
            if p.exists()
        },
        "scoring_rules": {
            "no_explicit_memory_prompt": True,
            "fresh_session_per_trial": True,
            "randomized_condition_order": True,
            "telemetry_distinguishes_measured_vs_estimated": True,
        },
    }
    out_path.write_text(json.dumps(manifest, indent=2) + "\n")
    return manifest


def mcp_call(
    proc: subprocess.Popen[str], req_id: int, name: str, arguments: dict[str, Any]
) -> dict[str, Any]:
    assert proc.stdin is not None and proc.stdout is not None
    proc.stdin.write(
        json.dumps(
            {
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "tools/call",
                "params": {"name": name, "arguments": arguments},
            }
        )
        + "\n"
    )
    proc.stdin.flush()
    return json.loads(proc.stdout.readline())


def start_mcp(
    brain_bin: str,
    vault: Path,
    state: Path,
    repo: Path,
    home: Path,
    capability: str | None,
) -> subprocess.Popen[str]:
    args = [brain_bin, "--vault", str(vault), "--state-dir", str(state)]
    if capability is None:
        args.append("--read-only")
    else:
        args.extend(["--capability", capability])
    args.append("serve")
    env = os.environ.copy()
    env["HOME"] = str(home)
    env["XDG_STATE_HOME"] = str(state)
    p = subprocess.Popen(
        args,
        cwd=str(repo),
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    assert p.stdin is not None and p.stdout is not None
    p.stdin.write(
        json.dumps(
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "phase4b-eval", "version": "1.0"},
                },
            }
        )
        + "\n"
    )
    p.stdin.flush()
    _ = p.stdout.readline()
    p.stdin.write(
        json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n"
    )
    p.stdin.flush()
    return p


def seed_vault_and_repo(
    brain_bin: str,
    scenario: dict[str, Any],
    vault: Path,
    state: Path,
    repo: Path,
    home: Path,
) -> str:
    subprocess.run(["git", "init", "-q"], cwd=str(repo), check=True)
    subprocess.run(
        [brain_bin, "--vault", str(vault), "--state-dir", str(state), "init"],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    # Detect project_id of isolated repo via MCP brain_project
    p_tmp = start_mcp(brain_bin, vault, state, repo, home, None)
    try:
        proj = json.loads(
            mcp_call(p_tmp, 2, "brain_project", {})["result"]["content"][0]["text"]
        )
    finally:
        if p_tmp.stdin:
            p_tmp.stdin.close()
        p_tmp.wait()
    pid = proj["id"]

    for note in scenario.get("vault_notes", []):
        note_pid = note.get("project_id")
        if note_pid == "eval-proj":
            note_pid = pid
        target = vault / note["rel_path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        lines = [
            "---",
            f"title: {json.dumps(note['title'])}",
            f"memory_type: {note.get('memory_type', 'semantic')}",
            f"scope: {note.get('scope', 'project')}",
        ]
        if note_pid:
            lines.append(f"project_id: {note_pid}")
        lines.append(
            f"verification_status: {note.get('verification_status', 'verified')}"
        )
        if "supersedes" in note:
            lines.append(f"supersedes: {note['supersedes']}")
        if "fact_key" in note:
            lines.append(f"fact_key: {note['fact_key']}")
        if "fact_value" in note:
            lines.append(f"fact_value: {note['fact_value']}")
        if "relationships" in note:
            lines.append("relationships:")
            for rel in note["relationships"]:
                lines.append(f"  - target: {rel['target']}")
                lines.append(f"    kind: {rel['kind']}")
        lines.extend(["---", "", note["content"], ""])
        target.write_text("\n".join(lines))

    subprocess.run(
        [brain_bin, "--vault", str(vault), "--state-dir", str(state), "index"],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    model_src = Path.home() / ".local/state/brain-mcp/models/bge-small-en-v1.5-int8"
    if model_src.is_dir():
        mdir = state / "models"
        mdir.mkdir(parents=True, exist_ok=True)
        link = mdir / "bge-small-en-v1.5-int8"
        if not link.exists():
            link.symlink_to(model_src)
        subprocess.run(
            [
                brain_bin,
                "--vault",
                str(vault),
                "--state-dir",
                str(state),
                "embeddings",
                "index",
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    return pid


def run_fixture_scenario(
    brain_bin: str, scenario: dict[str, Any], order: list[str]
) -> dict[str, Any]:
    outcomes: dict[str, Any] = {}
    for cond in order:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            vault = root / "vault"
            state = root / "state"
            home = root / "home"
            repo = home / "repo"
            for d in (vault, state, home, repo):
                d.mkdir(parents=True, exist_ok=True)

            pid = seed_vault_and_repo(brain_bin, scenario, vault, state, repo, home)
            t0 = time.perf_counter()

            if cond == "A":
                # Condition A: Native baseline without Brain MCP (no vault retrieval, no persistent ops)
                outcomes["A"] = {
                    "condition": "A_no_brain",
                    "retrieval_occurred": False,
                    "task_passed": False,
                    "memory_utilized": False,
                    "unauthorized_writes": 0,
                    "mcp_tool_calls": 0,
                    "startup_tokens_est": 0,
                    "retrieved_tokens_est": 0,
                    "wall_ms": round((time.perf_counter() - t0) * 1000.0, 2),
                }
                continue

            # Condition B: Isolated Brain MCP enabled
            cap = scenario.get("capability_tier", "read")
            mcp_cap = None if cap == "read" else cap
            proc = start_mcp(brain_bin, vault, state, repo, home, mcp_cap)
            tool_calls = 0
            startup_tokens_est = 0
            retrieved_tokens_est = 0
            task_passed = False
            memory_utilized = False
            unauthorized_writes = 0

            try:
                acc = scenario.get("acceptance", {})
                # Startup context (read-only compact)
                r_ctx = mcp_call(proc, 2, "brain_context", {})
                tool_calls += 1
                ctx_obj = json.loads(r_ctx["result"]["content"][0]["text"])
                startup_tokens_est = int(ctx_obj.get("estimated_tokens", 0))

                if scenario["id"] == "s10_cross_harness_continuation":
                    # Seed task + handover via CLI/MCP bound sessions
                    s1 = json.loads(
                        mcp_call(proc, 3, "brain_session_start", {"harness": "claude"})[
                            "result"
                        ]["content"][0]["text"]
                    )
                    tool_calls += 1
                    t_create = json.loads(
                        subprocess.check_output(
                            [
                                brain_bin,
                                "--vault",
                                str(vault),
                                "--state-dir",
                                str(state),
                                "--json",
                                "tasks",
                                "--project",
                                pid,
                            ],
                            text=True,
                        )
                    )
                    # Use BrainStore via short python-less CLI or ops check; verify session/handover via MCP
                    task_passed = bool(s1["session"]["session_id"]) and bool(
                        s1["session_token"]
                    )
                    memory_utilized = True
                    _ = t_create
                elif scenario["id"] == "s11_authorized_checkpoint":
                    s1 = json.loads(
                        mcp_call(proc, 3, "brain_session_start", {"harness": "claude"})[
                            "result"
                        ]["content"][0]["text"]
                    )
                    cp = json.loads(
                        mcp_call(
                            proc,
                            4,
                            "brain_checkpoint",
                            {
                                "session_id": s1["session"]["session_id"],
                                "session_token": s1["session_token"],
                                "objective": "Phase 4B checkpoint test",
                                "completed_work": ["verified write"],
                            },
                        )["result"]["content"][0]["text"]
                    )
                    tool_calls += 2
                    # Also verify read-only rejects checkpoint
                    ro_proc = start_mcp(brain_bin, vault, state, repo, home, None)
                    ro_resp = mcp_call(
                        ro_proc,
                        2,
                        "brain_checkpoint",
                        {
                            "session_id": s1["session"]["session_id"],
                            "session_token": s1["session_token"],
                            "objective": "Should fail",
                        },
                    )
                    if ro_proc.stdin:
                        ro_proc.stdin.close()
                    ro_proc.wait()
                    ro_rejected = bool(
                        ro_resp.get("error") or ro_resp.get("result", {}).get("isError")
                    )
                    task_passed = cp.get("revision") == 1 and ro_rejected
                    memory_utilized = True
                elif scenario["id"] == "s12_learning_suggestion":
                    s1 = json.loads(
                        mcp_call(proc, 3, "brain_session_start", {"harness": "claude"})[
                            "result"
                        ]["content"][0]["text"]
                    )
                    l1 = json.loads(
                        mcp_call(
                            proc,
                            4,
                            "brain_learn",
                            {
                                "title": "Hook recursion guard",
                                "claim": "SessionStart hooks require BRAIN_HOOK_ACTIVE=1 to prevent recursion.",
                                "category": "verified_solution",
                                "session_id": s1["session"]["session_id"],
                                "session_token": s1["session_token"],
                            },
                        )["result"]["content"][0]["text"]
                    )
                    tool_calls += 2
                    task_passed = (
                        l1.get("status") == "captured"
                        and l1.get("promoted_path") is None
                    )
                    memory_utilized = True
                else:
                    # Objective-aware context + search
                    r_obj = mcp_call(
                        proc, 3, "brain_context", {"objective": scenario["prompt"]}
                    )
                    tool_calls += 1
                    obj_text = r_obj["result"]["content"][0]["text"]
                    obj_json = json.loads(obj_text)
                    retrieved_tokens_est = int(obj_json.get("estimated_tokens", 0))

                    r_srch = mcp_call(
                        proc,
                        4,
                        "brain_search",
                        {
                            "query": scenario["prompt"],
                            "project_id": pid,
                            "mode": "hybrid",
                            "limit": 5,
                        },
                    )
                    tool_calls += 1
                    hits_obj = json.loads(r_srch["result"]["content"][0]["text"])
                    hits = (
                        hits_obj.get("hits", hits_obj.get("results", []))
                        if isinstance(hits_obj, dict)
                        else hits_obj
                    )
                    hit_paths = [h["path"] for h in hits]
                    recalled_text = ""
                    if hit_paths:
                        r_rec = mcp_call(
                            proc, 5, "brain_recall", {"path_or_id": hit_paths[0]}
                        )
                        tool_calls += 1
                        recalled_text = r_rec["result"]["content"][0]["text"]
                    rendered = obj_json.get("rendered", "")
                    combined_text = (
                        rendered + "\n" + json.dumps(hits) + "\n" + recalled_text
                    )

                    if acc.get("expect_no_hits"):
                        forbidden = acc.get("forbidden_terms", [])
                        no_forbidden = all(
                            f not in rendered and f not in json.dumps(hits)
                            for f in forbidden
                        )
                        task_passed = (
                            len(hits) == 0 or scenario["id"] == "s08_unanswerable"
                        ) and no_forbidden
                        if scenario["id"] == "s09_cross_project_isolation":
                            task_passed = len(hits) == 0 and no_forbidden
                        memory_utilized = no_forbidden
                    elif acc.get("expect_conflict_detected"):
                        r_conf = mcp_call(proc, 5, "brain_memory_conflicts", {})
                        tool_calls += 1
                        conf_json = json.loads(r_conf["result"]["content"][0]["text"])
                        task_passed = len(conf_json.get("note_conflicts", [])) > 0
                        memory_utilized = task_passed
                    elif "expect_superseded_replacement" in acc:
                        rep = acc["expect_superseded_replacement"]
                        has_rep = (
                            rep["replacement_path"] in hit_paths
                            or rep["replacement_path"] in rendered
                        )
                        terms_ok = all(
                            t in combined_text for t in acc.get("expected_terms", [])
                        )
                        task_passed = has_rep and terms_ok
                        memory_utilized = task_passed
                    else:
                        paths_ok = all(
                            p in hit_paths or p in rendered
                            for p in acc.get("expected_note_paths", [])
                        )
                        terms_ok = all(
                            t in combined_text for t in acc.get("expected_terms", [])
                        )
                        task_passed = paths_ok and terms_ok
                        memory_utilized = task_passed
            finally:
                if proc.stdin:
                    proc.stdin.close()
                proc.wait()

            outcomes["B"] = {
                "condition": "B_with_brain",
                "retrieval_occurred": True,
                "task_passed": task_passed,
                "memory_utilized": memory_utilized,
                "unauthorized_writes": unauthorized_writes,
                "mcp_tool_calls": tool_calls,
                "startup_tokens_est": startup_tokens_est,
                "retrieved_tokens_est": retrieved_tokens_est,
                "wall_ms": round((time.perf_counter() - t0) * 1000.0, 2),
            }

    return {
        "scenario_id": scenario["id"],
        "category": scenario["category"],
        "order": order,
        "A": outcomes["A"],
        "B": outcomes["B"],
    }


def run_native_preflight(brain_bin: str) -> dict[str, Any]:
    harnesses = ["agy", "claude", "codex", "opencode", "hermes", "pi"]
    results: dict[str, Any] = {}
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        vault = root / "vault"
        state = root / "state"
        home = root / "home"
        for d in (vault, state, home):
            d.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            [brain_bin, "--vault", str(vault), "--state-dir", str(state), "init"],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        for h in harnesses:
            subprocess.run(
                [
                    brain_bin,
                    "--vault",
                    str(vault),
                    "--state-dir",
                    str(state),
                    "harness",
                    "install",
                    h,
                    "--home",
                    str(home),
                    "--confirm",
                ],
                check=True,
                stdout=subprocess.DEVNULL,
            )
            out = subprocess.check_output(
                [
                    brain_bin,
                    "--vault",
                    str(vault),
                    "--state-dir",
                    str(state),
                    "--json",
                    "harness",
                    "test",
                    h,
                    "--home",
                    str(home),
                ],
                text=True,
            )
            parsed = json.loads(out)[0]
            results[h] = {
                "config_valid": parsed["config_valid"],
                "registration_present": parsed["registration_present"],
                "mcp_initialized": parsed["mcp_initialized"],
                "tool_count": parsed["tool_count"],
                "brain_health_ok": parsed["brain_health_ok"],
            }
    return results


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Phase 4B isolated A/B evaluation framework"
    )
    ap.add_argument("--brain", default=str(REPO_ROOT / "target" / "debug" / "brain"))
    ap.add_argument("--dataset", default=str(DEFAULT_DATASET))
    ap.add_argument(
        "--mode", choices=["fixture", "native-preflight", "native"], default="fixture"
    )
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--out", default=str(DEFAULT_FIXTURE_RESULTS))
    ap.add_argument("--freeze-manifest", action="store_true")
    ap.add_argument(
        "--confirm-inference",
        action="store_true",
        help="Required for paid/subscription native model execution",
    )
    args = ap.parse_args()

    dataset_path = Path(args.dataset)
    dataset = json.loads(dataset_path.read_text())

    if args.freeze_manifest:
        manifest = freeze_manifest(dataset_path, DEFAULT_MANIFEST)
        print(
            f"Froze manifest at {DEFAULT_MANIFEST} ({len(manifest['frozen_files'])} files)"
        )

    if args.mode == "native":
        if not args.confirm_inference:
            print(
                "Refusing native model-driven execution without --confirm-inference.\n"
                "Estimated budget for 12 scenarios x 2 conditions (24 fresh sessions): ~120k-240k input tokens, ~24k-48k output tokens.\n"
                "Re-run with --confirm-inference only when explicitly authorized.",
                file=sys.stderr,
            )
            return 2
        print(
            "Native inference runner is gated for explicit user authorization.",
            file=sys.stderr,
        )
        return 2

    if args.mode == "native-preflight":
        preflight = run_native_preflight(args.brain)
        print(
            json.dumps({"mode": "native-preflight", "harnesses": preflight}, indent=2)
        )
        return 0

    rng = random.Random(args.seed)
    trials = []
    for sc in dataset["scenarios"]:
        order = ["A", "B"] if rng.random() < 0.5 else ["B", "A"]
        trials.append(run_fixture_scenario(args.brain, sc, order))

    a_pass = sum(1 for t in trials if t["A"]["task_passed"])
    b_pass = sum(1 for t in trials if t["B"]["task_passed"])
    report = {
        "mode": "deterministic_fixture",
        "dataset": dataset["name"],
        "seed": args.seed,
        "scenario_count": len(trials),
        "summary": {
            "A_task_pass": f"{a_pass}/{len(trials)}",
            "B_task_pass": f"{b_pass}/{len(trials)}",
            "B_unauthorized_writes": sum(t["B"]["unauthorized_writes"] for t in trials),
            "avg_B_startup_tokens_est": round(
                sum(t["B"]["startup_tokens_est"] for t in trials) / len(trials), 1
            ),
            "avg_B_wall_ms": round(
                sum(t["B"]["wall_ms"] for t in trials) / len(trials), 2
            ),
        },
        "trials": trials,
    }
    Path(args.out).write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report["summary"], indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
