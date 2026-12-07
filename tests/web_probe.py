"""One request to the web stack through nginx, for ./tests/rust.sh.

  web_probe.py METHOD PATH [BODY | @N]    @N sends N bytes of 'a'

Prints the status after redirects, then LEAK:<word> for anything that must never be shown.
"""
import sys
import urllib.error
import urllib.request

LEAKS = ("panicked", "sqlx", "postgres", "PgDatabaseError", "relation \"", "/app/src", "Traceback",
         "RUST_BACKTRACE", "stack backtrace")

method, path = sys.argv[1], sys.argv[2]
raw = sys.argv[3] if len(sys.argv) > 3 else None
if raw is None:
    data = None
elif raw.startswith("@"):
    data = b"a" * int(raw[1:])
else:
    data = raw.encode()
request = urllib.request.Request("http://nginx:80" + path, data=data, method=method)
try:
    with urllib.request.urlopen(request, timeout=30) as response:
        status, body = response.status, response.read().decode("utf-8", "replace")
except urllib.error.HTTPError as error:
    status, body = error.code, error.read().decode("utf-8", "replace")
except Exception as error:  # the connection itself was refused or reset
    status, body = 0, ""
print(status)
for word in LEAKS:
    if word in body:
        print("LEAK:" + word)
