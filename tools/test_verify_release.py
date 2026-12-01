"""Regression coverage for the release gates, using small local artifacts."""
import subprocess
import sys
import tempfile
import unittest
import zipfile
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

import verify_release as artifacts
import verify_release_assets as assets


class ReleaseChecks(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.marker = artifacts.MARKERS["distribution"]

    def archive(self, name, entries):
        path = self.root / name
        with zipfile.ZipFile(path, "w") as archive:
            for key, value in entries.items():
                archive.writestr(key, value)
        return artifacts.validate_artifact(path, self.marker)

    def test_android_checks_application_library(self):
        entries = {"classes.dex": self.marker, "lib/arm64-v8a/libparallaxe_gui.so": b"old"}
        self.assertTrue(self.archive("demo.apk", entries))
        entries["lib/arm64-v8a/libparallaxe_gui.so"] = self.marker
        self.assertFalse(self.archive("demo.apk", entries))

    def test_web_uses_real_startup_paths(self):
        script = "<script type='module'>import init from './main.js'; await init({module_or_path: './app_bg.wasm'});</script>"
        entries = {"index.html": script, "main.js": b"", "app_bg.wasm": self.marker}
        self.assertFalse(self.archive("demo-web.zip", entries))
        for html in [script.replace("./main.js", "/main.js"), script.replace("./app_bg.wasm", "./absent/app_bg.wasm"),
                     script + "<link href='./main.js' integrity='sha384-bad'>"]:
            with self.subTest(html=html):
                self.assertTrue(self.archive("demo-web.zip", dict(entries, **{"index.html": html})))
        entries["stale.wasm"] = self.marker
        self.assertTrue(self.archive("demo-web.zip", entries))

    def test_manifest_rejects_ambiguous_entries(self):
        path = self.root / "SHA256SUMS.txt"
        line = "0" * 64 + "  demo.apk\n"
        for content in ["", line * 2, line.replace("demo.apk", "../demo.apk")]:
            path.write_text(content, encoding="ascii")
            with self.assertRaises(ValueError):
                artifacts.parse_sums(path)

    def test_remote_check_requires_manifest_and_complete_response(self):
        product = self.root / "sample.exe"
        product.write_bytes(self.marker)
        manifest = self.root / "SHA256SUMS.txt"
        manifest.write_text(f"{artifacts.sha256(product)}  sample.exe\n", encoding="ascii")
        args = ["verify", "--release-dir", str(self.root), "--repo", "owner/repo", "--tag", "v1"]
        with patch.object(sys, "argv", args), redirect_stdout(StringIO()), redirect_stderr(StringIO()):
            with patch.object(assets, "remote_assets", return_value={product.name, manifest.name}):
                self.assertEqual(assets.main(), 0)
            with patch.object(assets, "remote_assets", return_value={product.name}):
                self.assertNotEqual(assets.main(), 0)
            with patch.object(assets, "remote_assets", side_effect=subprocess.CalledProcessError(1, "gh")):
                self.assertNotEqual(assets.main(), 0)

if __name__ == "__main__":
    unittest.main()
