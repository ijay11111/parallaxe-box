#!/usr/bin/env python3
"""beta2 F4：核对发行目录清单、SHA256SUMS 与（可选）GitHub Release 实际资产一一对应。

用法：
  python3 tools/verify_release_assets.py --release-dir <dir> [--repo owner/repo] [--tag v...]

不给 --repo/--tag 时只做本地核对；给了则通过 `gh api` 读取远端资产名做交叉核对
（需要本机已登录 gh CLI；无 gh 时跳过远端核对并提示）。
"""

from __future__ import annotations

import argparse
import hashlib
import re
import subprocess
import sys
from pathlib import Path


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def parse_sums(path: Path) -> dict[str, str]:
    entries: dict[str, str] = {}
    for line in path.read_text(encoding="ascii").splitlines():
        if not line.strip():
            continue
        match = re.fullmatch(r"([0-9a-fA-F]{64})\s+\*?(.+)", line.strip())
        if not match:
            raise ValueError(f"SHA256SUMS 行格式错误：{line!r}")
        entries[match.group(2)] = match.group(1).lower()
    return entries


def remote_assets(repo: str, tag: str) -> set[str] | None:
    try:
        proc = subprocess.run(
            ["gh", "api", f"repos/{repo}/releases/tags/{tag}", "--jq", ".assets[].name"],
            capture_output=True,
            text=True,
            check=True,
        )
    except (FileNotFoundError, subprocess.CalledProcessError):
        return None
    return {line.strip() for line in proc.stdout.splitlines() if line.strip()}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-dir", required=True, type=Path)
    parser.add_argument("--repo")
    parser.add_argument("--tag")
    args = parser.parse_args()

    release_dir = args.release_dir.resolve()
    sums_path = release_dir / "SHA256SUMS.txt"
    if not sums_path.is_file():
        print("ERROR: 缺少 SHA256SUMS.txt", file=sys.stderr)
        return 2
    listed = parse_sums(sums_path)
    errors: list[str] = []

    for name, expected in listed.items():
        path = release_dir / name
        if not path.is_file():
            errors.append(f"清单项缺失：{name}")
        elif sha256(path) != expected:
            errors.append(f"SHA256 不匹配：{name}")

    actual = {p.name for p in release_dir.iterdir() if p.is_file() and p.name != "SHA256SUMS.txt"}
    for name in sorted(actual - set(listed)):
        errors.append(f"磁盘文件未进清单：{name}")

    if args.repo and args.tag:
        remote = remote_assets(args.repo, args.tag)
        if remote is None:
            print("WARN: 未取得远端资产列表（gh 不可用或未登录），跳过远端核对")
        else:
            for name in sorted(set(listed) - remote):
                errors.append(f"清单项未上传到 Release：{name}")
            for name in sorted(remote - set(listed)):
                errors.append(f"Release 资产未进清单：{name}")

    if errors:
        print("ASSET_CHECK_FAIL")
        for error in errors:
            print(f"  ERROR: {error}")
        return 1
    print(f"ASSET_CHECK_OK files={len(listed)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
