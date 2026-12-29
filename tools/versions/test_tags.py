import contextlib
import importlib.util
import io
import json
import tempfile
import unittest
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent
INNER = "META-INF/versions/1.0/server-1.0.jar"


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class TagsTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def jar(self, files):
        game = io.BytesIO()
        with zipfile.ZipFile(game, "w") as archive:
            for name, values in files.items():
                archive.writestr(name, json.dumps({"values": values}))
        folder = self.root / "versions" / "1.0"
        folder.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(folder / "server.jar", "w") as archive:
            archive.writestr(INNER, game.getvalue())

    def run_tool(self, *arguments):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors):
            try:
                tool = load("tags", TOOLS / "versions" / "tags.py")
                code = tool.main([*arguments, "--re-root", str(self.root)])
            except SystemExit as stop:
                code = stop.code
        return code or 0, errors.getvalue()

    def report(self, folder="versions/1.0"):
        return json.loads((self.root / folder / "generated" / "reports" / "tags.json").read_text())

    def flatten(self, tags, name):
        generator = load("gen_versions", TOOLS / "gen_versions.py")
        available = {"minecraft:a", "minecraft:b", "minecraft:c"}
        return generator.flatten_tag("V1", "minecraft:item", tags, name, available, True)

    def test_a_two_segment_registry_with_a_two_segment_tag(self):
        self.jar({"data/minecraft/tags/worldgen/biome/has_structure/fort.json": ["minecraft:plains"]})
        self.assertEqual(self.run_tool("1.0"), (0, ""))
        self.assertEqual(
            self.report()["worldgen/biome"], {"minecraft:has_structure/fort": ["minecraft:plains"]}
        )

    def test_the_reference_reads_a_folder(self):
        path = self.root / "server" / "data" / "minecraft" / "tags" / "fluid" / "wet.json"
        path.parent.mkdir(parents=True)
        path.write_text(json.dumps({"values": ["minecraft:water"]}))
        self.assertEqual(self.run_tool("--reference"), (0, ""))
        self.assertEqual(self.report("datagen"), {"fluid": {"minecraft:wet": ["minecraft:water"]}})

    def test_a_nested_reference_is_flattened(self):
        tags = {
            "minecraft:top": ["minecraft:c", "#minecraft:middle", "minecraft:a"],
            "minecraft:middle": ["#leaf", "minecraft:c"],
            "minecraft:leaf": ["minecraft:b"],
        }
        self.assertEqual(self.flatten(tags, "minecraft:top"), ["minecraft:c", "minecraft:b", "minecraft:a"])

    def test_an_optional_entry_is_kept_only_when_it_exists(self):
        tags = {
            "minecraft:top": [
                {"id": "minecraft:a", "required": False},
                {"id": "minecraft:gone", "required": False},
                {"id": "#minecraft:nope", "required": False},
            ]
        }
        self.assertEqual(self.flatten(tags, "minecraft:top"), ["minecraft:a"])

    def test_a_path_with_a_parent_segment_is_refused(self):
        self.jar({"data/minecraft/tags/item/../x.json": []})
        code, errors = self.run_tool("1.0")
        self.assertEqual(code, 2)
        self.assertIn("..", errors)


if __name__ == "__main__":
    unittest.main()
