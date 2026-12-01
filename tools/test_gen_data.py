import importlib.util
import re
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
GENERATED = TOOLS.parent / "crates" / "rspigot-data" / "src" / "generated"


def load_generator():
    spec = importlib.util.spec_from_file_location("gen_data", TOOLS / "gen_data.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class EmitModTest(unittest.TestCase):
    def test_declares_every_generated_module(self):
        declared = re.findall(r"^pub mod (\w+);$", load_generator().emit_mod(), re.M)
        on_disk = sorted(path.stem for path in GENERATED.glob("*.rs") if path.stem != "mod")
        self.assertEqual(sorted(declared), on_disk)

    def test_keeps_hand_generated_modules(self):
        declared = load_generator().emit_mod()
        for name in ("advancements", "brewing", "recipe_book"):
            self.assertIn("pub mod %s;" % name, declared)


DATAPACK = Path("/Users/baptiste.parmantier/Development/rspigot/re/server/data/minecraft")


class EnchantmentProvidersTest(unittest.TestCase):
    def test_builds_the_seven_vanilla_providers_sorted(self):
        if not DATAPACK.exists():
            self.skipTest("datapack missing")
        names = [name for name, _ in load_generator().build_enchantment_providers(str(DATAPACK))]
        self.assertEqual(len(names), 7)
        self.assertEqual(names, sorted(names))
        self.assertIn("minecraft:raid/vindicator_post_wave_5", names)

    def test_emits_a_provider_table(self):
        if not DATAPACK.exists():
            self.skipTest("datapack missing")
        generator = load_generator()
        text = generator.emit_enchantment_providers(generator.build_enchantment_providers(str(DATAPACK)))
        self.assertIn("PROVIDERS: [(&str, Provider); 7]", text)
        self.assertIn("Provider::ByCostWithDifficulty", text)

    def test_rejects_unsupported_provider_types(self):
        generator = load_generator()
        with self.assertRaises(SystemExit):
            generator.provider_node({"type": "minecraft:nope"}, "x")


if __name__ == "__main__":
    unittest.main()
