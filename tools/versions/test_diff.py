import contextlib
import importlib.util
import io
import json
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
ACCESSOR = "Lnet/minecraft/network/syncher/EntityDataAccessor;"


def load_tool():
    spec = importlib.util.spec_from_file_location("diff_tool", TOOLS / "diff.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def numbered(*keys, start=0):
    return {key: {"protocol_id": index} for index, key in enumerate(keys, start)}


def registry(**entries):
    return {"entries": {f"minecraft:{key}": {"protocol_id": value} for key, value in entries.items()}}


def block(states, **properties):
    return {"properties": properties, "states": [{"id": index} for index in range(states)]}


def argument(parser):
    return {"type": "argument", "parser": parser}


def class_file(*fields):
    pool = []

    def utf8(text):
        data = text.encode()
        pool.append(b"\x01" + struct.pack(">H", len(data)) + data)
        return len(pool)

    def long_constant():
        pool.append(b"\x05" + bytes(8))
        pool.append(b"")
        return len(pool) - 1

    long_constant()
    members = b"".join(
        struct.pack(">HHHH", 0x19, utf8(name), utf8(descriptor), 1) + struct.pack(">HI", utf8("Extra"), 2) + b"ab"
        for name, descriptor in fields
    )
    header = struct.pack(">IHHH", 0xCAFEBABE, 0, 69, len(pool) + 1)
    return header + b"".join(pool) + struct.pack(">HHHHH", 0x21, 0, 0, 0, len(fields)) + members + struct.pack(">HH", 0, 0)


def jar(path, files, bundle="1.0"):
    inner = io.BytesIO()
    with zipfile.ZipFile(inner, "w") as archive:
        for name, data in sorted(files.items()):
            archive.writestr(name, data)
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(f"META-INF/versions/{bundle}/server-{bundle}.jar", inner.getvalue())


def listing(name, pool, line, lambda_number, constant="iconst_0", anonymous=1):
    return f"""Classfile jar:file:///tmp/{line}/server.jar!/{name}.class
  Last modified 1 janv. 1980; size {line} bytes
  Compiled from "Demo.java"
public class {name.replace("/", ".")} extends java.lang.Object
  minor version: 0
  flags: (0x0021) ACC_PUBLIC, ACC_SUPER
  this_class: #{pool}                          // {name}
Constant pool:
   #{pool} = Utf8               x
{{
  private final int id;
    descriptor: I
    flags: (0x0012) ACC_PRIVATE, ACC_FINAL
    RuntimeVisibleAnnotations:
      0: #{pool}()
        java.lang.Deprecated

  public void write();
    descriptor: ()V
    flags: (0x0001) ACC_PUBLIC
    Code:
      stack={pool % 5}, locals=1, args_size=1
         0: {constant}
         {line}: ifeq          {line + 20}
         4: ldc{"_w" if pool > 100 else ""}           #{pool}                  // String a $1 value
         6: invokedynamic #{pool + 1},  0             // InvokeDynamic #{lambda_number}:run:()Ljava/lang/Runnable;
        11: new           #{pool + 2}                  // class {name}${anonymous}
        14: tableswitch   {{ // 1 to 1
                       1: {line}
                 default: {line + 4}
            }}
        40: return
      Exception table:
         from    to  target type
             0    {line}    {line + 3}   Class java/io/IOException
      LineNumberTable:
        line {line}: 0
      LocalVariableTable:
        Start  Length  Slot  Name   Signature
            0      {line}     0  this   Ldemo;
      StackMapTable: number_of_entries = 1
        frame_type = {line} /* same */
          stack = [ class java/io/IOException ]
    MethodParameters:
      Name                           Flags
      value                          final
}}
SourceFile: "Demo.java"
BootstrapMethods:
  {lambda_number}: #{pool + 3} REF_invokeStatic java/lang/invoke/LambdaMetafactory.metafactory:()V
    Method arguments:
      #{pool + 4} REF_invokeStatic {name}.lambda$write${lambda_number}:()V
"""


def registrations(*names):
    calls = "".join(
        f"""         {index}: getstatic     #7                  // Field {name}:Lnet/minecraft/network/syncher/EntityDataSerializer;
         {index}: invokestatic  #8                  // Method registerSerializer:(Lnet/minecraft/network/syncher/EntityDataSerializer;)V
"""
        for index, name in enumerate(names)
    )
    return f"""Classfile jar:file:///tmp/server.jar!/net/minecraft/network/syncher/EntityDataSerializers.class
public class net.minecraft.network.syncher.EntityDataSerializers
{{
  static {{}};
    Code:
{calls}}}
"""


class NormalizationTest(unittest.TestCase):
    def setUp(self):
        self.tool = load_tool()

    def parse(self, *arguments, **options):
        text = listing(*arguments, **options)
        return self.tool.parse_listing(text)[arguments[0]]

    def test_indices_lines_and_lambda_numbers_are_ignored(self):
        first = self.parse("a/Demo", 12, 10, 0)
        second = self.parse("a/Demo", 340, 77, 5, anonymous=3)
        self.assertEqual(first, second)

    def test_one_changed_instruction_names_the_member(self):
        first = self.parse("a/Demo", 12, 10, 0)
        second = self.parse("a/Demo", 12, 10, 0, constant="iconst_1")
        added, removed, changed = self.tool.member_changes(first, second)
        self.assertEqual((added, removed, changed), ([], [], ["public void write();"]))

    def test_a_dollar_digit_in_a_string_is_kept(self):
        self.assertIn("a $1 value", "".join(self.parse("a/Demo", 12, 10, 0).members["public void write();"]))


class AccessorTest(unittest.TestCase):
    def test_fields_are_read_in_declaration_order(self):
        data = class_file(("SECOND", ACCESSOR), ("other", "I"), ("FIRST", ACCESSOR))
        self.assertEqual(load_tool().accessor_fields(data), ["SECOND", "FIRST"])


class MainTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.tool = load_tool()
        self.synced = self.root / "synced.rs"
        self.synced.write_text('SyncedRegistry {\n    id: "minecraft:worldgen/biome",\n    entries: &[],\n},\n')
        self.listings = {}
        for version in ("old", "new"):
            (self.root / "versions" / version / "generated" / "reports").mkdir(parents=True)

    def report(self, version, name, document):
        path = self.root / "versions" / version / "generated" / "reports" / f"{name}.json"
        path.write_text(json.dumps(document))

    def jar(self, version, files):
        jar(self.root / "versions" / version / "server.jar", files, version)

    def disassemble(self, javap, path, classes):
        with zipfile.ZipFile(path) as archive:
            version = archive.read("version").decode()
        return "".join(self.listings[version][name] for name in classes)

    def run_tool(self, *extra, versions=("old", "new")):
        output, errors = io.StringIO(), io.StringIO()
        arguments = [*versions, "--re-root", str(self.root), *extra]
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(output):
            try:
                code = self.tool.main(arguments, disassemble=self.disassemble, synced_file=self.synced)
            except SystemExit as stop:
                code = stop.code
        return code or 0, output.getvalue(), errors.getvalue()

    def lines(self, *extra):
        code, output, errors = self.run_tool(*extra)
        self.assertEqual(code, 0, errors)
        return [line.strip() for line in output.splitlines()]

    def test_packets(self):
        self.report("old", "packets", {"play": {"clientbound": numbered("m:stay", "m:move", "m:gone")}})
        self.report("new", "packets", {"play": {"clientbound": numbered("m:stay", "m:came", "m:move")}})
        lines = self.lines("--sections", "packets")
        self.assertIn("play clientbound: 3 -> 3, added 1, removed 1, renumbered 1", lines)
        self.assertIn("+ m:came = 1", lines)
        self.assertIn("- m:gone (was 2)", lines)
        self.assertIn("~ m:move 1 -> 2", lines)
        self.assertNotIn("m:stay", " ".join(lines))

    def test_registries(self):
        self.report("old", "registries", {"m:gone": registry(a=0), "m:kept": registry(stay=0, move=1, drop=2)})
        self.report("new", "registries", {"m:came": registry(a=0), "m:kept": registry(stay=0, fresh=1, move=2)})
        lines = self.lines("--sections", "registries")
        for line in (
            "+ registry m:came (1 entries)",
            "- registry m:gone (1 entries)",
            "m:kept: 3 -> 3, added 1, removed 1, renumbered 1",
            "+ minecraft:fresh = 1",
            "- minecraft:drop (was 2)",
            "~ minecraft:move 1 -> 2",
        ):
            self.assertIn(line, lines)

    def test_blocks(self):
        self.report("old", "blocks", {"m:box": block(2, lit=["true", "false"]), "m:gone": block(1), "m:same": block(1)})
        self.report(
            "new",
            "blocks",
            {
                "m:box": block(4, lit=["true", "false"], open=["true", "false"]),
                "m:came": block(1),
                "m:same": block(1),
            },
        )
        lines = self.lines("--sections", "blocks")
        for line in (
            "blocks: 3 -> 3",
            "states: 4 -> 6",
            "direct palette bits: 2 -> 3",
            "+ m:came (1 states)",
            "- m:gone (1 states)",
            "~ m:box: states 2 -> 4, properties lit -> lit, open",
        ):
            self.assertIn(line, lines)

    def test_commands(self):
        tree = {"children": {"keep": {"type": "literal", "children": {"a": argument("p:one")}}, "gone": {}}}
        newer = {"children": {"keep": {"type": "literal", "children": {"a": argument("p:one"), "b": argument("p:two")}}}}
        self.report("old", "commands", tree)
        self.report("new", "commands", newer)
        lines = self.lines("--sections", "commands")
        for line in ("parsers: 1 -> 2", "+ parser p:two", "root commands: 2 -> 1", "- command gone"):
            self.assertIn(line, lines)

    def test_commands_with_a_nested_argument_type(self):
        def node(kind):
            return {"children": {"c": {"type": "argument", "argument": {"type": kind}}}}

        self.report("old", "commands", node("p:one"))
        self.report("new", "commands", node("p:two"))
        lines = self.lines("--sections", "commands")
        for line in ("+ parser p:two", "- parser p:one"):
            self.assertIn(line, lines)

    def test_synced(self):
        base = "data/minecraft/worldgen/biome/"
        self.jar("old", {base + "same.json": "1", base + "edit.json": "1", base + "gone.json": "1"})
        self.jar("new", {base + "same.json": "1", base + "edit.json": "2", base + "deep/came.json": "1"})
        lines = self.lines("--sections", "synced")
        for line in (
            "minecraft:worldgen/biome: 3 -> 3, added 1, removed 1, changed 1",
            "+ minecraft:deep/came",
            "- minecraft:gone",
            "~ minecraft:edit",
        ):
            self.assertIn(line, lines)
        self.assertNotIn("minecraft:same", " ".join(lines))

    def test_synced_lists_the_data_folders_of_one_side_only(self):
        self.jar("old", {"data/minecraft/gone_kind/a.json": "1", "data/minecraft/kept_kind/a.json": "1"})
        self.jar(
            "new",
            {
                "data/minecraft/came_kind/a.json": "1",
                "data/minecraft/came_kind/deep/b.json": "1",
                "data/minecraft/kept_kind/a.json": "2",
                "data/minecraft/readme.json": "1",
                "assets/minecraft/other_kind/a.json": "1",
            },
        )
        lines = self.lines("--sections", "synced")
        for line in (
            "data folders: 2 -> 2",
            "+ data folder minecraft:came_kind (2 files)",
            "- data folder minecraft:gone_kind (1 files)",
        ):
            self.assertIn(line, lines)
        for absent in ("kept_kind", "readme", "other_kind"):
            self.assertNotIn(absent, " ".join(lines))

    def classes(self):
        self.listings = {
            "old": {
                "net/minecraft/network/Demo": listing("net/minecraft/network/Demo", 12, 10, 0),
                "net/minecraft/network/Gone": listing("net/minecraft/network/Gone", 12, 10, 0),
                "net/minecraft/Same": listing("net/minecraft/Same", 12, 10, 0),
                "net/minecraft/Same$1": listing("net/minecraft/Same$1", 12, 10, 0),
            },
            "new": {
                "net/minecraft/network/Demo": listing("net/minecraft/network/Demo", 30, 11, 2, constant="iconst_1"),
                "net/minecraft/network/Came": listing("net/minecraft/network/Came", 12, 10, 0),
                "net/minecraft/Same": listing("net/minecraft/Same", 40, 90, 4),
                "net/minecraft/Same$2": listing("net/minecraft/Same$2", 40, 90, 4),
            },
        }
        for version, listings in self.listings.items():
            files = {f"{name}.class": b"net/minecraft/network/codec/" for name in listings}
            files["version"] = version.encode()
            files["net/minecraft/Unrelated.class"] = b"nothing"
            self.jar(version, files)

    def test_classes(self):
        self.classes()
        out = self.root / "out"
        lines = self.lines("--sections", "classes", "--javap", sys.executable, "--out", str(out))
        for line in (
            "+ net/minecraft/network/Came",
            "- net/minecraft/network/Gone",
            "~ net/minecraft/network/Demo",
            "changed public void write();",
            "changed: 1, added: 1, removed: 1, anonymous groups changed: 0",
        ):
            self.assertIn(line, lines)
        self.assertNotIn("~ net/minecraft/Same", lines)
        self.assertEqual([path.name for path in out.iterdir()], ["net.minecraft.network.Demo.diff"])
        text = (out / "net.minecraft.network.Demo.diff").read_text()
        self.assertIn("-    iconst_0", text)
        self.assertIn("+    iconst_1", text)

    def entity_jars(self):
        entity = "net/minecraft/world/entity/"
        marker = "net/minecraft/network/syncher/"
        for version, fields, order in (("old", ["A", "B"], ["BYTE", "INT"]), ("new", ["B", "A"], ["INT", "BYTE"])):
            files = {
                entity + "Mob.class": class_file(*((name, ACCESSOR) for name in fields)),
                marker + "EntityDataSerializers.class": b"x",
                "version": version.encode(),
            }
            if version == "new":
                files[entity + "Fresh.class"] = class_file(("C", ACCESSOR))
            else:
                files[entity + "Former.class"] = class_file(("D", ACCESSOR))
            self.jar(version, files)
            self.listings[version] = {marker + "EntityDataSerializers": registrations(*order)}

    def test_entity_data(self):
        self.entity_jars()
        lines = self.lines("--sections", "entity-data", "--javap", sys.executable)
        for line in (
            "~ net/minecraft/world/entity/Mob",
            "old: A, B",
            "new: B, A",
            "+ net/minecraft/world/entity/Fresh: C",
            "- net/minecraft/world/entity/Former: D",
            "serializer order old: BYTE, INT",
            "serializer order new: INT, BYTE",
        ):
            self.assertIn(line, lines)

    def test_a_missing_folder_exits_2_and_names_it(self):
        code, output, errors = self.run_tool(versions=("old", "absent"))
        self.assertEqual((code, output), (2, ""))
        self.assertIn(str(self.root / "versions" / "absent"), errors)

    def test_a_missing_report_or_jar_exits_2(self):
        for section, name in (("packets", "packets.json"), ("synced", "server.jar"), ("entity-data", "server.jar")):
            with self.subTest(section=section):
                code, output, errors = self.run_tool("--sections", section, "--javap", sys.executable)
                self.assertEqual((code, output), (2, ""))
                self.assertIn(name, errors)
                self.assertEqual(len(errors.strip().splitlines()), 1)

    def test_a_corrupt_jar_exits_2(self):
        for version in ("old", "new"):
            (self.root / "versions" / version / "server.jar").write_bytes(b"not a zip")
        code, _, errors = self.run_tool("--sections", "synced")
        self.assertEqual(code, 2)
        self.assertIn("server.jar", errors)

    def test_missing_javap_exits_2_only_when_needed(self):
        self.classes()
        code, _, errors = self.run_tool("--sections", "classes", "--javap", str(self.root / "no-javap"))
        self.assertEqual(code, 2)
        self.assertIn("javap", errors)
        self.report("old", "packets", {})
        self.report("new", "packets", {})
        self.assertEqual(self.run_tool("--sections", "packets", "--javap", str(self.root / "no-javap"))[0], 0)

    def test_an_unknown_section_exits_2(self):
        code, _, errors = self.run_tool("--sections", "packets,nope")
        self.assertEqual(code, 2)
        self.assertIn("nope", errors)

    def test_folders_can_be_overridden(self):
        self.report("old", "packets", {})
        self.report("new", "packets", {})
        versions = self.root / "versions"
        code, _, errors = self.run_tool(
            "--sections", "packets", "--from-dir", str(versions / "old"), "--to-dir", str(versions / "new"),
            versions=("1", "2"),
        )
        self.assertEqual(code, 0, errors)

    def test_the_report_is_identical_on_two_runs(self):
        self.classes()
        for version in ("old", "new"):
            self.report(version, "packets", {"play": {"clientbound": numbered(f"m:{version}")}})
        arguments = ("--sections", "classes,packets,synced", "--javap", sys.executable)
        first = self.run_tool(*arguments)
        self.assertEqual(first[0], 0, first[2])
        self.assertEqual(first, self.run_tool(*arguments))
        self.assertLess(first[1].index("== packets"), first[1].index("== synced"))
        self.assertLess(first[1].index("== synced"), first[1].index("== classes"))


if __name__ == "__main__":
    unittest.main()
