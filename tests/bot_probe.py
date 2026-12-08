"""Drives the fake Telegram for the bot checks in ./tests/rust.sh, from inside the test network.

  bot_probe.py reset [JSON options]      only while the program is stopped: update ids start over
  bot_probe.py say TEXT                  a member's message
  bot_probe.py join NAME                 a member joins
  bot_probe.py replies N                 waits until the bot has tried to send N error replies,
                                         no more follow, and prints their tags
  bot_probe.py pending N                 waits until N updates are unconfirmed
  bot_probe.py polls                     prints how often updates have been asked for
  bot_probe.py polled N                  waits until they have been asked for more than N times

The member's ID and words are searched for in every log afterwards.
"""
import json
import sys
import time
import urllib.request

FAKE = "http://telegram:8081"
GROUP = -1009999
MEMBER = {"id": 777123456, "is_bot": False, "first_name": "Alice"}


def call(path="/", body=None):
    data = None if body is None else json.dumps(body).encode()
    with urllib.request.urlopen(FAKE + path, data=data, timeout=10) as response:
        return json.load(response)


def wait(what, condition):
    deadline = time.time() + 60
    while time.time() < deadline:
        try:
            if condition():
                return
        except OSError:
            pass
        time.sleep(0.2)
    sys.exit(f"timed out waiting for {what}: {call()}")


def push(**content):
    call("/_push", {"message_id": 1, "date": int(time.time()), "from": MEMBER,
                    "chat": {"id": GROUP, "type": "supergroup"}, **content})


def replies():
    return [c["params"]["text"] for c in call()["calls"]
            if c["method"] == "sendMessage" and "ran into an error" in c["params"]["text"]]


command, argument = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ""
if command == "reset":
    wait("the fake", lambda: call("/_reset", json.loads(argument or "{}")) == {})
elif command == "say":
    push(text=argument)
elif command == "join":
    push(new_chat_members=[dict(MEMBER, first_name=argument)])
elif command == "replies":
    wanted = int(argument)
    wait(f"{wanted} error replies", lambda: len(replies()) >= wanted)
    time.sleep(3)  # Time for one too many to show.
    found = replies()
    if len(found) != wanted:
        sys.exit(f"wanted {wanted} error replies, got {len(found)}")
    print(*[text.rsplit(" ", 1)[-1] for text in found])
elif command == "pending":
    wait(f"{argument} unconfirmed updates", lambda: call()["pending"] == int(argument))
elif command == "polls":
    print(call()["polls_started"])
elif command == "polled":
    wait("the bot to ask for updates", lambda: call()["polls_started"] > int(argument))
else:
    sys.exit(f"unknown command {command}")
