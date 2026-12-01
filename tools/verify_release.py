#!/usr/bin/env python3
"""校验正式发行产物中的编译期标记与 SHA256SUMS（只读，除非显式 --write-sha256）。"""

from __future__ import annotations

import argparse
import base64
import hashlib
import re
import sys
import tarfile
import zipfile
from html.parser import HTMLParser
from pathlib import Path, PureWindowsPath
from urllib.parse import unquote, urlsplit

MARKERS = {
    "source": b"parallaxe.source-build/v1",
    "distribution": b"parallaxe.distribution-release/v1",
}


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def zip_binary_members(path: Path) -> list[tuple[str, bytes]]:
    with zipfile.ZipFile(path) as archive:
        names = [
            name
            for name in archive.namelist()
            if not name.endswith("/")
            and (
                name.endswith(".exe")
                or name.endswith(".wasm")
                or name.endswith(".so")
                or name == "classes.dex"
            )
        ]
        return [(name, archive.read(name)) for name in names]


def tar_binary_members(path: Path) -> list[tuple[str, bytes]]:
    members: list[tuple[str, bytes]] = []
    with tarfile.open(path, "r:*") as archive:
        for member in archive.getmembers():
            if member.isfile() and (member.mode & 0o111):
                handle = archive.extractfile(member)
                if handle is not None:
                    members.append((member.name, handle.read()))
    return members


class TrunkEntry(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.assets: list[tuple[str, str]] = []
        self.module = False
        self.imports: list[str] = []
        self.wasm_urls: list[str] = []

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if tag == "link" and values.get("href"):
            self.assets.append((values["href"], values.get("integrity", "")))
        if tag == "script":
            self.module = values.get("type") == "module"
            if values.get("src"):
                self.assets.append((values["src"], values.get("integrity", "")))

    def handle_endtag(self, tag):
        if tag == "script":
            self.module = False

    def handle_data(self, data):
        if self.module:
            for url in re.findall(r"\bfrom\s+['\"]([^'\"]+)['\"]", data):
                self.imports.append(url)
                self.assets.append((url, ""))
            self.wasm_urls.extend(re.findall(r"\bmodule_or_path\s*:\s*['\"]([^'\"]+)['\"]", data))


def validate_web(archive: zipfile.ZipFile, expected: bytes) -> list[str]:
    names = archive.namelist()
    if names.count("index.html") != 1 or len(names) != len(set(names)):
        return ["Web 包需要唯一 index.html，且不能包含重名成员"]
    entry = TrunkEntry()
    entry.feed(archive.read("index.html").decode("utf-8"))
    entry.close()
    wasm = [name for name in names if name.endswith(".wasm")]
    if len(wasm) != 1 or len(entry.wasm_urls) != 1:
        return ["Web 包和启动脚本均需包含唯一 WASM"]
    errors = []
    if not entry.imports:
        errors.append("Web 入口缺少 Trunk 启动模块导入")
    for url, integrity in entry.assets + [(entry.wasm_urls[0], "")]:
        parts = urlsplit(url)
        path = unquote(parts.path).removeprefix("./")
        if (parts.scheme or parts.netloc or parts.path.startswith("/") or ".." in path.split("/")
                or "\\" in path or path not in names or path.endswith("/")):
            errors.append(f"Web 子目录下无法从包内加载：{url}")
            continue
        if integrity:
            # Trunk emits one SRI SHA-384 per local asset.
            data = archive.read(path)
            valid_hashes = {
                f"{algo}-{base64.b64encode(hashlib.new(algo, data).digest()).decode()}"
                for algo in ("sha256", "sha384", "sha512")
                if any(item.startswith(algo + "-") for item in integrity.split())
            }
            if valid_hashes.isdisjoint(integrity.split()):
                errors.append(f"Web 资源完整性校验失败：{path}")
    if unquote(urlsplit(entry.wasm_urls[0]).path).removeprefix("./") != wasm[0] or expected not in archive.read(wasm[0]):
        errors.append("Web 启动脚本加载的 WASM 与期望构建不符")
    return errors


def validate_artifact(path: Path, expected: bytes) -> list[str]:
    if path.name.endswith("-web.zip"):
        with zipfile.ZipFile(path) as archive:
            return validate_web(archive, expected)
    if path.suffix in {".apk", ".zip"}:
        members = zip_binary_members(path)
        if path.suffix == ".apk" or "-android-" in path.name:
            if not any(name == "classes.dex" for name, _ in members):
                return ["APK 缺少 classes.dex"]
            members = [(n, data) for n, data in members if n.split("/")[-1] == "libparallaxe_gui.so"]
        else:
            members = [(n, data) for n, data in members if n.split("/")[-1] == "parallaxe.exe"]
    elif path.name.endswith((".tar.gz", ".tgz")):
        members = tar_binary_members(path)
    elif path.suffix == ".exe":
        members = [(path.name, path.read_bytes())]
    else:
        return [f"不支持的归档：{path.name}"]
    if not members:
        return ["缺少预期的应用二进制成员"]
    return [f"{name} 缺少标记 {expected.decode('ascii')}" for name, data in members if expected not in data]


def parse_sums(path: Path) -> dict[str, str]:
    entries: dict[str, str] = {}
    for line in path.read_text(encoding="ascii").splitlines():
        if not line.strip():
            continue
        match = re.fullmatch(r"([0-9a-fA-F]{64})\s+\*?(.+)", line.strip())
        if not match:
            raise ValueError(f"SHA256SUMS 行格式错误：{line!r}")
        name = match.group(2)
        if (name in entries or name == "SHA256SUMS.txt" or name in {".", ".."}
                or PureWindowsPath(name).name != name or "/" in name or "\\" in name):
            raise ValueError(f"SHA256SUMS 存在重复或非法的文件名：{name}")
        entries[name] = match.group(1).lower()
    if not entries:
        raise ValueError("SHA256SUMS 为空")
    return entries


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-dir", required=True, type=Path)
    parser.add_argument("--expect", choices=["source", "distribution"], default="distribution")
    parser.add_argument("--write-sha256", action="store_true")
    args = parser.parse_args()

    release_dir = args.release_dir.resolve()
    if not release_dir.is_dir():
        print(f"ERROR: 发行目录不存在：{release_dir}", file=sys.stderr)
        return 2

    artifacts = sorted(
        path
        for path in release_dir.iterdir()
        if path.is_file()
        and path.name != "SHA256SUMS.txt"
        and path.suffix in {".zip", ".apk", ".gz", ".tgz", ".exe"}
    )
    errors: list[str] = []
    if not artifacts:
        errors.append("发行目录没有 ZIP/APK/tar.gz 产物")
    for artifact in artifacts:
        try:
            artifact_errors = validate_artifact(artifact, MARKERS[args.expect])
        except (OSError, ValueError, zipfile.BadZipFile, tarfile.TarError) as exc:
            artifact_errors = [f"归档读取失败：{exc}"]
        errors.extend(f"{artifact.name}: {error}" for error in artifact_errors)
        print(f"{'FAIL' if artifact_errors else 'PASS'} {artifact.name}")

    sums_path = release_dir / "SHA256SUMS.txt"
    if errors and args.write_sha256:
        for error in errors:
            print(f"ERROR: {error}", file=sys.stderr)
        return 1
    if args.write_sha256:
        files = sorted(path for path in release_dir.iterdir() if path.is_file() and path != sums_path)
        sums_path.write_text(
            "".join(f"{sha256(path)}  {path.name}\n" for path in files),
            encoding="ascii",
        )
        print(f"WROTE {sums_path}")
    elif sums_path.exists():
        try:
            listed = parse_sums(sums_path)
            for name, expected_hash in listed.items():
                path = release_dir / name
                if not path.is_file():
                    errors.append(f"SHA256SUMS 引用缺失文件：{name}")
                elif sha256(path) != expected_hash:
                    errors.append(f"SHA256 不匹配：{name}")
            actual_top_level = {
                path.name for path in release_dir.iterdir() if path.is_file() and path != sums_path
            }
            missing_from_manifest = sorted(actual_top_level - set(listed))
            if missing_from_manifest:
                errors.append(f"SHA256SUMS 缺少文件：{', '.join(missing_from_manifest)}")
        except (OSError, UnicodeError, ValueError) as exc:
            errors.append(f"SHA256SUMS 校验失败：{exc}")
    else:
        errors.append("缺少 SHA256SUMS.txt")

    if errors:
        for error in errors:
            print(f"ERROR: {error}", file=sys.stderr)
        return 1
    print(f"RELEASE_VERIFY_OK expect={args.expect} artifacts={len(artifacts)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
