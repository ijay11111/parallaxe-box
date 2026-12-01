#!/usr/bin/env python3
"""beta2 F4：核对发行目录清单、SHA256SUMS 与（可选）GitHub Release 实际资产一一对应。

用法：
  python3 tools/verify_release_assets.py --release-dir <dir> [--repo owner/repo] [--tag v...]

不给 --repo/--tag 时只做本地核对；给了则通过 `gh api` 读取远端资产名做交叉核对
（需要可访问该 Release 的 gh CLI）。
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

from verify_release import parse_sums, sha256


def remote_assets(repo: str, tag: str) -> set[str]:
    def query(endpoint: str, *flags: str) -> str:
        return subprocess.run(["gh", "api", endpoint, *flags], capture_output=True,
                              text=True, check=True).stdout.strip()

    release_id = query(f"repos/{repo}/releases/tags/{tag}", "--jq", ".id")
    names = query(f"repos/{repo}/releases/{release_id}/assets", "--paginate", "--jq", ".[].name")
    return set(names.splitlines())


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-dir", required=True, type=Path)
    parser.add_argument("--repo")
    parser.add_argument("--tag")
    args = parser.parse_args()

    if bool(args.repo) != bool(args.tag):
        parser.error("--repo 与 --tag 需要同时提供")

    release_dir = args.release_dir.resolve()
    sums_path = release_dir / "SHA256SUMS.txt"
    if not sums_path.is_file():
        print("ERROR: 缺少 SHA256SUMS.txt", file=sys.stderr)
        return 2
    try:
        listed = parse_sums(sums_path)
    except (ValueError, OSError) as exc:
        print(f"ASSET_CHECK_FAIL: {exc}", file=sys.stderr)
        return 1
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
        expected_remote = set(listed) | {sums_path.name}
        try:
            remote = remote_assets(args.repo, args.tag)
        except (OSError, subprocess.CalledProcessError) as exc:
            errors.append(f"无法完成远端资产核对：{exc}")
        else:
            for name in sorted(expected_remote - remote):
                errors.append(f"Release 缺少上传文件：{name}")
            for name in sorted(remote - expected_remote):
                errors.append(f"Release 出现清单外文件：{name}")

    if errors:
        print("ASSET_CHECK_FAIL")
        for error in errors:
            print(f"  ERROR: {error}")
        return 1
    print(f"ASSET_CHECK_OK files={len(listed)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
