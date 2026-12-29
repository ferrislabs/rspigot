import importlib.util
import unittest
from pathlib import Path

TOOL = Path(__file__).resolve().parent / "accessors.py"


def load_tool():
    spec = importlib.util.spec_from_file_location("accessors", TOOL)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def accessor(number, serializer, field, owner):
    return f"""       0: ldc           #2                  // class net/minecraft/world/entity/{owner}
       2: getstatic     #7                  // Field net/minecraft/network/syncher/EntityDataSerializers.{serializer}:Lnet/minecraft/network/syncher/EntityDataSerializer;
       5: invokestatic  #13                 // Method net/minecraft/network/syncher/SynchedEntityData.defineId:(Ljava/lang/Class;Lnet/minecraft/network/syncher/EntityDataSerializer;)Lnet/minecraft/network/syncher/EntityDataAccessor;
       8: putstatic     #{number}                  // Field {field}:Lnet/minecraft/network/syncher/EntityDataAccessor;
"""


BASE = f"""Compiled from "Entity.java"
public abstract class net.minecraft.world.entity.Entity implements net.minecraft.world.Nameable {{
  static {{}};
    Code:
{accessor(1, "BYTE", "DATA_FLAGS", "Entity")}{accessor(2, "INT", "DATA_AIR", "Entity")}
  public void tick();
    Code:
       0: return
}}
"""

CHILD = f"""Compiled from "Pig.java"
public class net.minecraft.world.entity.animal.Pig<T extends java.lang.Object> extends net.minecraft.world.entity.Entity {{
  static {{}};
    Code:
{accessor(3, "BOOLEAN", "DATA_SADDLE", "animal/Pig")}}}
"""

TYPES = """public class net.minecraft.world.entity.EntityTypes {
  public static final net.minecraft.world.entity.EntityType<net.minecraft.world.entity.animal.Pig> PIG;
  static {};
    Code:
       0: getstatic     #1                  // Field net/minecraft/world/entity/EntityTypeIds.PIG:Lnet/minecraft/resources/ResourceKey;
       3: invokedynamic #7,  0              // InvokeDynamic #0:create:()Lnet/minecraft/world/entity/EntityType$EntityFactory;
       8: putstatic     #9                  // Field PIG:Lnet/minecraft/world/entity/EntityType;
BootstrapMethods:
  0: #100 REF_invokeStatic java/lang/invoke/LambdaMetafactory.metafactory:()V
    Method arguments:
      #101 REF_newInvokeSpecial net/minecraft/world/entity/animal/Pig."<init>":(Lnet/minecraft/world/entity/EntityType;)V
}
"""


class ParsingTest(unittest.TestCase):
    def setUp(self):
        self.tool = load_tool()

    def test_a_class_with_two_accessors(self):
        parsed = self.tool.parse_listing(BASE)["net/minecraft/world/entity/Entity"]
        self.assertEqual(
            self.tool.accessors_of(parsed["lines"]), [("DATA_FLAGS", "BYTE"), ("DATA_AIR", "INT")]
        )

    def test_a_subclass_comes_after_its_parent(self):
        classes = {}
        for name, info in self.tool.parse_listing(BASE + CHILD).items():
            classes[name] = (info["super"], self.tool.accessors_of(info["lines"]))
        self.assertEqual(
            self.tool.layout("net/minecraft/world/entity/animal/Pig", classes),
            [
                ["Entity", "DATA_FLAGS", "BYTE"],
                ["Entity", "DATA_AIR", "INT"],
                ["Pig", "DATA_SADDLE", "BOOLEAN"],
            ],
        )

    def test_a_factory_names_the_class_of_its_type(self):
        parsed = self.tool.parse_listing(TYPES)["net/minecraft/world/entity/EntityTypes"]
        self.assertEqual(
            self.tool.entity_types(parsed["lines"], "EntityTypes", {"PIG": "pig"}),
            {"pig": "net/minecraft/world/entity/animal/Pig"},
        )


if __name__ == "__main__":
    unittest.main()
