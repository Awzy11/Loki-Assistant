"""Layout A preview only: a local proxy in front of the preview server that swaps real host names
for made-up ones in what the browser receives (JSON, HTML, scripts). Loki's own code is unchanged.
Streams (server-sent events, audio) pass through untouched. Listens on 127.0.0.1 only.
Usage: rename_proxy.py <listen-port> <upstream-port>"""
import http.client, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

RENAME = [("homeserver", "homeserver"), ("loki-host", "loki-box"), ("LOKI-BOX", "LOKI-BOX"), ("monitor.lan", "monitor.example")]
TEXT = ("application/json", "text/html", "text/javascript", "application/javascript", "text/css", "text/plain")
UP = int(sys.argv[2])
HOP = {"connection", "keep-alive", "transfer-encoding", "content-length", "content-encoding", "upgrade"}

def rename(b: bytes) -> bytes:
    for a, z in RENAME:
        b = b.replace(a.encode(), z.encode())
    return b

class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def _go(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0) or 0))
        hdrs = {k: v for k, v in self.headers.items() if k.lower() not in HOP | {"accept-encoding", "host"}}
        c = http.client.HTTPConnection("127.0.0.1", UP, timeout=300)
        c.request(self.command, self.path, body=body or None, headers=hdrs)
        r = c.getresponse()
        ctype = r.getheader("Content-Type", "")
        self.send_response(r.status)
        for k, v in r.getheaders():
            if k.lower() not in HOP:
                self.send_header(k, v)
        if any(ctype.startswith(t) for t in TEXT):
            data = rename(r.read())
            self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
        else:
            self.send_header("Transfer-Encoding", "chunked"); self.end_headers()
            while chunk := r.read1(65536):
                self.wfile.write(b"%x\r\n%s\r\n" % (len(chunk), chunk)); self.wfile.flush()
            self.wfile.write(b"0\r\n\r\n")
        c.close()
    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = _go

ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
