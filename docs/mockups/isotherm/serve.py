"""Serves the mockups and stores the comments of the gallery in comments.json.

Usage: python3 serve.py [port]

GET  /api/comments              all comments
POST /api/comments              a new comment: {screen, x, y, text, author}
POST /api/comments/<id>         a change: {reply, author} or {resolved} or {delete}
"""
import json
import os
import sys
import threading
import time
import uuid
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
STORE = os.path.join(HERE, "comments.json")
LOCK = threading.Lock()


def load():
    try:
        with open(STORE) as f:
            return json.load(f)
    except FileNotFoundError:
        return []


def save(comments):
    tmp = STORE + ".tmp"
    with open(tmp, "w") as f:
        json.dump(comments, f, indent=2, ensure_ascii=False)
        f.write("\n")
    os.replace(tmp, STORE)


def now():
    return time.strftime("%Y-%m-%d %H:%M")


class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=HERE, **kwargs)

    def send_json(self, data, status=200):
        body = json.dumps(data, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def end_headers(self):
        # The screens change when they render again.
        if not self.path.startswith("/api/"):
            self.send_header("Cache-Control", "no-cache")
        super().end_headers()

    def do_GET(self):
        if self.path.split("?")[0] == "/api/comments":
            with LOCK:
                return self.send_json(load())
        super().do_GET()

    def do_POST(self):
        parts = self.path.split("?")[0].strip("/").split("/")
        if parts[:2] != ["api", "comments"] or len(parts) > 3:
            return self.send_json({"error": "not found"}, 404)
        try:
            data = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        except ValueError:
            return self.send_json({"error": "bad json"}, 400)
        author = str(data.get("author") or "Anonymous")[:60]
        with LOCK:
            comments = load()
            if len(parts) == 2:
                text = str(data.get("text", "")).strip()
                if not text or not data.get("screen"):
                    return self.send_json({"error": "text and screen are required"}, 400)
                comment = {
                    "id": uuid.uuid4().hex[:8],
                    "screen": str(data["screen"]),
                    "x": min(1.0, max(0.0, float(data.get("x", 0.5)))),
                    "y": min(1.0, max(0.0, float(data.get("y", 0.5)))),
                    "author": author,
                    "text": text,
                    "created": now(),
                    "resolved": False,
                    "replies": [],
                }
                comments.append(comment)
                save(comments)
                return self.send_json(comment, 201)
            comment = next((c for c in comments if c["id"] == parts[2]), None)
            if comment is None:
                return self.send_json({"error": "not found"}, 404)
            if data.get("delete"):
                comments.remove(comment)
            if "resolved" in data:
                comment["resolved"] = bool(data["resolved"])
            if str(data.get("reply", "")).strip():
                comment["replies"].append({"author": author, "text": data["reply"].strip(), "created": now()})
            save(comments)
            return self.send_json(comment)

    def log_message(self, fmt, *args):
        if self.command == "POST":
            super().log_message(fmt, *args)


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8765
    print(f"Serving {HERE} on http://0.0.0.0:{port}/")
    ThreadingHTTPServer(("0.0.0.0", port), Handler).serve_forever()
