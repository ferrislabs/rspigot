import ast
import contextlib
import importlib.util
import io
import json
import tempfile
import unittest
import zipfile
from pathlib import Path

VERSIONS = Path(__file__).resolve().parent
INNER = "META-INF/versions/1.0/server-1.0.jar"
NAMES = [
    "data/minecraft/worldgen/biome/plains.json",
    "data/minecraft/worldgen/biome/cave/deep.json",
    "data/minecraft/jukebox_song/flurry.json",
    "data/minecraft/jukebox_song/cat.json",
    "data/minecraft/tags/item/logs.json",
    "data/minecraft/datapacks/trade/data/minecraft/jukebox_song/other.json",
    "data/minecraft/structure/house.nbt",
    "data/other/jukebox_song/foreign.json",
]
EXPECTED = {
    "jukebox_song": ["minecraft:cat", "minecraft:flurry"],
    "worldgen": ["minecraft:biome/cave/deep", "minecraft:biome/plains"],
    "worldgen/biome": ["minecraft:cave/deep", "minecraft:plains"],
    "worldgen/biome/cave": ["minecraft:deep"],
}


def load_tool():
    spec = importlib.util.spec_from_file_location("synced", VERSIONS / "synced.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class ListTest(unittest.TestCase):
    def test_the_list_holds_the_registries_of_the_data_generator(self):
        source = ast.parse((VERSIONS.parent / "gen_data.py").read_text(encoding="utf-8"))
        constant = next(
            node.value
            for node in source.body
            if isinstance(node, ast.Assign) and [target.id for target in node.targets] == ["SYNCED"]
        )
        folders = [folder for _, folder in ast.literal_eval(constant)]
        listed = json.loads((VERSIONS / "synced_registries.json").read_text(encoding="utf-8"))
        self.assertEqual([registry["folder"] for registry in listed], folders)
        self.assertEqual([registry["id"] for registry in listed], ["minecraft:" + folder for folder in folders])


class SyncedTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def jar(self, names, inner=INNER):
        game = io.BytesIO()
        with zipfile.ZipFile(game, "w") as archive:
            for name in names:
                archive.writestr(name, "{}")
        folder = self.root / "versions" / "1.0"
        folder.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(folder / "server.jar", "w") as archive:
            archive.writestr(inner, game.getvalue())

    def run_tool(self, *arguments):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors):
            try:
                code = load_tool().main([*arguments, "--re-root", str(self.root)])
            except SystemExit as stop:
                code = stop.code
        return code or 0, errors.getvalue()

    def report(self, folder="versions/1.0"):
        return (self.root / folder / "generated" / "reports" / "synced.json").read_bytes()

    def test_a_bundler_jar_gives_the_entries_of_each_folder(self):
        self.jar(NAMES)
        self.assertEqual(self.run_tool("1.0"), (0, ""))
        self.assertEqual(json.loads(self.report()), EXPECTED)

    def test_the_output_does_not_depend_on_the_order_in_the_jar(self):
        self.jar(NAMES)
        self.run_tool("1.0")
        first = self.report()
        self.jar(list(reversed(NAMES)))
        self.run_tool("1.0")
        self.assertEqual(self.report(), first)

    def test_a_jar_without_the_game_jar_is_named(self):
        self.jar(NAMES, inner="other.jar")
        code, errors = self.run_tool("1.0")
        self.assertEqual(code, 2)
        self.assertIn(INNER, errors)

    def test_a_missing_jar_is_a_read_failure(self):
        code, errors = self.run_tool("9.9")
        self.assertEqual(code, 1)
        self.assertNotIn("Traceback", errors)

    def test_the_reference_reads_a_folder(self):
        for name in NAMES:
            path = self.root / "server" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("{}")
        self.assertEqual(self.run_tool("--reference"), (0, ""))
        self.assertEqual(json.loads(self.report("datagen")), EXPECTED)


if __name__ == "__main__":
    unittest.main()
