#!/usr/bin/env python3
"""Validate Parallaxe Box Report v1 JSON Schema and reproduce Optimization 2 §9 checks.

Usage:
  # 1. Verify current canonical schema (docs/architecture/report-v1.schema.json)
  #    and confirm docs/architecture/02-data-model.md is synced (expected exit 0):
  python tools/check_parallaxe_schema.py .

  # 2. Reproduce Optimization 2 §9 against the pre-G2 baseline doc (expected exit 1):
  python tools/check_parallaxe_schema.py . --doc-rev 221ea1c

  # 3. Reproduce Optimization 2 §9 with in-memory candidate patch (expected exit 0):
  python tools/check_parallaxe_schema.py . --doc-rev 221ea1c --trial

  # 4. Sync the embedded JSON block in docs/architecture/02-data-model.md
  #    from docs/architecture/report-v1.schema.json:
  python tools/check_parallaxe_schema.py . --sync-doc

  # 5. Validate a real Rust-generated Report JSON file against report-v1.schema.json:
  python tools/check_parallaxe_schema.py . --report-json path/to/report.json
"""

from __future__ import annotations

import argparse
import copy
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

from jsonschema import Draft202012Validator, FormatChecker

DOC_REL_PATH = Path("docs/architecture/02-data-model.md")
SCHEMA_REL_PATH = Path("docs/architecture/report-v1.schema.json")
BEGIN_MARKER = "<!-- BEGIN:GENERATED_FROM report-v1.schema.json -->"
END_MARKER = "<!-- END:GENERATED_FROM report-v1.schema.json -->"


def extract_json_block_from_markdown(text: str) -> dict[str, Any]:
    matches = re.findall(r"```json\s*\n(.*?)\n```", text, flags=re.DOTALL)
    if not matches:
        raise ValueError("No ```json ... ``` code block found in markdown document")
    return json.loads(matches[-1])


def load_schema_from_git_rev(repo_root: Path, rev: str) -> dict[str, Any]:
    proc = subprocess.run(
        ["git", "-C", str(repo_root), "show", f"{rev}:{DOC_REL_PATH.as_posix()}"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"git show {rev}:{DOC_REL_PATH.as_posix()} failed: {proc.stderr.strip()}")
    return extract_json_block_from_markdown(proc.stdout)


def apply_trial_patch(schema: dict[str, Any]) -> dict[str, Any]:
    """Patch the 4 missing optional fields found in §9 in memory only."""
    patched = copy.deepcopy(schema)
    props = patched.setdefault("properties", {})
    props.setdefault("scope", {"enum": ["ANDROID_SIMULATED_USER"]})
    props.setdefault("origin", {"type": "string"})
    props.setdefault("autonomous_mode", {"type": "boolean"})

    defs = patched.setdefault("$defs", {})
    defs.setdefault("u32", {"type": "integer", "minimum": 0, "maximum": 4294967295})
    defs.setdefault(
        "redirect_hop",
        {
            "type": "object",
            "properties": {
                "hop": {"$ref": "#/$defs/u32"},
                "status": {"type": "integer", "minimum": 100, "maximum": 599},
                "host": {"type": "string"},
                "location_host": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                "location_path": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                "blocked_reason": {"anyOf": [{"type": "string"}, {"type": "null"}]},
            },
            "required": ["hop", "status", "host"],
            "additionalProperties": False,
        },
    )
    transport_props = defs["result"]["properties"]["transport"]["properties"]
    transport_props.setdefault(
        "redirect_hops",
        {"type": "array", "items": {"$ref": "#/$defs/redirect_hop"}},
    )
    return patched


def base_report() -> dict[str, Any]:
    """Minimal valid v1 report matching Rust serde output (omits optional method)."""
    layers = [
        {"layer": "EGRESS_NETWORK", "value": "US", "reason": None},
        {"layer": "SERVICE_POLICY", "value": None, "reason": None},
        {"layer": "ACCOUNT", "value": None, "reason": "NOT_OBSERVABLE_ANONYMOUSLY"},
        {"layer": "PAYMENTS", "value": None, "reason": "NOT_OBSERVABLE_ANONYMOUSLY"},
        {"layer": "PREFERENCE", "value": None, "reason": "NOT_OBSERVABLE_ANONYMOUSLY"},
        {"layer": "DEVICE", "value": None, "reason": "NOT_COLLECTED"},
        {"layer": "CLOUD", "value": None, "reason": "NOT_OBSERVABLE_ANONYMOUSLY"},
    ]
    return {
        "schema": "parallaxe.report/v1",
        "tool": "parallaxe-box",
        "version": "0.1.0",
        "generated_at": "2026-12-14T12:00:00Z",
        "run_id": "run-schema-check",
        "mode": "FIXTURE",
        "results": [
            {
                "target": "google.gemini",
                "state": "OK",
                "reason": None,
                "confidence": "HIGH",
                "source": "DIRECT_ANONYMOUS_OBSERVATION",
                "path": {
                    "path_id": "path-system",
                    "requested_family": "AUTO",
                    "proxy_mode": "SYSTEM",
                    "interface_ref": None,
                    "proxy_ref": None,
                    "observed_interface": None,
                    "observed_family": "V4",
                    "resolver_path": "SYSTEM_RESOLVER",
                    "connected_peer_ref": None,
                    "http_egress_ref": None,
                    "bind_status": "NOT_REQUESTED",
                    "via_tun": None,
                    "reason": None,
                },
                "duration_ms": 12,
                "request_count": 1,
                "evidence": [
                    {
                        "id": "ev-1",
                        "target_id": "google.gemini",
                        "sample_id": "sample-1",
                        "rule_id": "rule.http",
                        "rule_version": 1,
                        "observed_at": "2026-12-14T12:00:00Z",
                        "layer": "EGRESS_NETWORK",
                        "claim": "egress_country",
                        "value": "US",
                        "source_type": "DIRECT_ANONYMOUS_OBSERVATION",
                        "source_ref": "fixture:gemini-positive",
                        "confidence": "HIGH",
                        "path_id": "path-system",
                        "origin": "BUILTIN",
                        "reason": None,
                        "fixture": True,
                        "freshness": {
                            "status": "NOT_TRACKED",
                            "last_hit_at": None,
                            "comparable_misses": 0,
                        },
                    }
                ],
                "region_layers": layers,
                "observed": ["ev-1"],
                "conflicts": [],
                "agreement": [],
                "transport": {
                    "attempts": [
                        {
                            "family": "V4",
                            "phase": "HTTP_RESPONSE",
                            "connect_ms": 2,
                            "first_byte_ms": 10,
                            "http_status": 200,
                            "fallback": False,
                            "request_sent": True,
                        }
                    ],
                    "path_diagnostic": "SYSTEM_PATH",
                },
                "service_observed": {
                    "surface": "ai",
                    "observed_country": "US",
                    "evidence_ids": ["ev-1"],
                    "reason": None,
                },
                "risk_signal": {"markers": [], "evidence_ids": [], "reason": None},
                "local_policy": {
                    "protected": False,
                    "guard_eligible": True,
                    "plan_id": None,
                    "reason": None,
                },
            }
        ],
        "coverage": {
            "catalog_size": 1,
            "selected_count": 1,
            "covered": [
                {"target": "google.gemini", "request_count": 1, "http_received": True}
            ],
            "uncovered": [],
        },
        "plans": [],
        "wall_duration_ms": 12,
        "network_request_count": 0,
        "simulated_request_count": 1,
        "termination": "COMPLETE",
        "exit_code": 0,
    }


def build_section9_cases() -> list[tuple[str, dict[str, Any], bool]]:
    """The 8 synthetic cases defined in Optimization 2 §9."""
    cases: list[tuple[str, dict[str, Any], bool]] = []

    # 1. Legacy report omitting service_observed.method -> ACCEPT
    cases.append(("legacy_omit_method", base_report(), True))

    # 2. Top-level scope (Android) -> ACCEPT
    r_scope = base_report()
    r_scope["scope"] = "ANDROID_SIMULATED_USER"
    cases.append(("top_level_scope", r_scope, True))

    # 3. Top-level origin -> ACCEPT
    r_origin = base_report()
    r_origin["origin"] = "AGENT_AUTONOMOUS"
    cases.append(("top_level_origin", r_origin, True))

    # 4. Top-level autonomous_mode -> ACCEPT
    r_auto = base_report()
    r_auto["autonomous_mode"] = True
    cases.append(("top_level_autonomous_mode", r_auto, True))

    # 5. transport.redirect_hops -> ACCEPT
    r_hops = base_report()
    r_hops["results"][0]["transport"]["redirect_hops"] = [
        {
            "hop": 0,
            "status": 302,
            "host": "news.google.com",
            "location_host": "news.google.com",
            "location_path": "/home",
        }
    ]
    cases.append(("transport_redirect_hops", r_hops, True))

    # 6. service_observed.method -> ACCEPT
    r_method = base_report()
    r_method["results"][0]["service_observed"]["method"] = "EDITION"
    cases.append(("service_observed_method", r_method, True))

    # 7. Unknown top-level property -> REJECT
    r_unk_top = base_report()
    r_unk_top["unexpected_top_field"] = "forbidden"
    cases.append(("unknown_top_level_field", r_unk_top, False))

    # 8. Unknown transport property -> REJECT
    r_unk_tr = base_report()
    r_unk_tr["results"][0]["transport"]["unexpected_transport_field"] = 123
    cases.append(("unknown_transport_field", r_unk_tr, False))

    return cases


def build_g2_ledger_cases() -> list[tuple[str, dict[str, Any], bool]]:
    """Additional G2 cases covering optional source_ledger and redirect_hop constraints."""
    cases: list[tuple[str, dict[str, Any], bool]] = []

    # Valid merged-view report with source_ledger -> ACCEPT
    r_ledger = base_report()
    r_ledger["source_ledger"] = [
        {
            "target_id": "google.gemini",
            "source_run_id": "run-1",
            "observed_at": "2026-12-14T11:55:00Z",
            "path_id": "path-system",
            "evidence_refs": ["ev-1"],
        }
    ]
    cases.append(("top_level_source_ledger", r_ledger, True))

    # Unknown property inside source_ledger entry -> REJECT
    r_ledger_unk = copy.deepcopy(r_ledger)
    r_ledger_unk["source_ledger"][0]["extra_field"] = True
    cases.append(("unknown_source_ledger_field", r_ledger_unk, False))

    # Missing required source_run_id in source_ledger -> REJECT
    r_ledger_missing = copy.deepcopy(r_ledger)
    del r_ledger_missing["source_ledger"][0]["source_run_id"]
    cases.append(("source_ledger_missing_run_id", r_ledger_missing, False))

    # Missing required host in redirect_hops -> REJECT
    r_hop_missing = base_report()
    r_hop_missing["results"][0]["transport"]["redirect_hops"] = [
        {"hop": 0, "status": 302}
    ]
    cases.append(("redirect_hop_missing_host", r_hop_missing, False))

    return cases


def sync_doc_from_schema(repo_root: Path) -> None:
    schema_text = (repo_root / SCHEMA_REL_PATH).read_text(encoding="utf-8").strip()
    doc_path = repo_root / DOC_REL_PATH
    doc_text = doc_path.read_text(encoding="utf-8")
    pattern = re.compile(
        re.escape(BEGIN_MARKER) + r".*?" + re.escape(END_MARKER),
        flags=re.DOTALL,
    )
    replacement = f"{BEGIN_MARKER}\n```json\n{schema_text}\n```\n{END_MARKER}"
    new_text, count = pattern.subn(replacement, doc_text, count=1)
    if count != 1:
        raise RuntimeError(
            f"Could not find {BEGIN_MARKER} .. {END_MARKER} block in {doc_path}"
        )
    doc_path.write_text(new_text, encoding="utf-8", newline="\n")
    print(f"Synced {DOC_REL_PATH.as_posix()} from {SCHEMA_REL_PATH.as_posix()}.")


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Validate Parallaxe Box report-v1 JSON Schema (Optimization 2 §9 + G2)."
    )
    parser.add_argument(
        "repo_root",
        nargs="?",
        default=".",
        help="Path to the parallaxe-box repository root (default: .)",
    )
    parser.add_argument(
        "--trial",
        action="store_true",
        help="Patch the 4 §9 optional fields in memory before validating.",
    )
    parser.add_argument(
        "--doc-rev",
        default=None,
        help="Read docs/architecture/02-data-model.md from a git revision (e.g. 221ea1c) to reproduce §9.",
    )
    parser.add_argument(
        "--schema-file",
        default=None,
        help="Explicit path to a .json schema file or .md document containing a JSON schema block.",
    )
    parser.add_argument(
        "--sync-doc",
        action="store_true",
        help="Regenerate the embedded JSON schema block in docs/architecture/02-data-model.md from report-v1.schema.json.",
    )
    parser.add_argument(
        "--report-json",
        default=None,
        help="Also validate a concrete Report JSON file against the loaded schema.",
    )
    args = parser.parse_args()

    repo_root = Path(args.repo_root).resolve()

    if args.sync_doc:
        sync_doc_from_schema(repo_root)
        return 0

    check_doc_sync = False
    check_g2_ledger = False
    if args.doc_rev is not None:
        schema = load_schema_from_git_rev(repo_root, args.doc_rev)
        source_desc = f"git:{args.doc_rev}:{DOC_REL_PATH.as_posix()}"
    elif args.schema_file is not None:
        sf = Path(args.schema_file)
        raw = sf.read_text(encoding="utf-8")
        schema = (
            extract_json_block_from_markdown(raw)
            if sf.suffix.lower() == ".md"
            else json.loads(raw)
        )
        source_desc = str(sf)
    else:
        schema_path = repo_root / SCHEMA_REL_PATH
        if schema_path.exists():
            schema = json.loads(schema_path.read_text(encoding="utf-8"))
            source_desc = SCHEMA_REL_PATH.as_posix()
            check_doc_sync = True
            check_g2_ledger = True
        else:
            doc_path = repo_root / DOC_REL_PATH
            schema = extract_json_block_from_markdown(
                doc_path.read_text(encoding="utf-8")
            )
            source_desc = DOC_REL_PATH.as_posix()

    if args.trial:
        schema = apply_trial_patch(schema)
        source_desc += " (+--trial in-memory patch)"

    Draft202012Validator.check_schema(schema)
    validator = Draft202012Validator(schema, format_checker=FormatChecker())

    failures = 0

    if check_doc_sync:
        doc_schema = extract_json_block_from_markdown(
            (repo_root / DOC_REL_PATH).read_text(encoding="utf-8")
        )
        if doc_schema != schema:
            print(
                f"FAIL  doc_sync: {DOC_REL_PATH.as_posix()} JSON block differs from {SCHEMA_REL_PATH.as_posix()}"
            )
            failures += 1
        else:
            print(
                f"PASS  doc_sync: {DOC_REL_PATH.as_posix()} matches {SCHEMA_REL_PATH.as_posix()}"
            )

    cases = build_section9_cases()
    if check_g2_ledger:
        cases.extend(build_g2_ledger_cases())

    print(f"Schema source: {source_desc}")
    for name, payload, expect_valid in cases:
        errors = list(validator.iter_errors(payload))
        actual_valid = len(errors) == 0
        ok = actual_valid == expect_valid
        status = "PASS" if ok else "FAIL"
        exp_str = "ACCEPT" if expect_valid else "REJECT"
        act_str = "ACCEPT" if actual_valid else "REJECT"
        detail = ""
        if not ok and errors:
            detail = f" -> {errors[0].message}"
        print(f"{status:4s}  {name:30s}  expected={exp_str:6s}  actual={act_str:6s}{detail}")
        if not ok:
            failures += 1

    if args.report_json is not None:
        rp = Path(args.report_json)
        data = json.loads(rp.read_text(encoding="utf-8"))
        errors = list(validator.iter_errors(data))
        if errors:
            print(f"FAIL  report_json ({rp}): {len(errors)} error(s)")
            for err in errors[:10]:
                print(f"      - {list(err.path)}: {err.message}")
            failures += 1
        else:
            print(f"PASS  report_json ({rp}): valid against {source_desc}")

    print(f"\nSummary: {len(cases) - failures}/{len(cases)} checks matched" if not check_doc_sync else f"\nSummary: failures={failures}")
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
