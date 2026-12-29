import contextlib
import importlib.util
import io
import json
import re
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent


def load_generator():
    spec = importlib.util.spec_from_file_location("gen_versions", TOOLS / "gen_versions.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def registry(*names):
    return {"entries": {name: {"protocol_id": index} for index, name in enumerate(names)}}


def block(first, properties=None, default=0):
    properties = properties or {}
    combinations = [{}]
    for key, values in properties.items():
        combinations = [dict(combination, **{key: value}) for combination in combinations for value in values]
    states = []
    for index, combination in enumerate(combinations):
        state = {"id": first + index}
        if combination:
            state["properties"] = combination
        if index == default:
            state["default"] = True
        states.append(state)
    block = {"states": states}
    if properties:
        block["properties"] = properties
    return block


def report(registries, blocks=None):
    return {"registries": registries, "blocks": blocks or {"minecraft:air": block(0)}}


def entry(variant, number, reports=None):
    return {"variant": variant, "number": number, "game_versions": ["1.0"], "reports": reports or variant}


PROTOCOLS = [entry("V1", 10), entry("V2", 11)]


def rules(policies=None, **protocol):
    return {"policies": policies or {}, "protocols": {"V2": protocol} if protocol else {}}


def ranges(text, name):
    match = re.search(r"const %s: &\[Range\] =\s*&\[(.*?)\];" % name, text, re.S)
    assert match, name
    found = re.findall(r"Range::new\(\s*(\d+),\s*(\d+),\s*(-?\d+),?\s*\)", match.group(1))
    return [tuple(int(value) for value in triple) for triple in found]


def render_items(reference_items, client_items, substitutes=None, name="minecraft:item"):
    reports = {
        "V1": report({name: registry(*reference_items)}),
        "V2": report({name: registry(*client_items)}),
    }
    return load_generator().render(PROTOCOLS, "V1", reports, substitutes or rules())["tables.rs"]


class Rejection(unittest.TestCase):
    def rejection(self, call):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit) as stop:
            call()
        self.assertEqual(stop.exception.code, 2)
        return errors.getvalue()


class ReferenceOnlyTest(Rejection):
    def setUp(self):
        registries = {
            "minecraft:worldgen/biome_source": registry("minecraft:fixed"),
            "minecraft:item": registry("minecraft:a", "minecraft:b"),
            "minecraft:entity_type": registry("minecraft:pig"),
        }
        blocks = {"minecraft:air": block(0), "minecraft:log": block(1, {"axis": ["x", "y"]})}
        self.files = load_generator().render(
            [entry("V1", 10)], "V1", {"V1": report(registries, blocks)}, rules()
        )

    def test_the_files(self):
        self.assertEqual(sorted(self.files), ["mod.rs", "registries.rs", "tables.rs"])

    def test_the_variants_are_in_the_order_of_the_names(self):
        text = self.files["registries.rs"]
        self.assertIn("pub enum StaticRegistry {\n    EntityType,\n    Item,\n    WorldgenBiomeSource,\n}", text)
        self.assertIn('StaticRegistry::WorldgenBiomeSource => "minecraft:worldgen/biome_source",', text)
        self.assertIn('"minecraft:entity_type" => Some(StaticRegistry::EntityType),', text)

    def test_the_counts(self):
        text = self.files["registries.rs"]
        self.assertIn("pub const REFERENCE: Protocol = Protocol::V1;", text)
        self.assertIn("pub(crate) const ENTRY_COUNTS: [i32; 3] = [1, 2, 1];", text)
        self.assertIn("pub(crate) const BLOCK_STATE_COUNT: u32 = 3;", text)

    def test_no_table(self):
        text = self.files["tables.rs"]
        self.assertIn("Protocol::V1 => None,", text)
        self.assertNotIn("Range", text)

    def test_no_comment(self):
        for text in self.files.values():
            self.assertNotIn("//", text)

    def test_ids_that_are_not_dense_are_rejected(self):
        broken = {"minecraft:item": {"entries": {"minecraft:a": {"protocol_id": 1}}}}
        errors = self.rejection(
            lambda: load_generator().render([entry("V1", 10)], "V1", {"V1": report(broken)}, rules())
        )
        self.assertIn("minecraft:item", errors)

    def test_an_unknown_reference_is_rejected(self):
        errors = self.rejection(
            lambda: load_generator().render([entry("V1", 10)], "V9", {"V1": report({})}, rules())
        )
        self.assertIn("V9", errors)


class PairingTest(Rejection):
    def test_consecutive_ids_with_one_offset_share_a_range(self):
        text = render_items(
            ["minecraft:a", "minecraft:b", "minecraft:c"],
            ["minecraft:new", "minecraft:a", "minecraft:b", "minecraft:c"],
        )
        self.assertEqual(ranges(text, "V2_ITEM_TO_CLIENT"), [(0, 3, 1)])
        self.assertEqual(ranges(text, "V2_ITEM_TO_REFERENCE"), [(1, 3, -1)])
        self.assertIn("Protocol::V1 => None,", text)
        self.assertIn("Protocol::V2 => Some(&V2),", text)

    def test_a_renamed_entry_is_paired_in_both_directions(self):
        text = render_items(
            ["minecraft:a", "minecraft:old"],
            ["minecraft:new", "minecraft:a"],
            rules(renames={"minecraft:item": {"minecraft:old": "minecraft:new"}}),
        )
        self.assertEqual(ranges(text, "V2_ITEM_TO_CLIENT"), [(0, 1, 1), (1, 1, -1)])
        self.assertEqual(ranges(text, "V2_ITEM_TO_REFERENCE"), [(0, 1, 1), (1, 1, -1)])

    def test_a_substitute_gives_to_client_only(self):
        text = render_items(
            ["minecraft:a", "minecraft:gone"],
            ["minecraft:a"],
            rules(substitutes={"minecraft:item": {"minecraft:gone": "minecraft:a"}}),
        )
        self.assertEqual(ranges(text, "V2_ITEM_TO_CLIENT"), [(0, 1, 0), (1, 1, -1)])
        self.assertEqual(ranges(text, "V2_ITEM_TO_REFERENCE"), [(0, 1, 0)])

    def test_a_missing_substitute_is_rejected(self):
        errors = self.rejection(lambda: render_items(["minecraft:a", "minecraft:gone"], ["minecraft:a"]))
        for part in ("V2", "minecraft:item", "minecraft:gone"):
            self.assertIn(part, errors)

    def test_omitted_is_not_enough_for_substitute(self):
        substitutes = rules(omitted={"minecraft:item": ["minecraft:gone"]})
        errors = self.rejection(
            lambda: render_items(["minecraft:a", "minecraft:gone"], ["minecraft:a"], substitutes)
        )
        self.assertIn("minecraft:gone", errors)

    def test_substitute_or_omit_accepts_an_omitted_entry(self):
        policies = {"minecraft:item": "substitute_or_omit"}
        substitutes = rules(policies, omitted={"minecraft:item": ["minecraft:gone"]})
        text = render_items(["minecraft:a", "minecraft:gone"], ["minecraft:a"], substitutes)
        self.assertEqual(ranges(text, "V2_ITEM_TO_CLIENT"), [(0, 1, 0)])
        errors = self.rejection(
            lambda: render_items(["minecraft:a", "minecraft:gone"], ["minecraft:a"], rules(policies))
        )
        self.assertIn("minecraft:gone", errors)

    def test_by_name_and_remove_give_no_image(self):
        for policy in ("by_name", "remove"):
            with self.subTest(policy=policy):
                text = render_items(
                    ["minecraft:a", "minecraft:gone"], ["minecraft:a"], rules({"minecraft:item": policy})
                )
                self.assertEqual(ranges(text, "V2_ITEM_TO_CLIENT"), [(0, 1, 0)])

    def test_off_wire_gives_no_table(self):
        text = render_items(
            ["minecraft:a"],
            [],
            rules({"minecraft:worldgen/*": "off_wire"}),
            name="minecraft:worldgen/x",
        )
        self.assertNotIn("WORLDGEN_X", text)
        self.assertIn("registries: [None],", text)

    def test_codec_gives_no_table(self):
        text = render_items(
            ["minecraft:a", "minecraft:gone"], ["minecraft:b"], rules({"minecraft:item": "codec"})
        )
        self.assertNotIn("V2_ITEM", text)
        self.assertIn("registries: [None],", text)

    def test_a_gap_in_the_ids_starts_a_new_range(self):
        text = render_items(
            ["minecraft:a", "minecraft:gone", "minecraft:b"],
            ["minecraft:a", "minecraft:new", "minecraft:b"],
            rules({"minecraft:item": "remove"}),
        )
        self.assertEqual(ranges(text, "V2_ITEM_TO_CLIENT"), [(0, 1, 0), (2, 1, 0)])
        self.assertEqual(ranges(text, "V2_ITEM_TO_REFERENCE"), [(0, 1, 0), (2, 1, 0)])

    def test_two_entries_may_swap_their_names(self):
        renames = {"minecraft:item": {"minecraft:a": "minecraft:b", "minecraft:b": "minecraft:a"}}
        text = render_items(
            ["minecraft:a", "minecraft:b"], ["minecraft:a", "minecraft:b"], rules(renames=renames)
        )
        self.assertEqual(ranges(text, "V2_ITEM_TO_CLIENT"), [(0, 1, 1), (1, 1, -1)])

    def test_a_client_only_entry_has_no_image(self):
        text = render_items(["minecraft:a"], ["minecraft:a", "minecraft:new"])
        self.assertEqual(ranges(text, "V2_ITEM_TO_REFERENCE"), [(0, 1, 0)])

    def test_the_output_does_not_depend_on_the_input_order(self):
        def reversed_report(content):
            registries = {
                name: {"entries": dict(reversed(list(registry["entries"].items())))}
                for name, registry in reversed(list(content["registries"].items()))
            }
            return {"registries": registries, "blocks": dict(reversed(list(content["blocks"].items())))}

        reference = report(
            {
                "minecraft:item": registry("minecraft:a", "minecraft:b"),
                "minecraft:entity_type": registry("minecraft:pig", "minecraft:cow"),
            },
            {"minecraft:air": block(0), "minecraft:log": block(1, {"axis": ["x", "y"]})},
        )
        client = report(
            {
                "minecraft:item": registry("minecraft:b", "minecraft:a"),
                "minecraft:entity_type": registry("minecraft:cow", "minecraft:new", "minecraft:pig"),
            },
            {"minecraft:log": block(0, {"axis": ["x", "y"]}), "minecraft:air": block(2)},
        )
        render = load_generator().render
        first = render(PROTOCOLS, "V1", {"V1": reference, "V2": client}, rules())
        second = render(
            PROTOCOLS, "V1", {"V1": reversed_report(reference), "V2": reversed_report(client)}, rules()
        )
        self.assertEqual(first, second)
        self.assertEqual(ranges(first["tables.rs"], "V2_ENTITY_TYPE_TO_CLIENT"), [(0, 1, 2), (1, 1, -1)])


class BlockStateTest(Rejection):
    def render(self, reference, client, substitutes=None):
        reports = {
            name: report({"minecraft:block": registry(*blocks)}, blocks)
            for name, blocks in (("V1", reference), ("V2", client))
        }
        return load_generator().render(PROTOCOLS, "V1", reports, substitutes or rules())["tables.rs"]

    def test_a_client_only_property_takes_its_default(self):
        reference = {"minecraft:air": block(0), "minecraft:log": block(1, {"axis": ["x", "y"]})}
        client = {
            "minecraft:air": block(0),
            "minecraft:log": block(1, {"axis": ["x", "y"], "wet": ["true", "false"]}, default=1),
        }
        text = self.render(reference, client)
        self.assertEqual(ranges(text, "V2_BLOCK_STATES"), [(0, 1, 0), (1, 1, 1), (2, 1, 2)])
        self.assertIn("block_state_count: 5,", text)

    def test_a_reference_only_property_is_ignored(self):
        reference = {"minecraft:log": block(0, {"axis": ["x", "y"]})}
        client = {"minecraft:log": block(0)}
        text = self.render(reference, client)
        self.assertEqual(ranges(text, "V2_BLOCK_STATES"), [(0, 1, 0), (1, 1, -1)])

    def test_a_renamed_block_keeps_its_states(self):
        reference = {"minecraft:air": block(0), "minecraft:old": block(1)}
        client = {"minecraft:air": block(0), "minecraft:new": block(1)}
        substitutes = rules(renames={"minecraft:block": {"minecraft:old": "minecraft:new"}})
        self.assertEqual(ranges(self.render(reference, client, substitutes), "V2_BLOCK_STATES"), [(0, 2, 0)])

    def test_an_absent_block_is_rejected(self):
        reference = {"minecraft:air": block(0), "minecraft:gone": block(1)}
        errors = self.rejection(lambda: self.render(reference, {"minecraft:air": block(0)}))
        self.assertIn("minecraft:gone", errors)
        self.assertIn("state 1", errors)

    def test_an_absent_property_value_is_rejected(self):
        reference = {"minecraft:log": block(0, {"axis": ["x", "y"]})}
        client = {"minecraft:log": block(0, {"axis": ["x"]})}
        errors = self.rejection(lambda: self.render(reference, client))
        self.assertIn("minecraft:log", errors)
        self.assertIn("state 1", errors)


    def test_a_block_without_a_default_state_is_named(self):
        broken = block(1)
        del broken["states"][0]["default"]
        reference = {"minecraft:air": block(0), "minecraft:log": block(1)}
        errors = self.rejection(
            lambda: self.render(reference, {"minecraft:air": block(0), "minecraft:log": broken})
        )
        self.assertIn("V2: block minecraft:log has no default state", errors)

class RulesTest(Rejection):
    def assert_rejected(self, substitutes, part):
        errors = self.rejection(lambda: render_items(["minecraft:a"], ["minecraft:a"], substitutes))
        self.assertIn(part, errors)

    def test_a_policy_key_that_matches_nothing(self):
        for key in ("minecraft:nope", "minecraft:nope/*"):
            with self.subTest(key=key):
                self.assert_rejected(rules({key: "remove"}), key)

    def test_an_unknown_policy(self):
        self.assert_rejected(rules({"minecraft:item": "drop"}), "drop")

    def test_unknown_names(self):
        cases = [
            {"renames": {"minecraft:item": {"minecraft:nope": "minecraft:a"}}},
            {"renames": {"minecraft:item": {"minecraft:a": "minecraft:nope"}}},
            {"renames": {"minecraft:nope": {}}},
            {"substitutes": {"minecraft:item": {"minecraft:nope": "minecraft:a"}}},
            {"substitutes": {"minecraft:item": {"minecraft:a": "minecraft:nope"}}},
            {"omitted": {"minecraft:item": ["minecraft:nope"]}},
            {"nope": {}},
        ]
        for case in cases:
            with self.subTest(case=case):
                self.assert_rejected(rules(**case), "nope")

    def test_two_renames_to_one_name(self):
        renames = {"minecraft:item": {"minecraft:a": "minecraft:a", "minecraft:b": "minecraft:a"}}
        errors = self.rejection(
            lambda: render_items(["minecraft:a", "minecraft:b"], ["minecraft:a"], rules(renames=renames))
        )
        self.assertIn("renamed to one name", errors)

    def test_a_rename_to_the_name_of_another_reference_entry(self):
        renames = {"minecraft:item": {"minecraft:a": "minecraft:b"}}
        for policy in ("substitute", "by_name", "remove"):
            with self.subTest(policy=policy):
                errors = self.rejection(
                    lambda: render_items(
                        ["minecraft:a", "minecraft:b"],
                        ["minecraft:b"],
                        rules({"minecraft:item": policy}, renames=renames),
                    )
                )
                self.assertIn("minecraft:a is renamed to minecraft:b, the name of another reference entry", errors)

    def test_a_rule_for_a_registry_left_to_its_codec_is_rejected(self):
        for section in ("renames", "substitutes"):
            with self.subTest(section=section):
                rule = {section: {"minecraft:item": {"minecraft:gone": "minecraft:new"}}}
                errors = self.rejection(
                    lambda: render_items(
                        ["minecraft:a", "minecraft:gone"],
                        ["minecraft:a", "minecraft:new"],
                        rules({"minecraft:item": "codec"}, **rule),
                    )
                )
                self.assertIn("is translated by its codec", errors)

    def test_an_entry_without_an_id_is_named(self):
        reports = {
            "V1": report({"minecraft:item": {"entries": {"minecraft:a": {}}}}),
            "V2": report({"minecraft:item": registry("minecraft:a")}),
        }
        errors = self.rejection(lambda: load_generator().render(PROTOCOLS, "V1", reports, rules()))
        self.assertIn("V1: minecraft:item entry minecraft:a has no protocol_id", errors)

    def test_a_registry_name_that_is_not_a_key(self):
        errors = self.rejection(
            lambda: render_items(["minecraft:a"], ["minecraft:a"], name="minecraft:x;y")
        )
        self.assertIn("registry name", errors)

    def test_an_unknown_protocol(self):
        self.assert_rejected({"policies": {}, "protocols": {"V9": {}}}, "V9")

    def test_a_rule_that_changes_nothing_is_rejected(self):
        gone = ["minecraft:a", "minecraft:gone"]
        omit = {"minecraft:item": "substitute_or_omit"}
        cases = [
            (
                "a substitute for an entry that has an image",
                ["minecraft:a", "minecraft:b"],
                ["minecraft:a", "minecraft:b"],
                rules(substitutes={"minecraft:item": {"minecraft:a": "minecraft:b"}}),
                ["minecraft:item", "minecraft:a", "has an image"],
            ),
            (
                "an omitted entry that has an image",
                ["minecraft:a"],
                ["minecraft:a"],
                rules(omit, omitted={"minecraft:item": ["minecraft:a"]}),
                ["minecraft:item", "minecraft:a", "has an image"],
            ),
            (
                "an entry both substituted and omitted",
                gone,
                ["minecraft:a"],
                rules(
                    omit,
                    substitutes={"minecraft:item": {"minecraft:gone": "minecraft:a"}},
                    omitted={"minecraft:item": ["minecraft:gone"]},
                ),
                ["minecraft:item", "minecraft:gone", "both"],
            ),
            (
                "an entry renamed to itself",
                ["minecraft:a"],
                ["minecraft:a"],
                rules(renames={"minecraft:item": {"minecraft:a": "minecraft:a"}}),
                ["minecraft:item", "minecraft:a", "renamed to itself"],
            ),
        ]
        for policy in ("by_name", "remove"):
            cases.append(
                (
                    f"a substitute under {policy}",
                    gone,
                    ["minecraft:a"],
                    rules(
                        {"minecraft:item": policy},
                        substitutes={"minecraft:item": {"minecraft:gone": "minecraft:a"}},
                    ),
                    ["minecraft:item", policy, "substitutes"],
                )
            )
        for policy in ("substitute", "by_name", "remove"):
            cases.append(
                (
                    f"an omitted entry under {policy}",
                    gone,
                    ["minecraft:a"],
                    rules({"minecraft:item": policy}, omitted={"minecraft:item": ["minecraft:gone"]}),
                    ["minecraft:item", policy, "minecraft:gone"],
                )
            )
        for label, reference, client, substitutes, parts in cases:
            with self.subTest(label):
                errors = self.rejection(lambda: render_items(reference, client, substitutes))
                for part in parts:
                    self.assertIn(part, errors)
                self.assertEqual(len(errors.strip().splitlines()), 1)

    def test_a_rule_for_a_registry_off_the_wire_is_rejected(self):
        name = "minecraft:worldgen/x"
        policies = {"minecraft:worldgen/*": "off_wire"}
        sections = {
            "renames": {name: {"minecraft:a": "minecraft:b"}},
            "substitutes": {name: {"minecraft:a": "minecraft:b"}},
            "omitted": {name: ["minecraft:a"]},
        }
        for section, content in sections.items():
            with self.subTest(section):
                errors = self.rejection(
                    lambda: render_items(
                        ["minecraft:a"], ["minecraft:b"], rules(policies, **{section: content}), name=name
                    )
                )
                for part in (name, "off the wire", section):
                    self.assertIn(part, errors)


SYNCED_LIST = [{"id": "minecraft:song", "folder": "song"}, {"id": "minecraft:biome", "folder": "worldgen/biome"}]


def render_plan(
    client_synced, extra=("minecraft:zeta", "minecraft:alpha"), reference_synced=None, tags=None, registries=None
):
    reference_tags, client_tags = tags or ({}, {})
    registries = registries or {}
    reference_synced = reference_synced or {"song": ["minecraft:a"], "worldgen/biome": ["minecraft:plains"]}
    protocols = [entry("V1", 10), dict(entry("V2", 11), synced_registries=list(extra))]
    reports = {
        "V1": {"synced": reference_synced, "tags": reference_tags, "registries": registries},
        "V2": {"synced": client_synced, "tags": client_tags, "registries": registries},
    }
    return load_generator().render_plan(protocols, "V1", reports, SYNCED_LIST)


class PlanTest(Rejection):
    CLIENT = {
        "zeta": ["minecraft:z2", "minecraft:z1"],
        "alpha": ["minecraft:one"],
        "song": ["minecraft:new", "minecraft:also"],
        "worldgen/biome": ["minecraft:meadow", "minecraft:plains"],
    }

    def plan(self, text, variant):
        match = re.search(r"static %s: ConfigPlan = ConfigPlan \{(.*?)\};" % variant, text, re.S)
        assert match, variant
        return re.sub(r",(?=[\]}])", "", re.sub(r"\s+", "", match.group(1))).rstrip(",")

    def test_extra_registries_and_entries_keep_their_order(self):
        text = render_plan(self.CLIENT)
        self.assertEqual(
            self.plan(text, "V2"),
            'core_pack_versions:&["1.0"],extra_registries:&['
            'SyncedEntries{registry:"minecraft:zeta",entries:&["minecraft:z1","minecraft:z2"]},'
            'SyncedEntries{registry:"minecraft:alpha",entries:&["minecraft:one"]}],'
            'extra_entries:&['
            'SyncedEntries{registry:"minecraft:song",entries:&["minecraft:also","minecraft:new"]},'
            'SyncedEntries{registry:"minecraft:biome",entries:&["minecraft:meadow"]}],extra_tags:&[]',
        )
        self.assertIn("Protocol::V2 => &V2,", text)

    def test_the_reference_plan_is_empty(self):
        text = render_plan(self.CLIENT)
        self.assertEqual(
            self.plan(text, "V1"),
            'core_pack_versions:&["1.0"],extra_registries:&[],extra_entries:&[],extra_tags:&[]',
        )
        self.assertIn("Protocol::V1 => &V1,", text)

    def test_a_registry_without_new_entries_is_left_out(self):
        client = {"song": [], "worldgen/biome": ["minecraft:plains"]}
        self.assertIn("extra_entries:&[]", self.plan(render_plan(client, extra=()), "V2"))

    def test_an_extra_registry_absent_from_the_client_is_rejected(self):
        errors = self.rejection(lambda: render_plan(self.CLIENT, extra=("minecraft:nope",)))
        self.assertIn("V2", errors)
        self.assertIn("minecraft:nope", errors)

    def tagged(self, reference_tags, client_tags):
        registries = {"minecraft:item": registry("minecraft:stone", "minecraft:ice")}
        text = render_plan(self.CLIENT, extra=(), tags=(reference_tags, client_tags), registries=registries)
        return self.plan(text, "V2").split("extra_tags:", 1)[1]

    def test_a_tag_the_reference_lacks_is_emitted_with_the_client_ids(self):
        tags = {"item": {"minecraft:cold/blue": ["minecraft:ice", "minecraft:stone"]}}
        self.assertEqual(
            self.tagged({}, tags),
            '&[ExtraTags{registry:"minecraft:item",tags:&['
            'ExtraTag{name:"minecraft:cold/blue",entries:TagEntries::Ids(&[1,0])}]}]',
        )

    def test_a_tag_of_both_sides_is_not_emitted(self):
        tags = {"item": {"minecraft:cold": ["minecraft:ice"]}}
        self.assertEqual(self.tagged(tags, tags), "&[]")

    def test_a_tag_of_a_registry_the_client_does_not_receive_is_not_emitted(self):
        self.assertEqual(self.tagged({}, {"worldgen/feature": {"minecraft:t": ["minecraft:x"]}}), "&[]")

    def test_a_tag_of_a_synchronized_registry_is_emitted_with_names(self):
        tags = {"worldgen/biome": {"minecraft:wet": ["minecraft:meadow"]}}
        self.assertEqual(
            self.tagged({}, tags),
            '&[ExtraTags{registry:"minecraft:biome",tags:&[]}]'.replace(
                "tags:&[]",
                'tags:&[ExtraTag{name:"minecraft:wet",entries:TagEntries::Names(&["minecraft:meadow"])}]',
            ),
        )

    def test_a_required_entry_the_client_lacks_is_rejected(self):
        errors = self.rejection(lambda: self.tagged({}, {"item": {"minecraft:t": ["minecraft:nope"]}}))
        self.assertIn("minecraft:nope", errors)

    def test_a_client_folder_absent_from_the_report_is_rejected(self):
        errors = self.rejection(lambda: render_plan({"song": []}, extra=()))
        self.assertIn("V2", errors)
        self.assertIn("worldgen/biome", errors)

    def test_a_reference_folder_absent_from_the_report_is_rejected(self):
        errors = self.rejection(lambda: render_plan(self.CLIENT, reference_synced={"song": []}))
        self.assertIn("worldgen/biome", errors)


def fields(*names, serializer="INT"):
    return [["Mob", name, serializer] for name in names]


def render_metadata(reference_types, client_types):
    numbers = {"minecraft:entity_type": registry("minecraft:pig", "minecraft:cow")}
    reports = {
        "V1": {"registries": numbers, "accessors": {"types": reference_types}},
        "V2": {"registries": numbers, "accessors": {"types": client_types}},
    }
    return load_generator().render_metadata(PROTOCOLS, "V1", reports)


class MetadataTest(Rejection):
    def rows(self, text):
        compact = re.sub(r",(?=[\]})])", "", re.sub(r"\s+", "", text))
        return re.findall(r"TypeLayout\{entity_type:(\d+),indexes:&\[(.*?)\]", compact)

    def test_a_field_inserted_in_the_middle_shifts_the_later_ones(self):
        text = render_metadata(
            {"minecraft:cow": fields("a", "b", "c")}, {"minecraft:cow": fields("a", "new", "b", "c")}
        )
        self.assertEqual(self.rows(text), [("1", "Some(0),Some(2),Some(3)")])
        self.assertIn("Protocol::V1 => &[],", text)
        self.assertIn("Protocol::V2 => V2,", text)

    def test_a_removed_field_has_no_index(self):
        text = render_metadata({"minecraft:pig": fields("a", "b", "c")}, {"minecraft:pig": fields("a", "c")})
        self.assertEqual(self.rows(text), [("0", "Some(0),None,Some(1)")])

    def test_rows_are_sorted_by_entity_type(self):
        reference = {"minecraft:cow": fields("a"), "minecraft:pig": fields("a")}
        client = {"minecraft:cow": fields("new", "a"), "minecraft:pig": fields("new", "a")}
        self.assertEqual([row[0] for row in self.rows(render_metadata(reference, client))], ["0", "1"])

    def test_a_changed_serializer_is_rejected_with_the_names(self):
        errors = self.rejection(
            lambda: render_metadata(
                {"minecraft:pig": fields("a")}, {"minecraft:pig": fields("a", serializer="BYTE")}
            )
        )
        for part in ("V2", "minecraft:pig", "Mob.a", "INT", "BYTE"):
            self.assertIn(part, errors)

    def test_a_type_absent_from_the_client_gets_no_row(self):
        text = render_metadata({"minecraft:pig": fields("a")}, {})
        self.assertEqual(self.rows(text), [])
        self.assertNotIn("TypeLayout {", text)


class MainTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.out = self.root / "generated"
        self.protocols = self.root / "protocols.json"
        self.substitutes = self.root / "substitutes.json"
        self.synced = self.root / "synced_registries.json"
        self.synced.write_text(json.dumps([{"id": "minecraft:song", "folder": "song"}]))
        self.write("V1", [entry("V1", 10)])

    def write(self, reference, protocols):
        self.protocols.write_text(json.dumps({"reference": reference, "protocols": protocols}))
        self.substitutes.write_text(json.dumps(rules()))
        (self.root / "V1").mkdir(exist_ok=True)
        content = report({"minecraft:item": registry("minecraft:a")})
        for name in ("registries", "blocks"):
            (self.root / "V1" / f"{name}.json").write_text(json.dumps(content[name]))
        (self.root / "V1" / "synced.json").write_text(json.dumps({"song": ["minecraft:a"]}))
        (self.root / "V1" / "accessors.json").write_text(json.dumps({"types": {}}))
        (self.root / "V1" / "tags.json").write_text(json.dumps({}))

    def run_tool(self, *extra):
        errors = io.StringIO()
        arguments = ["--protocols", str(self.protocols), "--substitutes", str(self.substitutes)]
        arguments += ["--re-root", str(self.root), "--out", str(self.out)]
        arguments += ["--synced-registries", str(self.synced)]
        with contextlib.redirect_stderr(errors):
            try:
                code = load_generator().main(arguments + list(extra))
            except SystemExit as stop:
                code = stop.code
        return code or 0, errors.getvalue()

    def snapshot(self):
        return {path.name: path.read_bytes() for path in self.out.iterdir()}

    def test_check_compares_without_writing(self):
        self.assertEqual(self.run_tool("--check")[0], 1)
        self.assertFalse(self.out.exists())
        self.assertEqual(self.run_tool()[0], 0)
        self.assertEqual(self.run_tool("--check")[0], 0)
        (self.out / "tables.rs").write_text("stale\n")
        before = self.snapshot()
        code, errors = self.run_tool("--check")
        self.assertEqual(code, 1)
        self.assertEqual(len(errors.strip().splitlines()), 1)
        self.assertEqual(self.snapshot(), before)

    def test_check_rejects_a_reference_entry_without_a_client_image(self):
        self.write("V1", [entry("V1", 10), entry("V2", 11)])
        (self.root / "V2").mkdir()
        content = report({"minecraft:item": registry()})
        for name in ("registries", "blocks"):
            (self.root / "V2" / f"{name}.json").write_text(json.dumps(content[name]))
        for name in ("synced", "accessors", "tags"):
            (self.root / "V2" / f"{name}.json").write_text((self.root / "V1" / f"{name}.json").read_text())
        code, errors = self.run_tool("--check")
        self.assertEqual(code, 2)
        self.assertIn("minecraft:a has no image and no substitute", errors)

    def test_check_sees_a_stale_plan(self):
        self.assertEqual(self.run_tool()[0], 0)
        (self.out / "plan.rs").write_text("stale\n")
        self.assertEqual(self.run_tool("--check")[0], 1)

    def test_check_sees_a_stale_metadata_table(self):
        self.assertEqual(self.run_tool()[0], 0)
        (self.out / "metadata.rs").write_text("stale\n")
        self.assertEqual(self.run_tool("--check")[0], 1)

    def test_check_sees_an_extra_file(self):
        self.assertEqual(self.run_tool()[0], 0)
        (self.out / "extra.rs").write_text("")
        self.assertEqual(self.run_tool("--check")[0], 1)

    def test_check_sees_an_extra_folder(self):
        self.assertEqual(self.run_tool()[0], 0)
        (self.out / "extra").mkdir()
        self.assertEqual(self.run_tool("--check")[0], 1)

    def test_a_missing_report_names_the_path(self):
        (self.root / "V1" / "blocks.json").unlink()
        code, errors = self.run_tool()
        self.assertEqual(code, 2)
        self.assertIn(str(self.root / "V1" / "blocks.json"), errors)
        self.assertFalse(self.out.exists())

    def test_a_missing_tags_report_names_the_path(self):
        (self.root / "V1" / "tags.json").unlink()
        code, errors = self.run_tool()
        self.assertEqual(code, 2)
        self.assertIn(str(self.root / "V1" / "tags.json"), errors)

    def test_an_unknown_reference_exits_2(self):
        self.write("V9", [entry("V1", 10)])
        code, errors = self.run_tool()
        self.assertEqual(code, 2)
        self.assertIn("V9", errors)

    def test_a_malformed_report_exits_2(self):
        (self.root / "V1" / "registries.json").write_text("[1]")
        code, errors = self.run_tool()
        self.assertEqual(code, 2)
        self.assertNotIn("Traceback", errors)


class Phase261Test(Rejection):
    SOUNDS = {
        "V1": ("minecraft:old", "minecraft:music.new"),
        "V2": ("minecraft:old",),
    }

    def gap_data(self, content):
        registries = {
            name: {
                "minecraft:sound_event": registry(*sounds),
                "minecraft:environment_attribute": registry("minecraft:audio/music"),
            }
            for name, sounds in self.SOUNDS.items()
        }
        reports = {
            "V1": {"synced": {"song": ["minecraft:a"]}, "tags": {}, "registries": registries["V1"]},
            "V2": {"synced": {"song": []}, "tags": {}, "registries": registries["V2"]},
        }
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory) / "song"
            folder.mkdir()
            (folder / "a.json").write_text(json.dumps(content))
            text = load_generator().render_plan(PROTOCOLS, "V1", reports, SYNCED_LIST[:1], Path(directory))
        match = re.search(r'json:\s*("(?:[^"\\]|\\.)*")', text)
        assert match, text
        return json.loads(json.loads(match.group(1)))

    def test_a_sound_the_client_lacks_is_written_in_the_direct_form(self):
        content = {
            "sound_event": "minecraft:music.new",
            "attributes": {"minecraft:audio/music": {"default": [{"sound": "minecraft:music.new"}]}},
        }
        direct = {"sound_id": "minecraft:music.new"}
        self.assertEqual(
            self.gap_data(content),
            {"sound_event": direct, "attributes": {"minecraft:audio/music": {"default": [{"sound": direct}]}}},
        )

    def test_a_sound_the_client_has_stays_a_name(self):
        content = {"sound_event": "minecraft:old", "other": "minecraft:unknown"}
        self.assertEqual(self.gap_data(content), content)

    def bed_tables(self):
        client = {"minecraft:block_entity_type": registry("minecraft:chest", "minecraft:bed")}
        reports = {
            "V1": report({"minecraft:block_entity_type": registry("minecraft:chest")}),
            "V2": report(client),
        }
        return load_generator().render(PROTOCOLS, "V1", reports, rules())["tables.rs"]

    def test_the_client_only_bed_block_entity_is_looked_up_by_name(self):
        text = re.sub(r"\s+", "", self.bed_tables())
        self.assertIn("Protocol::V1=>None,Protocol::V2=>Some(1),", text)


class Phase262Test(Rejection):
    def blocks(self, reference, client, substitutes):
        reports = {
            name: report({"minecraft:block": registry(*blocks)}, blocks)
            for name, blocks in (("V1", reference), ("V2", client))
        }
        return load_generator().render(PROTOCOLS, "V1", reports, substitutes)["tables.rs"]

    def test_a_substituted_block_keeps_the_values_the_substitute_has(self):
        reference = {
            "minecraft:air": block(0),
            "minecraft:gone": block(1, {"axis": ["x", "y"]}),
            "minecraft:log": block(3, {"axis": ["x", "y"], "wet": ["true", "false"]}, default=1),
        }
        client = {"minecraft:air": block(0), "minecraft:log": block(1, {"axis": ["x", "y"], "wet": ["true", "false"]}, default=1)}
        substitutes = rules(substitutes={"minecraft:block": {"minecraft:gone": "minecraft:log"}})
        text = self.blocks(reference, client, substitutes)
        self.assertEqual(ranges(text, "V2_BLOCK_STATES"), [(0, 1, 0), (1, 1, 1), (2, 1, 2), (3, 4, -2)])

    def test_a_policy_of_one_protocol_leaves_the_others_their_table(self):
        content = {"minecraft:item": registry("minecraft:a", "minecraft:gone")}
        protocols = [entry("V1", 10), entry("V2", 11), entry("V3", 12)]
        reports = {
            "V1": report(content),
            "V2": report({"minecraft:item": registry("minecraft:a")}),
            "V3": report(content),
        }
        substitutes = {"policies": {}, "protocols": {"V2": {"policies": {"minecraft:item": "off_wire"}}}}
        text = load_generator().render(protocols, "V1", reports, substitutes)["tables.rs"]
        self.assertNotIn("V2_ITEM", text)
        self.assertEqual(ranges(text, "V3_ITEM_TO_CLIENT"), [(0, 2, 0)])

    def test_a_state_remap_rewrites_the_values_of_the_substitute(self):
        reference = {"minecraft:air": block(0), "minecraft:gone": block(1, {"age": ["0", "1"]})}
        client = {"minecraft:air": block(0), "minecraft:crop": block(1, {"age": ["0", "1", "2"]})}
        substitutes = rules(
            substitutes={"minecraft:block": {"minecraft:gone": "minecraft:crop"}},
            state_remaps={"minecraft:gone": {"age": {"0": "1", "1": "2"}}},
        )
        self.assertEqual(ranges(self.blocks(reference, client, substitutes), "V2_BLOCK_STATES"), [(0, 1, 0), (1, 2, 1)])

    def test_a_state_remap_that_changes_nothing_is_rejected(self):
        reference = {"minecraft:air": block(0), "minecraft:log": block(1, {"age": ["0"]})}
        for remap in (
            {"minecraft:log": {"age": {"0": "0"}}},
            {"minecraft:air": {"age": {"0": "1"}}},
        ):
            with self.subTest(remap=remap):
                errors = self.rejection(lambda: self.blocks(reference, reference, rules(state_remaps=remap)))
                self.assertIn("state_remaps", errors)

    def test_an_accessor_owner_renamed_in_the_client_keeps_its_indexes(self):
        numbers = {"minecraft:entity_type": registry("minecraft:pig")}
        reports = {
            "V1": {"registries": numbers, "accessors": {"types": {"minecraft:pig": [["Pig", "a", "INT"]]}}},
            "V2": {"registries": numbers, "accessors": {"types": {"minecraft:pig": [["PIG", "a", "INT"]]}}},
        }
        text = load_generator().render_metadata(
            PROTOCOLS, "V1", reports, rules(accessor_owner_renames={"Pig": "PIG"})
        )
        self.assertNotIn("TypeLayout {", text)
        errors = self.rejection(
            lambda: load_generator().render_metadata(
                PROTOCOLS, "V1", reports, rules(accessor_owner_renames={"Cow": "PIG"})
            )
        )
        self.assertIn("accessor_owner_renames", errors)

    def test_a_type_absent_from_the_client_is_listed_as_absent(self):
        text = render_metadata({"minecraft:pig": fields("a"), "minecraft:cow": fields("a")}, {"minecraft:pig": fields("a")})
        compact = re.sub(r"\s+", "", text)
        self.assertIn("staticV2_ABSENT:&[i32]=&[1];", compact)

    def test_mv_2_a_substituted_type_takes_the_layout_of_its_substitute(self):
        numbers = {"minecraft:entity_type": registry("minecraft:cushion", "minecraft:interaction")}
        reports = {
            "V1": {
                "registries": numbers,
                "accessors": {
                    "types": {
                        "minecraft:cushion": [["Entity", "flags", "BYTE"], ["Cushion", "color", "DYE_COLOR"]],
                        "minecraft:interaction": [["Entity", "flags", "BYTE"], ["Interaction", "width", "FLOAT"]],
                    }
                },
            },
            "V2": {
                "registries": {"minecraft:entity_type": registry("minecraft:interaction")},
                "accessors": {
                    "types": {
                        "minecraft:interaction": [["Entity", "flags", "BYTE"], ["Interaction", "width", "FLOAT"]],
                    }
                },
            },
        }
        substitutes = rules(substitutes={"minecraft:entity_type": {"minecraft:cushion": "minecraft:interaction"}})
        text = load_generator().render_metadata(PROTOCOLS, "V1", reports, substitutes)
        compact = re.sub(r",(?=[\]})])", "", re.sub(r"\s+", "", text))
        self.assertIn("TypeLayout{entity_type:0,indexes:&[Some(0),None]}", compact)
        self.assertIn("staticV2_ABSENT:&[i32]=&[];", compact)

    def plan(self, absent, client=None, datapack=None):
        protocols = [entry("V1", 10), dict(entry("V2", 11), absent_synced_registries=absent)]
        attributes = {"minecraft:environment_attribute": registry("minecraft:sky")}
        client = {"worldgen/biome": ["minecraft:plains"]} if client is None else client
        reports = {
            "V1": {
                "synced": {"song": ["minecraft:a"], "worldgen/biome": ["minecraft:new", "minecraft:plains"]},
                "tags": {},
                "registries": attributes,
            },
            "V2": {"synced": client, "tags": {"song": {"minecraft:t": []}}, "registries": attributes},
        }
        return load_generator().render_plan(protocols, "V1", reports, SYNCED_LIST, datapack)

    def test_a_declared_absent_registry_is_skipped_with_its_tags(self):
        compact = re.sub(r"\s+", "", self.plan(["minecraft:song"]))
        self.assertIn('skipped_registries:&["minecraft:song"]', compact)
        self.assertNotIn('registry:"minecraft:song"', compact)

    def test_a_registry_declared_absent_that_the_client_has_is_rejected(self):
        client = {"song": ["minecraft:a"], "worldgen/biome": ["minecraft:plains"]}
        errors = self.rejection(lambda: self.plan(["minecraft:song"], client))
        self.assertIn("minecraft:song", errors)

    def test_a_reference_entry_absent_from_the_client_is_sent_with_data_it_knows(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root) / "worldgen" / "biome"
            folder.mkdir(parents=True)
            (folder / "new.json").write_text(
                json.dumps(
                    {
                        "attributes": {"minecraft:sky": "#fff", "minecraft:unknown": 1},
                        "features": [],
                        "carvers": [],
                        "temperature": 0.5,
                    }
                )
            )
            compact = re.sub(r"\s+", "", self.plan(["minecraft:song"], datapack=Path(root)))
        self.assertIn('entry:"minecraft:new"', compact)
        self.assertIn('minecraft:sky', compact)
        self.assertNotIn("minecraft:unknown", compact)
        self.assertNotIn("features", compact)

    def test_mv_30_a_missing_substitute_of_776_fails_the_check(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            items = registry("minecraft:a", "minecraft:gone")
            client_items = registry("minecraft:a")
            for variant, content in (("V1", items), ("V776", client_items)):
                (root / variant).mkdir()
                for name, value in (
                    ("registries", {"minecraft:item": content}),
                    ("blocks", {"minecraft:air": block(0)}),
                    ("synced", {"song": []}),
                    ("accessors", {"types": {}}),
                    ("tags", {}),
                ):
                    (root / variant / f"{name}.json").write_text(json.dumps(value))
            (root / "protocols.json").write_text(
                json.dumps({"reference": "V1", "protocols": [entry("V776", 776), entry("V1", 777)]})
            )
            (root / "substitutes.json").write_text(json.dumps({"policies": {}, "protocols": {}}))
            (root / "synced.json").write_text(json.dumps([{"id": "minecraft:song", "folder": "song"}]))
            arguments = ["--protocols", str(root / "protocols.json"), "--substitutes", str(root / "substitutes.json")]
            arguments += ["--synced-registries", str(root / "synced.json"), "--re-root", str(root)]
            arguments += ["--out", str(root / "out"), "--check"]
            errors = self.rejection(lambda: load_generator().main(arguments))
        for part in ("V776", "minecraft:item", "minecraft:gone"):
            self.assertIn(part, errors)


if __name__ == "__main__":
    unittest.main()
