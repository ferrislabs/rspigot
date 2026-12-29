#!/usr/bin/env python3
import argparse
import hashlib
import http.client
import json
import os
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path, PurePosixPath
from typing import NamedTuple
from urllib.parse import urlsplit

REPO = Path(__file__).resolve().parents[2]
DEFAULT_RE_ROOT = REPO.parent / "re"
MANIFEST_URL = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
ALLOWED_HOSTS = ("piston-meta.mojang.com", "piston-data.mojang.com", "libraries.minecraft.net")
GENERATOR_MAIN = "net.minecraft.data.Main"
TIMEOUT_SECONDS = 600
FIRST_PRINTABLE = 32


class Download(NamedTuple):
    url: str
    sha1: str
    size: int | None
    path: str


def fail(message, code=2):
    print(message, file=sys.stderr)
    raise SystemExit(code)


def check_url(url):
    try:
        parts = urlsplit(url) if isinstance(url, str) and url.isascii() else None
    except ValueError:
        parts = None
    if parts is None or parts.scheme != "https" or parts.netloc not in ALLOWED_HOSTS:
        fail(f"refused URL, not HTTPS on a Mojang host: {url}")


class CheckedRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, stream, code, message, headers, url):
        check_url(url)
        return super().redirect_request(request, stream, code, message, headers, url)


def download_bytes(url):
    with urllib.request.build_opener(CheckedRedirects).open(url, timeout=TIMEOUT_SECONDS) as response:
        return response.read()


def run_command(command, directory):
    return subprocess.run(command, cwd=directory, stdout=sys.stderr).returncode


def get(download, url):
    try:
        return download(url)
    except (OSError, http.client.HTTPException) as error:
        fail(f"cannot download {url}: {error}", 1)


def parse_json(data, url):
    try:
        return json.loads(data)
    except ValueError:
        fail(f"invalid JSON from {url}", 1)


def find_version(manifest, version):
    try:
        for entry in manifest["versions"]:
            if entry["id"] == version:
                return entry["url"], entry["sha1"]
    except (KeyError, TypeError):
        fail("unexpected shape of the version manifest")
    fail(f"unknown version: {version}")


def server_download(document):
    entry = document["downloads"]["server"]
    return Download(entry["url"], entry["sha1"], entry["size"], "server.jar")


def client_download(document, version):
    entry = document["downloads"]["client"]
    return Download(entry["url"], entry["sha1"], entry["size"], f"client/{version}.jar")


def library_path(path):
    parts = PurePosixPath(path).parts
    unsafe = not parts or parts[0] == "/" or ".." in parts or "\\" in path
    if unsafe or any(ord(character) < FIRST_PRINTABLE for character in path):
        fail(f"unsafe library path: {path!r}")
    return f"client/libraries/{path}"


def library_downloads(document):
    found = []
    for library in document["libraries"]:
        artifact = library.get("downloads", {}).get("artifact")
        if "rules" in library or artifact is None:
            continue
        found.append(Download(artifact["url"], artifact["sha1"], None, library_path(artifact["path"])))
    return found


def planned_downloads(document, version, client):
    try:
        planned = [server_download(document)]
        if client:
            planned += [client_download(document, version), *library_downloads(document)]
    except (KeyError, TypeError, AttributeError):
        fail(f"unexpected shape of the version file of {version}")
    for entry in planned:
        check_url(entry.url)
    return planned


def sha1_of(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha1").hexdigest()


def fetch_file(folder, entry, download):
    path = folder / entry.path
    if not path.resolve().is_relative_to(folder.resolve()):
        fail(f"unsafe path, outside the version folder: {entry.path}")
    if path.is_file() and sha1_of(path) == entry.sha1:
        return path
    data = get(download, entry.url)
    actual = hashlib.sha1(data).hexdigest()
    if actual != entry.sha1:
        fail(f"wrong sha1 for {entry.url}: expected {entry.sha1}, got {actual}", 1)
    if entry.size is not None and len(data) != entry.size:
        fail(f"wrong size for {entry.url}: expected {entry.size}, got {len(data)}", 1)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return path


def find_java(option):
    if option:
        candidate = option
    elif os.environ.get("JAVA_HOME"):
        candidate = str(Path(os.environ["JAVA_HOME"]) / "bin" / "java")
    else:
        candidate = "java"
    found = shutil.which(candidate)
    if found is None:
        fail(f"java not found: {candidate}")
    return os.path.abspath(found)


def generate_reports(folder, server, java, run):
    output = folder / "generated"
    packets = output / "reports" / "packets.json"
    if packets.exists():
        return
    command = [find_java(java), f"-DbundlerMainClass={GENERATOR_MAIN}", "-jar", str(server)]
    command += ["--reports", "--output", str(output)]
    working = folder / "run"
    working.mkdir(parents=True, exist_ok=True)
    code = run(command, working)
    if code != 0:
        packets.unlink(missing_ok=True)
        fail(f"the data generator failed with exit code {code}", 1)
    if not packets.exists():
        fail(f"the data generator did not write {packets}", 1)


def fetch(args, download, run):
    manifest = parse_json(get(download, MANIFEST_URL), MANIFEST_URL)
    url, sha1 = find_version(manifest, args.version)
    if args.version in (".", "..") or "/" in args.version or "\\" in args.version:
        fail(f"unsafe version name: {args.version}")
    check_url(url)
    folder = args.re_root.resolve() / "versions" / args.version
    version_file = fetch_file(folder, Download(url, sha1, None, "version.json"), download)
    document = parse_json(version_file.read_bytes(), url)
    server, *others = planned_downloads(document, args.version, args.client)
    jar = fetch_file(folder, server, download)
    generate_reports(folder, jar, args.java, run)
    for entry in others:
        fetch_file(folder, entry, download)
    print(folder)


def main(arguments=None, download=download_bytes, run=run_command):
    parser = argparse.ArgumentParser()
    parser.add_argument("version")
    parser.add_argument("--client", action="store_true")
    parser.add_argument("--re-root", type=Path, default=DEFAULT_RE_ROOT)
    parser.add_argument("--java")
    args = parser.parse_args(arguments)
    try:
        fetch(args, download, run)
    except OSError as error:
        fail(f"cannot complete the download of {args.version}: {error}", 1)
    return 0


if __name__ == "__main__":
    sys.exit(main())
