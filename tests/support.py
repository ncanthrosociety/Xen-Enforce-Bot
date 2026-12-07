"""Plumbing every target and the harness share: the fake API, web requests and waiting."""
import json
import os
import subprocess
import tempfile
import time
import types
import urllib.error
import urllib.parse
import urllib.request

GROUP = -1009999

# Addresses of the running stack, and where the bot's log comes from (set by the target).
class Pending(Exception):
    """The target cannot do this yet. The scenario is reported as pending, never as passed."""


state = types.SimpleNamespace(fake_url=None, web_url=None, logs=lambda: "")


def http(path, body=None):
    """Talks to the fake Telegram API."""
    data = None if body is None else json.dumps(body).encode()
    with urllib.request.urlopen(state.fake_url + path, data=data, timeout=10) as response:
        return json.load(response)


def fetch(path, form=None):
    """Requests a page, following redirects, and returns its HTML."""
    data = None if form is None else urllib.parse.urlencode(form).encode()
    try:
        with urllib.request.urlopen(state.web_url + path, data=data, timeout=20) as response:
            return response.read().decode()
    except urllib.error.HTTPError as error:
        return f"HTTP {error.code}\n{error.read().decode()}"


def wait_for(what, condition, timeout=60):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            value = condition()
        except (OSError, RuntimeError):
            value = None
        if value:
            return value
        time.sleep(0.5)
    what = what() if callable(what) else what
    raise AssertionError(f"timed out waiting for {what}\n--- bot log ---\n{state.logs()[-3000:]}")


def make_certificate():
    """A self-signed certificate for the fake service, valid for a day, in a new temporary folder."""
    folder = tempfile.mkdtemp(prefix="xeb-test-cert-")
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                    "-subj", "/CN=telegram", "-addext", "subjectAltName=DNS:telegram,IP:127.0.0.1",
                    "-keyout", os.path.join(folder, "key.pem"), "-out", os.path.join(folder, "cert.pem")],
                   check=True, capture_output=True)
    # The fake runs as another user inside its container; this key protects nothing.
    os.chmod(folder, 0o755)
    for name in ("key.pem", "cert.pem"):
        os.chmod(os.path.join(folder, name), 0o644)
    return folder
