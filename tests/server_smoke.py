"""Run against a freshly built binary; stdlib only, isolated disk and synthetic data."""
import json
import os
import pathlib
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

binary = pathlib.Path(sys.argv[1]).resolve()
key = "integration-test-only-not-a-real-key"
with tempfile.TemporaryDirectory() as directory:
    with socket.socket() as port_probe:
        port_probe.bind(("127.0.0.1", 0))
        port = port_probe.getsockname()[1]
    origin = f"http://127.0.0.1:{port}"
    env = dict(os.environ, APP_KEY=key, DATA_DIR=directory, PORT=str(port), HOST="127.0.0.1")

    def call(data, auth=key):
        req = urllib.request.Request(origin + "/api", data=json.dumps(data).encode(),
            headers={"Authorization": "Bearer " + auth, "Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=4) as r:
            return json.load(r)

    def start():
        proc = subprocess.Popen([str(binary)], env=env)
        for _ in range(100):
            if proc.poll() is not None:
                raise RuntimeError("Server exited on startup")
            try:
                with urllib.request.urlopen(origin + "/healthz", timeout=1) as r:
                    assert r.read() == b"ok"
                return proc
            except urllib.error.URLError:
                time.sleep(.05)
        proc.kill()
        raise RuntimeError("Startup timed out")

    marker = dict(title="Sample live", artist="Example", seconds=84, isrc="", links={})
    for first in (True, False):
        proc = start()
        try:
            if first:
                try:
                    call({"op":"status"}, "incorrect")
                    raise AssertionError("Unauthenticated access")
                except urllib.error.HTTPError as err:
                    assert err.code == 401
                call(dict(op="save", bookmark=marker))
                job = call(dict(op="create",route=dict(source="spotify",target="apple",kind="likes")))["id"]
            assert call({"op":"load"}) == marker
            assert call(dict(op="job",id=job))["stage"] == "read"
            assert len(call({"op":"status"})["services"]) == 4
            with urllib.request.urlopen(origin) as r:
                assert "Seamless Music" in r.read().decode()
            rss = next(x for x in pathlib.Path(f"/proc/{proc.pid}/status").read_text().splitlines() if x.startswith("VmRSS"))
            print("Server after smoke checks:", rss, flush=True)
        finally:
            proc.terminate()
            proc.wait(timeout=5)
