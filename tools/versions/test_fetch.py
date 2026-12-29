import contextlib
import hashlib
import importlib.util
import io
import json
import os
import sys
import tempfile
import unittest
import urllib.request
from pathlib import Path
from unittest import mock

TOOLS = Path(__file__).resolve().parent
META = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
VERSION_URL = "https://piston-meta.mojang.com/v1/packages/x/26.3.json"
SERVER_URL = "https://piston-data.mojang.com/v1/objects/s/server.jar"
CLIENT_URL = "https://piston-data.mojang.com/v1/objects/c/client.jar"
LIBRARY_URL = "https://libraries.minecraft.net/a/b/1/b-1.jar"
SERVER = b"server bytes"
CLIENT = b"client bytes"
LIBRARY = b"library bytes"


def load_tool():
    spec = importlib.util.spec_from_file_location("fetch", TOOLS / "fetch.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def sha1(data):
    return hashlib.sha1(data).hexdigest()


def download_entry(url, data, **extra):
    return dict({"url": url, "sha1": sha1(data), "size": len(data)}, **extra)


def library(path="a/b/1/b-1.jar", url=LIBRARY_URL, data=LIBRARY):
    return {"name": "a:b:1", "downloads": {"artifact": download_entry(url, data, path=path)}}


def version_file(libraries=None, server=None, client=None):
    return {
        "id": "26.3",
        "downloads": {
            "server": server or download_entry(SERVER_URL, SERVER),
            "client": client or download_entry(CLIENT_URL, CLIENT),
        },
        "libraries": [library()] if libraries is None else libraries,
    }


class FetchTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.folder = self.root / "versions" / "26.3"
        self.tool = load_tool()
        self.requested = []
        self.ran = []
        self.files = {SERVER_URL: SERVER, CLIENT_URL: CLIENT, LIBRARY_URL: LIBRARY}
        self.serve(version_file())

    def serve(self, document, version_url=VERSION_URL):
        data = json.dumps(document).encode()
        self.files[VERSION_URL] = data
        self.files[META] = json.dumps(
            {
                "versions": [
                    {"id": "26.3", "url": version_url, "sha1": sha1(data)},
                    {"id": "26.2", "url": "https://piston-meta.mojang.com/v1/packages/y/26.2.json", "sha1": "0" * 40},
                ]
            }
        ).encode()

    def download(self, url):
        self.requested.append(url)
        value = self.files[url]
        if isinstance(value, Exception):
            raise value
        return value

    def run_java(self, command, directory):
        self.ran.append((command, directory, (self.folder / "server.jar").read_bytes()))
        reports = self.folder / "generated" / "reports"
        reports.mkdir(parents=True, exist_ok=True)
        (reports / "packets.json").write_text("{}")
        return 0

    def run_tool(self, *extra, version="26.3", java=True):
        errors = io.StringIO()
        arguments = [version, "--re-root", str(self.root)]
        if java:
            arguments += ["--java", sys.executable]
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(io.StringIO()):
            try:
                code = self.tool.main(arguments + list(extra), download=self.download, run=self.run_java)
            except SystemExit as stop:
                code = stop.code
        return code or 0, errors.getvalue()

    def assert_fails(self, code, message, *extra, **options):
        result, errors = self.run_tool(*extra, **options)
        self.assertEqual(result, code, errors)
        self.assertIn(message, errors)
        self.assertEqual(len(errors.strip().splitlines()), 1)

    def test_the_manifest_gives_the_url_and_hash_of_the_version(self):
        manifest = json.loads(self.files[META])
        self.assertEqual(self.tool.find_version(manifest, "26.3"), (VERSION_URL, sha1(self.files[VERSION_URL])))

    def test_an_unknown_version_exits_2_and_names_it(self):
        self.assert_fails(2, "99.9", version="99.9")
        self.assertEqual(self.requested, [META])

    def test_the_server_download_is_read_from_the_version_file(self):
        self.assertEqual(
            self.tool.server_download(version_file()),
            self.tool.Download(SERVER_URL, sha1(SERVER), len(SERVER), "server.jar"),
        )

    def test_only_libraries_without_rules_and_with_an_artifact_are_kept(self):
        ruled = dict(library("r/r.jar"), rules=[{"action": "allow"}])
        bare = {"name": "n:n:1", "downloads": {}}
        kept = self.tool.library_downloads(version_file([library(), ruled, bare]))
        self.assertEqual([entry.path for entry in kept], ["client/libraries/a/b/1/b-1.jar"])

    def test_an_unsafe_library_path_exits_2(self):
        for path in ("../../x.jar", "/etc/x.jar", "a/../../x.jar", "a\\..\\x.jar", "", "a/\x00b.jar", "a/\nb.jar"):
            with self.subTest(path=path):
                self.requested.clear()
                self.serve(version_file([library(path)]))
                self.assert_fails(2, "library path", "--client")
                self.assertNotIn(SERVER_URL, self.requested)

    def test_a_url_outside_the_allowed_hosts_exits_2_before_any_download(self):
        bad = (
            "https://example.com/x.jar",
            "http://piston-data.mojang.com/x.jar",
            "https://piston-data.mojang.com@example.com/x.jar",
            "file:///etc/passwd",
            "https://xpiston-data.mojang.com/x.jar",
            "https://piston-data.mojang.com:444/x.jar",
            "https://[x/y.jar",
            "https://piston-data.mojang.com/\u00e9.jar",
        )
        for url in bad:
            with self.subTest(url=url):
                for document in (
                    version_file(server=download_entry(url, SERVER)),
                    version_file(client=download_entry(url, CLIENT)),
                    version_file([library(url=url)]),
                ):
                    self.requested.clear()
                    self.serve(document)
                    self.assert_fails(2, url, "--client")
                    self.assertEqual(self.requested, [META, VERSION_URL])
                    self.assertFalse((self.folder / "server.jar").exists())

    def test_a_bad_version_url_exits_2(self):
        self.serve(version_file(), version_url="https://example.com/26.3.json")
        self.assert_fails(2, "example.com")
        self.assertEqual(self.requested, [META])

    def test_a_wrong_hash_deletes_the_file_and_exits_1(self):
        self.files[SERVER_URL] = b"tampered!!!!"
        self.assert_fails(1, sha1(SERVER))
        self.assertFalse((self.folder / "server.jar").exists())
        self.assertEqual(self.ran, [])

    def test_a_file_that_links_out_of_the_version_folder_exits_2(self):
        outside = self.root / "outside.txt"
        outside.write_bytes(b"kept")
        self.folder.mkdir(parents=True)
        (self.folder / "server.jar").symlink_to(outside)
        self.assert_fails(2, "outside the version folder")
        self.assertEqual(outside.read_bytes(), b"kept")
        self.assertNotIn(SERVER_URL, self.requested)

    def test_a_folder_that_links_out_of_the_version_folder_exits_2(self):
        outside = self.root / "outside"
        outside.mkdir()
        self.folder.mkdir(parents=True)
        (self.folder / "client").symlink_to(outside, target_is_directory=True)
        self.assert_fails(2, "outside the version folder", "--client")
        self.assertEqual(list(outside.iterdir()), [])

    def test_a_wrong_hash_names_the_actual_hash(self):
        self.files[SERVER_URL] = b"tampered!!!!"
        self.assert_fails(1, sha1(b"tampered!!!!"))

    def test_a_wrong_size_deletes_the_file_and_exits_1(self):
        self.serve(version_file(server=dict(download_entry(SERVER_URL, SERVER), size=1)))
        self.assert_fails(1, "size")
        self.assertFalse((self.folder / "server.jar").exists())

    def test_a_wrong_library_hash_exits_1(self):
        self.files[LIBRARY_URL] = b"other"
        self.assert_fails(1, sha1(LIBRARY), "--client")
        self.assertFalse((self.folder / "client" / "libraries" / "a" / "b" / "1" / "b-1.jar").exists())

    def test_files_already_present_are_not_downloaded_again(self):
        self.assertEqual(self.run_tool("--client")[0], 0)
        self.requested.clear()
        self.assertEqual(self.run_tool("--client")[0], 0)
        self.assertEqual(self.requested, [META])

    def test_the_generator_runs_after_the_hash_check(self):
        self.assertEqual(self.run_tool()[0], 0)
        command, directory, jar = self.ran[0]
        self.assertEqual(
            command,
            [
                sys.executable,
                "-DbundlerMainClass=net.minecraft.data.Main",
                "-jar",
                str(self.folder / "server.jar"),
                "--reports",
                "--output",
                str(self.folder / "generated"),
            ],
        )
        self.assertEqual(directory, self.folder / "run")
        self.assertEqual(jar, SERVER)

    def test_the_generator_does_not_run_when_the_reports_exist(self):
        reports = self.folder / "generated" / "reports"
        reports.mkdir(parents=True)
        (reports / "packets.json").write_text("{}")
        self.assertEqual(self.run_tool()[0], 0)
        self.assertEqual(self.ran, [])

    def test_a_failing_generator_exits_1_and_leaves_no_packet_report(self):
        def broken(command, directory):
            reports = self.folder / "generated" / "reports"
            reports.mkdir(parents=True)
            (reports / "packets.json").write_text("{")
            return 3

        self.run_java = broken
        self.assert_fails(1, "data generator")
        self.assertFalse((self.folder / "generated" / "reports" / "packets.json").exists())

    def test_missing_java_exits_2(self):
        with mock.patch.dict(os.environ, {"PATH": str(self.root), "JAVA_HOME": ""}):
            self.assert_fails(2, "java", java=False)
        self.assertEqual(self.ran, [])

    def test_java_comes_from_java_home(self):
        binary = self.root / "jdk" / "bin" / "java"
        binary.parent.mkdir(parents=True)
        binary.write_text("")
        binary.chmod(0o755)
        with mock.patch.dict(os.environ, {"JAVA_HOME": str(self.root / "jdk")}):
            self.assertEqual(self.run_tool(java=False)[0], 0)
        self.assertEqual(self.ran[0][0][0], str(binary))

    def test_no_client_file_is_requested_without_the_flag(self):
        self.assertEqual(self.run_tool()[0], 0)
        self.assertEqual(self.requested, [META, VERSION_URL, SERVER_URL])
        self.assertFalse((self.folder / "client").exists())

    def test_the_client_and_its_libraries_are_written(self):
        self.assertEqual(self.run_tool("--client")[0], 0)
        self.assertEqual((self.folder / "client" / "26.3.jar").read_bytes(), CLIENT)
        self.assertEqual((self.folder / "client" / "libraries" / "a" / "b" / "1" / "b-1.jar").read_bytes(), LIBRARY)
        self.assertEqual((self.folder / "version.json").read_bytes(), self.files[VERSION_URL])

    def test_a_network_error_exits_1_with_the_url(self):
        self.files[SERVER_URL] = OSError("unreachable")
        self.assert_fails(1, SERVER_URL)

    def test_a_redirect_is_followed_only_to_an_allowed_host(self):
        handler = self.tool.CheckedRedirects()
        request = urllib.request.Request(SERVER_URL)
        for url in ("https://example.com/x.jar", "http://piston-data.mojang.com/x.jar"):
            with self.subTest(url=url):
                errors = io.StringIO()
                with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit) as stop:
                    handler.redirect_request(request, None, 302, "Found", {}, url)
                self.assertEqual(stop.exception.code, 2)
                self.assertIn(url, errors.getvalue())
        followed = handler.redirect_request(request, None, 302, "Found", {}, CLIENT_URL)
        self.assertEqual(followed.full_url, CLIENT_URL)


if __name__ == "__main__":
    unittest.main()
