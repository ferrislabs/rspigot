import contextlib
import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent


def load_generator():
    spec = importlib.util.spec_from_file_location("gen_packet_ids", TOOLS / "gen_packet_ids.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def table(*keys):
    return {key: {"protocol_id": index} for index, key in enumerate(keys)}


HANDSHAKE = {"serverbound": table("minecraft:intention")}

OLD = {
    "handshake": HANDSHAKE,
    "login": {
        "clientbound": table("minecraft:hello", "minecraft:only_old"),
        "serverbound": table("minecraft:custom_query_answer"),
    },
}

NEW = {
    "handshake": HANDSHAKE,
    "login": {
        "clientbound": table("minecraft:key", "minecraft:only_new"),
        "serverbound": table("minecraft:custom_query_answer"),
    },
}


def entry(variant, number, versions=("1.0",), reports=None):
    return {
        "variant": variant,
        "number": number,
        "game_versions": list(versions),
        "reports": reports or variant,
    }


PROTOCOLS = [entry("V1", 10, ("1.0", "1.1")), entry("V2", 11, ("2.0",))]
REPORTS = {"V1": OLD, "V2": NEW}


def kind_info(text, name):
    start = text.index('name: "%s"' % name)
    block = text[start : text.index("}", start)]
    return "".join(block[block.index("ids:") + 4 :].split()).rstrip(",")


class RenderTest(unittest.TestCase):
    def setUp(self):
        self.text = load_generator().render(PROTOCOLS, REPORTS)

    def test_kinds_are_the_union_and_absent_elsewhere(self):
        self.assertEqual(kind_info(self.text, "minecraft:only_old"), "[Some(1),None]")
        self.assertEqual(kind_info(self.text, "minecraft:only_new"), "[None,Some(1)]")
        self.assertEqual(kind_info(self.text, "minecraft:custom_query_answer"), "[Some(0),Some(0)]")

    def test_a_renamed_packet_gives_two_kinds(self):
        self.assertEqual(kind_info(self.text, "minecraft:hello"), "[Some(0),None]")
        self.assertEqual(kind_info(self.text, "minecraft:key"), "[None,Some(0)]")
        self.assertIn("pub const HELLO: PacketKind = PacketKind(", self.text)
        self.assertIn("pub const KEY: PacketKind = PacketKind(", self.text)

    def test_constant_names(self):
        self.assertIn("pub const CUSTOM_QUERY_ANSWER: PacketKind", self.text)

    def test_protocol_variants_in_number_order(self):
        text = self.text
        self.assertLess(text.index("    V1,"), text.index("    V2,"))
        self.assertIn("pub const ALL: &'static [Protocol] = &[Protocol::V1, Protocol::V2];", text)
        self.assertIn("Protocol::V1 => 10,", text)
        self.assertIn("11 => Some(Protocol::V2),", text)
        self.assertIn('Protocol::V1 => &["1.0", "1.1"],', text)


class MainTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.out = self.root / "ids.rs"
        self.protocols = self.root / "protocols.json"

    def write(self, protocols, reports):
        self.protocols.write_text(json.dumps({"protocols": protocols}))
        for name, packets in reports.items():
            (self.root / name).mkdir(exist_ok=True)
            (self.root / name / "packets.json").write_text(json.dumps(packets))

    def run_tool(self, *extra):
        errors = io.StringIO()
        arguments = ["--protocols", str(self.protocols), "--re-root", str(self.root), "--out", str(self.out)]
        with contextlib.redirect_stderr(errors):
            try:
                code = load_generator().main(arguments + list(extra))
            except SystemExit as stop:
                code = stop.code
        return code or 0, errors.getvalue()

    def assert_rejected(self, protocols, reports, message):
        self.write(protocols, reports)
        code, errors = self.run_tool()
        self.assertEqual(code, 2)
        self.assertIn(message, errors)
        self.assertFalse(self.out.exists())

    def test_rejects_a_different_handshake_table(self):
        other = dict(NEW, handshake={"serverbound": table("minecraft:other")})
        self.assert_rejected(PROTOCOLS, {"V1": OLD, "V2": other}, "handshake")

    def test_rejects_a_duplicate_number(self):
        self.assert_rejected([entry("V1", 10), entry("V2", 10)], REPORTS, "duplicate number")

    def test_rejects_a_duplicate_variant(self):
        self.assert_rejected([entry("V1", 10), entry("V1", 11)], REPORTS, "duplicate variant")

    def test_rejects_an_unsorted_list(self):
        self.assert_rejected([entry("V2", 11), entry("V1", 10)], REPORTS, "sorted")

    def test_a_missing_report_names_the_path(self):
        self.assert_rejected(PROTOCOLS, {"V1": OLD}, str(self.root / "V2" / "packets.json"))

    def test_check_compares_without_writing(self):
        self.write(PROTOCOLS, REPORTS)
        self.assertEqual(self.run_tool("--check")[0], 1)
        self.assertFalse(self.out.exists())
        self.assertEqual(self.run_tool()[0], 0)
        self.assertEqual(self.run_tool("--check")[0], 0)
        self.out.write_text("stale\n")
        code, errors = self.run_tool("--check")
        self.assertEqual(code, 1)
        self.assertEqual(len(errors.strip().splitlines()), 1)
        self.assertEqual(self.out.read_text(), "stale\n")

    def test_rejects_a_protocol_file_without_the_list(self):
        for document in ({}, [], {"protocols": {}}):
            with self.subTest(document=document):
                self.protocols.write_text(json.dumps(document))
                code, errors = self.run_tool()
                self.assertEqual(code, 2)
                self.assertIn(str(self.protocols), errors)
                self.assertFalse(self.out.exists())

    def test_rejects_a_protocol_without_a_field(self):
        for field in ("variant", "number", "game_versions", "reports"):
            with self.subTest(field=field):
                broken = entry("V2", 11)
                del broken[field]
                self.assert_rejected([entry("V1", 10), broken], REPORTS, f'"{field}"')

    def test_rejects_a_protocol_field_of_the_wrong_shape(self):
        for field, value in (
            ("variant", "v2; pub fn x() {}"),
            ("number", "11"),
            ("number", True),
            ("game_versions", []),
            ("game_versions", [2]),
            ("reports", 3),
        ):
            with self.subTest(field=field, value=value):
                broken = dict(entry("V2", 11), **{field: value})
                self.assert_rejected([entry("V1", 10), broken], REPORTS, f'"{field}"')

    def test_rejects_a_packet_without_an_id(self):
        for value in ({}, {"protocol_id": "0"}, {"protocol_id": True}, 0):
            with self.subTest(value=value):
                broken = dict(NEW, status={"clientbound": {"minecraft:status_response": value}})
                self.assert_rejected(PROTOCOLS, {"V1": OLD, "V2": broken}, "minecraft:status_response")

    def test_rejects_a_state_it_does_not_know(self):
        broken = dict(NEW, newstate={"clientbound": table("minecraft:x")})
        self.assert_rejected(PROTOCOLS, {"V1": OLD, "V2": broken}, "newstate")

    def test_rejects_a_direction_it_does_not_know(self):
        broken = dict(NEW, status={"sideways": table("minecraft:x")})
        self.assert_rejected(PROTOCOLS, {"V1": OLD, "V2": broken}, "sideways")

    def test_rejects_a_packet_name_that_is_not_a_key(self):
        names = ("intention", "minecraft:Bad", "minecraft:a b", "minecraft:x;y", "minecraft:1x", "minecraft:a.b", "")
        for name in names:
            with self.subTest(name=name):
                broken = dict(NEW, status={"clientbound": table(name)})
                self.assert_rejected(PROTOCOLS, {"V1": OLD, "V2": broken}, "packet name")

    def test_rejects_a_report_that_is_not_an_object(self):
        self.assert_rejected(PROTOCOLS, {"V1": OLD, "V2": []}, "V2")

    def test_rejects_a_state_or_a_direction_that_is_not_an_object(self):
        for status in ([], {"clientbound": []}):
            with self.subTest(status=status):
                self.assert_rejected(PROTOCOLS, {"V1": OLD, "V2": dict(NEW, status=status)}, "status")

    def test_an_unwritable_output_names_the_path(self):
        self.write(PROTOCOLS, REPORTS)
        self.out = self.root / "missing" / "ids.rs"
        code, errors = self.run_tool()
        self.assertEqual(code, 2)
        self.assertIn(str(self.out), errors)

    def test_check_of_an_unreadable_output_is_an_error(self):
        self.write(PROTOCOLS, REPORTS)
        self.out.mkdir()
        code, errors = self.run_tool("--check")
        self.assertEqual(code, 2)
        self.assertIn(str(self.out), errors)

    def test_the_output_does_not_depend_on_the_hash_seed(self):
        self.write(PROTOCOLS, REPORTS)
        outputs = []
        for seed in ("1", "2"):
            out = self.root / f"ids-{seed}.rs"
            command = [sys.executable, "-P", "-s", str(TOOLS / "gen_packet_ids.py")]
            command += ["--protocols", str(self.protocols), "--re-root", str(self.root), "--out", str(out)]
            environment = dict(os.environ, PYTHONHASHSEED=seed)
            self.assertEqual(subprocess.run(command, env=environment, capture_output=True).returncode, 0)
            outputs.append(out.read_text())
        self.assertIn("pub const ONLY_NEW: PacketKind", outputs[0])
        self.assertEqual(outputs[0], outputs[1])


if __name__ == "__main__":
    unittest.main()
