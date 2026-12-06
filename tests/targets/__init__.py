"""Targets: the stacks the scenarios can run against. Pick one with TARGET=<name>."""
import importlib
import os


def available():
    folder = os.path.dirname(os.path.abspath(__file__))
    return sorted(f[:-3] for f in os.listdir(folder) if f.endswith(".py") and not f.startswith("_"))


def load(name):
    if name not in available():
        raise SystemExit(f"unknown TARGET {name!r}; available: {', '.join(available())}")
    return importlib.import_module("targets." + name)
