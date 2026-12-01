"""Start the built Web ZIP from / and /preview/app/ in headless Chrome (requires websockets)."""
import argparse
import functools
import json
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import subprocess
import tempfile
from threading import Thread
import time
from urllib.request import urlopen
import zipfile

from websockets.sync.client import connect


def read_build_info(browser, browser_args, url, profile):
    args = [browser, *browser_args, "--headless=new", "--disable-background-networking", "--use-angle=swiftshader",
            "--enable-unsafe-swiftshader", "--remote-debugging-port=0", f"--user-data-dir={profile}", "about:blank"]
    proc = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        deadline = time.monotonic() + 30
        port_file = profile / "DevToolsActivePort"
        while not port_file.exists():
            if proc.poll() is not None or time.monotonic() > deadline:
                raise RuntimeError(f"Chrome did not open DevTools for {url} (exit={proc.poll()})")
            time.sleep(.1)
        port = port_file.read_text().splitlines()[0]
        with urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5) as response:
            page = next(p for p in json.load(response) if p["type"] == "page")
        with connect(page["webSocketDebuggerUrl"], open_timeout=5) as ws:
            ws.send(json.dumps({"id": 2, "method": "Page.navigate", "params": {"url": url}}))
            ws.recv(timeout=10)
            expression = "window.wasmBindings && document.querySelector('canvas') && window.wasmBindings.parallaxeBuildInfo()"
            while time.monotonic() < deadline:
                ws.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": expression}}))
                reply = json.loads(ws.recv(timeout=5))
                if reply.get("id") == 1:
                    value = reply.get("result", {}).get("result", {}).get("value")
                    if value:
                        info = json.loads(value)
                        if info.get("distribution_release_build") is not True or info.get("marker") != "parallaxe.distribution-release/v1":
                            raise ValueError(f"Unexpected build: {info}")
                        print(url, info, flush=True)
                        return
                time.sleep(.2)
        raise RuntimeError(f"Web application did not start at {url}")
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--browser", required=True)
    parser.add_argument("--browser-arg", action="append", default=[], help="Additional argument for the temporary browser process")
    args = parser.parse_args()
    with zipfile.ZipFile(args.archive) as archive:
        for prefix in ("", "preview/app/"):
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
                root = Path(tmp) / "site"
                archive.extractall(root / prefix)
                handler = functools.partial(SimpleHTTPRequestHandler, directory=str(root))
                with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
                    thread = Thread(target=server.serve_forever, daemon=True)
                    thread.start()
                    try:
                        read_build_info(args.browser, args.browser_arg, f"http://127.0.0.1:{server.server_port}/{prefix}", Path(tmp) / "profile")
                    finally:
                        server.shutdown()
                        thread.join()


if __name__ == "__main__":
    main()
