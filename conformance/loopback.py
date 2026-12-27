"""Deterministic I/O probes. Only the implementation under test makes requests."""

import secrets
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from protocol import Stream, console, decode, require

AOC_PATH = "/2020/day/3/input"
DATA = "☃\r\nx\n".encode()
RESPONSES = {
    "ok": (200, DATA),
    "redirectOK": (302, b""),
    "redirectLimit": (302, b""),
    "created": (201, b"data"),
    "empty": (204, b""),
    "invalid": (200, b"\xc0\xaf"),
    "missing": (404, b"missing"),
    "failure": (503, b"unavailable"),
    "disconnect": (None, None),
    "flush": (200, b"data"),
    "testFlush": (200, b"data"),
}
MOCK = {
    "fetch",
    "reuse",
    "writeFailure",
    "invalid",
    "missing",
    "failure",
    "redirect",
    "sameOrigin",
    "corruptCache",
    "cached",
    "ordinary",
}


def checkpoint(path, case):
    # The read cannot return until the handler replies. Inspect only bytes
    # already visible to another process. No sleep or timing threshold.
    data = path.read_bytes()
    require(data.endswith(b"\n"), "unflushed JSONL")
    first, *lines = data.decode().split("\n")[:-1]
    stream = Stream(decode(first), case)
    for line in lines:
        stream.apply(decode(line))
    require(
        stream.obj["status"] == "running" and stream.finished == 1 and stream.active,
        "missing progress before read",
    )
    console(stream.obj["console"], case["expect"])


@contextmanager
def serve(handler):
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        thread = threading.Thread(
            target=server.serve_forever, args=(0.02,), daemon=True
        )
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}"
        finally:
            server.shutdown()
            thread.join()


class Probe:
    def __init__(self, case, root):
        self.case = case
        self.mock = case.get("mock_aoc")
        self.key = self.mock or case["http"]
        self.log = root / "stream.log" if self.key in {"flush", "testFlush"} else None
        self.cache = root / "aoc2020_day3.input"
        self.token = secrets.token_hex(24)
        self.requests = []
        self.failures = []

    def handler(self, redirected=False):
        probe = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                status, body = probe.request(self, redirected)
                if status is None:
                    self.close_connection = True
                    return
                self.send_response(status)
                if status == 302:
                    if probe.key == "redirectLimit":
                        location = "/redirectLimit/" + str(len(probe.requests))
                    elif probe.key == "redirect":
                        location = probe.destination + "/target"
                    else:
                        location = "/target"
                    self.send_header("Location", location)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        return Handler

    def request(self, req, redirected):
        redirected = redirected or req.path == "/target"
        protected = self.mock and self.key != "ordinary" and not redirected
        if protected:
            if f"session={self.token}" not in req.headers.get("Cookie", "").split("; "):
                self.failures.append("missing session cookie")
        elif self.token in str(req.headers) or "session=" in req.headers.get(
            "Cookie", ""
        ):
            self.failures.append("credential on unprotected request")
        if self.token in req.path:
            self.failures.append("credential in URL")
        if redirected and self.mock:
            self.failures.append("followed authenticated redirect")
            return 403, b"denied"
        if redirected:
            self.requests.append(req.path)
            return 200, b"data"
        self.requests.append(req.path)
        if self.log:
            try:
                checkpoint(self.log, self.case)
            except (
                KeyError,
                ValueError,
                IndexError,
                TypeError,
                AttributeError,
                OSError,
            ) as exc:
                self.failures.append(f"progress before HTTP response: {exc}")
        if self.key in {"redirect", "sameOrigin"}:
            return 302, b""
        if self.key == "redirectLimit" and len(self.requests) > 6:
            return 200, b"too many redirects"
        return RESPONSES.get(self.key, (200, DATA))

    def prepare(self, stack, env):
        env.update(
            NO_PROXY="127.0.0.1,localhost",
            no_proxy="127.0.0.1,localhost",
            SANTA_CLI_SESSION_TOKEN=self.token,
        )
        if self.key == "redirect":
            self.destination = stack.enter_context(serve(self.handler(redirected=True)))
        origin = stack.enter_context(serve(self.handler()))
        if self.mock:
            env["SANTA_CONFORMANCE_AOC_ORIGIN"] = origin
            if self.key == "corruptCache":
                self.cache.write_bytes(b"\xff")
            if self.key == "cached":
                self.cache.write_bytes(b"cached")
            if self.key == "writeFailure":
                self.cache.mkdir()
        return self.case["source"].replace("@origin@", origin)

    def verify(self, out, err):
        require(
            self.token.encode() not in out + err, "credential leaked to process output"
        )
        if self.failures:
            raise ValueError(self.failures[0])
        if self.key == "corruptCache":
            require(
                not self.requests and self.cache.read_bytes() == b"\xff",
                "corrupt cache must yield nil without fetching",
            )
            return
        if self.key == "redirectOK":
            require(self.requests == ["/redirectOK", "/target"], "relative redirect")
            return
        if self.key == "redirectLimit":
            require(
                self.requests
                == ["/redirectLimit"] + [f"/redirectLimit/{n}" for n in range(1, 6)],
                "redirect limit",
            )
            return
        if self.key == "cached":
            require(
                not self.requests and self.cache.read_bytes() == b"cached",
                "cache hit must avoid GET",
            )
            return
        path = AOC_PATH if self.mock else "/" + self.key
        require(
            self.requests and all(p == path for p in self.requests),
            "missing or incorrect GET",
        )
        if self.key == "reuse":
            require(len(self.requests) == 1, "second read must hit cache")
        if self.mock:
            if self.key in ("fetch", "reuse"):
                require(
                    self.cache.is_file() and self.cache.read_bytes() == DATA,
                    "wrong cache contents",
                )
            elif self.key == "writeFailure":
                require(self.cache.is_dir(), "overwrote directory")
            else:
                require(not self.cache.exists(), "unexpected cache entry")
