"""Runs the integration scenarios in tests/scenarios. Start it with tests/run.sh."""
import os
import sys
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
# Python's isolated mode (-I) leaves the script's folder off the import path.
sys.path.insert(0, HERE)

import importlib  # noqa: E402

import harness  # noqa: E402
from support import Pending  # noqa: E402


def discover():
    """Every test_ function in scenarios/*.py, in file order and then definition order."""
    found = []
    folder = os.path.join(HERE, "scenarios")
    for filename in sorted(os.listdir(folder)):
        if filename.endswith(".py") and not filename.startswith("_"):
            module = importlib.import_module("scenarios." + filename[:-3])
            found += [(name, function) for name, function in vars(module).items()
                      if name.startswith("test_") and function.__module__ == module.__name__]
    names = [name for name, _ in found]
    assert len(names) == len(set(names)), "two scenarios share a name"
    return found


def list_differences():
    """Every intended difference between the current bot and the new program."""
    discover()
    for ident, name, legacy, rust in sorted(harness.DIFFERENCES):
        print(f"{ident:4} {name}\n       now:  {legacy}\n       new:  {rust}")
    return 0


def main():
    if "--differences" in sys.argv[1:]:
        return list_differences()
    wanted = sys.argv[1] if len(sys.argv) > 1 else ""
    tests = [(n, f) for n, f in discover() if wanted in n]
    if not tests:
        print(f"no scenario matches {wanted!r}")
        return 2
    failed = []
    pending = []
    # A target may say which scenario files it can run so far; the rest are pending.
    runnable = getattr(harness.target, "RUNNABLE", None)
    waiting = getattr(harness.target, "WAITING", {})
    unknown = set(waiting) - {name for name, _ in discover()}
    assert not unknown, f"the target waits on scenarios that do not exist: {sorted(unknown)}"
    try:
        harness.start_stack()
        for name, test in tests:
            module = test.__module__.split(".")[-1]
            if runnable is not None and module not in runnable:
                pending.append(name)
                print(f"PENDING {name} (the {harness.TARGET_NAME} target cannot run '{module}' scenarios yet)", flush=True)
                continue
            if name in waiting:
                pending.append(name)
                print(f"PENDING {name} (waits for {waiting[name]})", flush=True)
                continue
            try:
                test()
                print(f"PASS {name}", flush=True)
            except Pending as why:
                pending.append(name)
                print(f"PENDING {name} ({why})", flush=True)
            except Exception:
                failed.append(name)
                print(f"FAIL {name}\n{traceback.format_exc()}", flush=True)
    finally:
        if not os.environ.get("KEEP"):
            harness.stop_stack()
    passed = len(tests) - len(failed) - len(pending)
    print(f"{passed} passed, {len(failed)} failed, {len(pending)} pending")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
