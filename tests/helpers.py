"""Shared loading and helper utilities for tests."""
import functools
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import unittest


REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
SCRIPT_DIR = os.path.join(REPO_ROOT, "scripts")
FIXTURES_DIR = os.path.join(os.path.dirname(__file__), "fixtures")
MANIFEST_PATH = os.path.join(REPO_ROOT, "system", "lumeshell-session", "Cargo.toml")

if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)


def import_script(module_name, filename):
    path = os.path.join(SCRIPT_DIR, filename)
    spec = importlib.util.spec_from_file_location(module_name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def read_fixture(filename):
    with open(os.path.join(FIXTURES_DIR, filename), encoding="utf-8") as fixture:
        return fixture.read()


@functools.lru_cache(maxsize=1)
def session_bin():
    explicit = os.environ.get("LUMESHELL_SESSION_BIN", "").strip()
    if explicit and os.path.isfile(explicit) and os.access(explicit, os.X_OK):
        return explicit

    debug_bin = os.path.join(
        REPO_ROOT,
        "system",
        "lumeshell-session",
        "target",
        "debug",
        "lumeshell-session",
    )
    release_bin = os.path.join(
        REPO_ROOT,
        "system",
        "lumeshell-session",
        "target",
        "release",
        "lumeshell-session",
    )
    if os.environ.get("LUMESHELL_PREBUILT_SESSION") == "1":
        for candidate in (debug_bin, release_bin):
            if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
                return candidate

    cargo = shutil.which("cargo")
    if cargo:
        subprocess.run(
            [
                cargo,
                "build",
                "--locked",
                "--offline",
                "--manifest-path",
                MANIFEST_PATH,
                "--bin",
                "lumeshell-session",
            ],
            check=True,
            timeout=180,
        )
        if os.path.isfile(debug_bin) and os.access(debug_bin, os.X_OK):
            return debug_bin

    for candidate in (debug_bin, release_bin, "/usr/lib/lume-shell/lumeshell-session"):
        if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate

    raise unittest.SkipTest("lumeshell-session binary and cargo not available")


def run_session(*args, env=None, timeout=10):
    return subprocess.run(
        [session_bin(), *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
        timeout=timeout,
    )


def run_session_json(*args, env=None, timeout=10):
    proc = run_session(*args, env=env, timeout=timeout)
    return proc.returncode, json.loads(proc.stdout), proc.stderr
