#!/usr/bin/env python3
import argparse
import io
import json
import re
import sys
import zipfile
import zlib
from pathlib import Path, PurePosixPath

REPO = Path(__file__).resolve().parents[2]
DEFAULT_RE_ROOT = REPO.parent / "re"
VERSION = re.compile(r"[0-9A-Za-z][0-9A-Za-z._-]*")
ENTRY_PATH = re.compile(r"[a-z0-9_.\-]+(/[a-z0-9_.\-]+)*")
DATA_PREFIX = "data/minecraft/"
SUFFIX = ".json"
EXCLUDED = {"tags", "datapacks"}


def fail(message, code=2):
    print(message, file=sys.stderr)
    raise SystemExit(code)


def jar_names(version, jar):
    inner = f"META-INF/versions/{version}/server-{version}.jar"
    with zipfile.ZipFile(jar) as bundler:
        if inner not in bundler.namelist():
            fail(f"{jar} has no {inner}")
        with zipfile.ZipFile(io.BytesIO(bundler.read(inner))) as game:
            return [name.removeprefix(DATA_PREFIX) for name in game.namelist() if name.startswith(DATA_PREFIX)]


def folder_names(folder):
    if not folder.is_dir():
        fail(f"cannot read {folder}", 1)
    return [path.relative_to(folder).as_posix() for path in folder.rglob(f"*{SUFFIX}") if path.is_file()]


def entries(names):
    folders = {}
    for name in names:
        if not name.endswith(SUFFIX):
            continue
        path = name.removesuffix(SUFFIX)
        parts = PurePosixPath(path).parts
        if not parts or parts[0] in EXCLUDED:
            continue
        if not ENTRY_PATH.fullmatch(path) or ".." in parts:
            fail(f"unexpected entry path {name!r}")
        for depth in range(1, len(parts)):
            folder = "/".join(parts[:depth])
            folders.setdefault(folder, set()).add("minecraft:" + "/".join(parts[depth:]))
    if not folders:
        fail("no vanilla entry found")
    return {folder: sorted(found) for folder, found in folders.items()}


def write_report(target, content):
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(content, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def main(arguments=None):
    parser = argparse.ArgumentParser()
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("version", nargs="?")
    source.add_argument("--reference", action="store_true")
    parser.add_argument("--re-root", type=Path, default=DEFAULT_RE_ROOT)
    args = parser.parse_args(arguments)
    if args.version is not None and not VERSION.fullmatch(args.version):
        fail(f"unexpected version name {args.version!r}")
    try:
        if args.reference:
            names = folder_names(args.re_root / "server" / "data" / "minecraft")
            base = args.re_root / "datagen"
        else:
            base = args.re_root / "versions" / args.version
            names = jar_names(args.version, base / "server.jar")
        write_report(base / "generated" / "reports" / "synced.json", entries(names))
    except (zipfile.BadZipFile, zlib.error) as error:
        fail(f"invalid jar: {error}")
    except OSError as error:
        fail(f"cannot read or write: {error}", 1)
    return 0


if __name__ == "__main__":
    sys.exit(main())
