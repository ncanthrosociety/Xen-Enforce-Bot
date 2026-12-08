"""Minimal stand-in for the Telegram Bot API and CAPTCHA services, controlled by the test runner."""
import json
import os
import re
import ssl
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

lock = threading.Lock()
state = {}
# Not part of `state`, so a reset does not set them back: each reset starts a new epoch, and
# each release answers every long poll being held.
counters = {"epoch": 0, "release": 0}


def reset(options=None):
    counters["epoch"] += 1
    state.clear()
    state.update(updates=[], calls=[], captcha=[], tls_connections=0, next_update=1, next_message=1000, polls=0,
                 polls_started=0, idle_polls=0,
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

    call = {"method": method, "params": params, "ok": True, "at": time.time()}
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
        call["message_id"] = state["next_message"]
        return True, {"message_id": state["next_message"], "date": int(time.time()),
                      "chat": {"id": int(params["chat_id"])}}
    if method == "getChatMember":
        return True, {"status": options.get("member_status", "administrator"),
                      "user": {"id": int(params["user_id"]),
                               "first_name": options.get("member_name", "Alice")}}
    if method == "getUserProfilePhotos":
        if options.get("photo_lookup_fails"):
            call["ok"] = False
            return False, "Bad Request: user not found"
        # A malformed result makes the kicknoicons filter throw.
        if options.get("bad_profile_photos"):
            return True, True
        return True, {"total_count": options.get("photo_count", 1)}
    # Bans, unbans and restrictions are recorded above and accepted.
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

    def wait_for_updates(self, params):
        """Long polling: with a timeout, hold the request until something arrives or time is up."""
        wait = min(int(params.get("timeout", 0) or 0), 30)
        if wait <= 0:
            time.sleep(0.3)
            return
        offset = int(params.get("offset", 0))
        deadline = time.time() + wait
        with lock:
            before = dict(counters)
        while time.time() < deadline:
            with lock:
                if counters != before or any(u["update_id"] >= offset for u in state["updates"]):
                    return
            time.sleep(0.1)

    def do_GET(self):
        with lock:
            self.reply(200, {"calls": state["calls"], "polls": state["polls"], "captcha": state["captcha"],
                             "tls_connections": state["tls_connections"], "pending": len(state["updates"]),
                             "polls_started": state["polls_started"], "idle_polls": state["idle_polls"]})

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        if self.path == "/_reset":
            with lock:
                reset(json.loads(raw or "{}"))
            return self.reply(200, {})
        if self.path == "/_release":
            with lock:
                counters["release"] += 1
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
        epoch = None
        if method == "getUpdates":
            with lock:
                epoch = counters["epoch"]
                state["polls_started"] += 1
            self.wait_for_updates(params)
        slow = state["options"].get("slow_text")
        stall = method == "sendMessage" and slow and slow in params.get("text", "")
        with lock:
            if epoch is not None and epoch != counters["epoch"]:
                # Held since before a reset: its offset must not confirm the new updates.
                ok, result = True, []
            else:
                ok, result = handle_api(method, params)
                if method == "getUpdates" and int(params.get("timeout", 0) or 0) > 0 and not result:
                    state["idle_polls"] += 1
        if stall:
            time.sleep(15)  # Holds the bot in the middle of an update.
        if ok:
            return self.reply(200, {"ok": True, "result": result})
        return self.reply(400, {"ok": False, "error_code": 400, "description": result})


class TlsServer(ThreadingHTTPServer):
    """Counts every connection, then wraps it; a failed handshake only ends that connection."""
    context = None

    def get_request(self):
        connection, address = super().get_request()
        with lock:
            state["tls_connections"] += 1
        return self.context.wrap_socket(connection, server_side=True, do_handshake_on_connect=False), address

    def handle_error(self, request, client_address):
        pass


reset()
if os.path.exists("/certs/cert.pem"):
    # A certificate no client trusts, made by the test run. Serves the same CAPTCHA paths.
    TlsServer.context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    TlsServer.context.load_cert_chain("/certs/cert.pem", "/certs/key.pem")
    threading.Thread(target=TlsServer(("0.0.0.0", 8443), Handler).serve_forever, daemon=True).start()
ThreadingHTTPServer(("0.0.0.0", 8081), Handler).serve_forever()
