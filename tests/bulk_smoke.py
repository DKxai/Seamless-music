"""Isolated HTTP test. Full-library file import, restart, pagination and round trip."""
import csv
import io
import json
import os
import pathlib
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

binary = pathlib.Path(sys.argv[1]).resolve()
count = int(sys.argv[2]) if len(sys.argv) > 2 else 55
songs = int(sys.argv[3]) if len(sys.argv) > 3 else 105
key = "local-test-no-account-credentials"
assert count > 50 and songs > 100
with tempfile.TemporaryDirectory() as directory:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    origin = f"http://127.0.0.1:{port}"
    env = dict(os.environ, APP_KEY=key, DATA_DIR=directory, PORT=str(port), HOST="127.0.0.1")

    def start():
        p = subprocess.Popen([str(binary)], env=env)
        for _ in range(100):
            if p.poll() is not None:
                raise RuntimeError("server exited")
            try:
                with urllib.request.urlopen(origin + "/healthz", timeout=1) as r:
                    assert r.read() == b"ok"
                    return p
            except urllib.error.URLError:
                time.sleep(.03)
        p.kill()
        raise RuntimeError("startup timeout")

    def send(path, body, content, auth=key):
        req = urllib.request.Request(origin + path, data=body, headers={
            "Authorization": "Bearer " + auth, "Content-Type": content})
        with urllib.request.urlopen(req, timeout=15) as r:
            return json.load(r)

    def api(op, **args):
        return send("/api", json.dumps(dict(op=op, **args)).encode(), "application/json")

    def expect_failure(path, body, auth, code):
        try:
            send(path, body, "text/csv", auth)
        except urllib.error.HTTPError as error:
            assert error.code == code, error
        else:
            raise AssertionError("should have failed")

    def rss():
        status = pathlib.Path(f"/proc/{proc.pid}/status").read_text().splitlines()
        return int(next(x for x in status if x.startswith("VmHWM")).split()[1])

    proc = start()
    try:
        expect_failure("/import?name=test", b"Title\nTest\n", "bad", 401)
        expect_failure("/import?name=test", b"Title,Duration MS\nA,90\nB,bad", key, 400)
        assert not api("playlists", service="file")["items"]
        begin = time.monotonic()
        for i in range(count):
            f = io.StringIO()
            writer = csv.writer(f)
            writer.writerow(["Track Name", "Artist Name(s)", "Duration MS", "ISRC"])
            for k in range(songs):
                writer.writerow([f"Bài {i}, {k // 2}", "Mây Đêm", 180000 + k // 2, ""])
            item = send("/import?" + urllib.parse.urlencode({"name": f"Nhạc {i}"}),
                        f.getvalue().encode(), "text/csv")
            assert item["total"] == songs
        upload_time = time.monotonic() - begin
        group = api("import_all", source="file", target="file", likes=False)["id"]
        first = api("job", id=group)
        peak = rss()
        proc.terminate()
        proc.wait(timeout=5)
        proc = start()
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            report = api("job", id=group)
            if report["stage"] == "listed" and report["batch"]["active"] == 0:
                break
            time.sleep(.03)
        else:
            raise AssertionError("timeout waiting for import")
        elapsed = time.monotonic() - begin
        assert report["batch"] == dict(total=count, done=count, pending=0, active=0, cancelled=0), report
        seen = {}
        for n in range(0, count, 30):
            for j in api("job", id=group, offset=n)["jobs"]:
                assert j["stage"] == "done" and j["total"] == songs
                assert j["route"]["name"] not in seen
                seen[j["route"]["name"]] = j["id"]
        assert len(seen) == count
        for i in (0, count // 2, count - 1):
            rows, after = [], 0
            while True:
                part = api("export", id=seen[f"Nhạc {i}"], after=after)
                rows.extend(part["items"])
                after = part["next"]
                if after is None:
                    break
            assert len(rows) == songs
            for k, x in enumerate(rows):
                assert x["title"] == f"Bài {i}, {k // 2}" and x["artist"] == "Mây Đêm"
                assert x["duration_ms"] == 180000 + k // 2
        assert api("status")["active"] == 0
        print(f"PASS {count} playlists, {songs * count:,} rows; "
              f"upload {upload_time:.2f}s; including forced restart and scan {elapsed:.2f}s; "
              f"peak server RSS {max(peak, rss()):,} KiB. Local CSV only.")
    finally:
        proc.terminate()
        proc.wait(timeout=5)
