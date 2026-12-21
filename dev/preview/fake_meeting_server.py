"""Layout A preview only: a stand-in meeting worker with made-up meetings. Read-only; listens on 127.0.0.1."""
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

NOW = int(time.time())
SESSIONS = [
    {"id": 3, "title": "Weekly planning (made-up)", "started": NOW - 20 * 60, "ended": None, "pending": 0},
    {"id": 2, "title": "Garden shed design chat (made-up)", "started": NOW - 26 * 3600, "ended": NOW - 25 * 3600, "pending": 0},
    {"id": 1, "title": "Book club (made-up)", "started": NOW - 4 * 86400, "ended": NOW - 4 * 86400 + 3600, "pending": 0},
]

class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def _send(self, code, obj):
        b = json.dumps(obj).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        p = self.path.split("?")[0].strip("/").split("/")
        if p[:1] == ["api"]: p = p[1:]
        if p == ["health"]: return self._send(200, {"ok": True})
        if p == ["engines"]: return self._send(200, [])
        if p == ["packs"]: return self._send(200, [])
        if p == ["sessions"]: return self._send(200, SESSIONS)
        if len(p) == 2 and p[0] == "sessions":
            s = next((s for s in SESSIONS if str(s["id"]) == p[1]), None)
            return self._send(200, s) if s else self._send(404, {"error": "not found"})
        if len(p) == 3 and p[0] == "sessions": return self._send(200, [])
        self._send(404, {"error": "not in the preview"})
    def do_POST(self): self._send(403, {"error": "the preview's meeting worker is read-only"})
    do_PUT = do_DELETE = do_POST

ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 8432), H).serve_forever()
