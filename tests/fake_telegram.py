"""Minimal stand-in for the Telegram Bot API and CAPTCHA services, controlled by the test runner."""
import json
import re
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

lock = threading.Lock()
state = {}


def reset(options=None):
    state.clear()
    state.update(updates=[], calls=[], captcha=[], next_update=1, next_message=1000, polls=0,
                 options=options or {})


def handle_api(method, params):
    """Returns (ok, result_or_description)."""
    options = state["options"]
    if method == "getMe":
        return True, {"id": 1, "is_bot": True, "first_name": "Test", "username": "TestBot"}
    if method == "getUpdates":
        state["polls"] += 1
        offset = int(params.get("offset", 0))
        # As in the real API, asking for an offset confirms everything before it.
        state["updates"] = [u for u in state["updates"] if u["update_id"] >= offset]
        return True, state["updates"][:int(params.get("limit", 100))]

    call = {"method": method, "params": params, "ok": True}
    state["calls"].append(call)
    if method == "sendMessage":
        unsendable = options.get("reject_text")
        if options.get("reject_all_sends") or (unsendable and unsendable in params["text"]):
            call["ok"] = False
            return False, "Forbidden: bot can't send that message"
        # Anything tag-like other than a few allowed tags is treated as bad HTML.
        if params.get("parse_mode") == "HTML" and re.search(r"<(?!/?(b|i|a|code|pre)\b)", params["text"]):
            call["ok"] = False
            return False, "Bad Request: can't parse entities"
        state["next_message"] += 1
        return True, {"message_id": state["next_message"], "date": int(time.time()),
                      "chat": {"id": int(params["chat_id"])}}
    if method == "getChatMember":
        return True, {"status": "administrator",
                      "user": {"id": int(params["user_id"]),
                               "first_name": options.get("member_name", "Alice")}}
    if method == "getUserProfilePhotos":
        # A malformed result makes the kicknoicons filter throw.
        return True, True if options.get("bad_profile_photos") else {"total_count": 1}
    return True, True


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        with lock:
            self.reply(200, {"calls": state["calls"], "polls": state["polls"], "captcha": state["captcha"],
                             "pending": len(state["updates"])})

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        if self.path == "/_reset":
            with lock:
                reset(json.loads(raw or "{}"))
            return self.reply(200, {})
        if self.path == "/_push":
            with lock:
                update = {"update_id": state["next_update"], "message": json.loads(raw)}
                state["next_update"] += 1
                state["updates"].append(update)
            return self.reply(200, update)

        if self.path.startswith("/captcha/"):
            fields = urllib.parse.parse_qs(raw, keep_blank_values=True)
            with lock:
                state["captcha"].append(fields)
            # Like PHP, the last of any repeated field wins.
            token = fields.get("response", [""])[-1]
            if token == "service-broken":
                return self.reply(500, "not a verdict")
            return self.reply(200, {"success": token == "good-token"})

        method = self.path.rsplit("/", 1)[-1]
        params = dict(urllib.parse.parse_qsl(raw, keep_blank_values=True))
        if method == "getUpdates":
            time.sleep(0.3)
        slow = state["options"].get("slow_text")
        stall = method == "sendMessage" and slow and slow in params.get("text", "")
        with lock:
            ok, result = handle_api(method, params)
        if stall:
            time.sleep(15)  # Holds the bot in the middle of an update.
        if ok:
            return self.reply(200, {"ok": True, "result": result})
        return self.reply(400, {"ok": False, "error_code": 400, "description": result})


reset()
ThreadingHTTPServer(("0.0.0.0", 8081), Handler).serve_forever()
