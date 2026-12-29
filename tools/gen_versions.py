import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
DEFAULT_PROTOCOLS = REPO / "tools" / "versions" / "protocols.json"
DEFAULT_SUBSTITUTES = REPO / "tools" / "versions" / "substitutes.json"
DEFAULT_SYNCED_REGISTRIES = REPO / "tools" / "versions" / "synced_registries.json"
DEFAULT_RE_ROOT = REPO.parent / "re"
DEFAULT_OUT = REPO / "crates" / "rspigot-versions" / "src" / "generated"
VARIANT = re.compile(r"V[0-9]+(_[0-9]+)*")
REGISTRY_NAME = re.compile(r"minecraft:[a-z0-9_]+(/[a-z0-9_]+)*")
ENTRY_NAME = re.compile(r"minecraft:[a-z0-9_.\-]+(/[a-z0-9_.\-]+)*")
BLOCK_REGISTRY = "minecraft:block"
ENTITY_REGISTRY = "minecraft:entity_type"
BLOCK_ENTITY_REGISTRY = "minecraft:block_entity_type"
SOUND_REGISTRY = "minecraft:sound_event"
BED_BLOCK_ENTITY = "minecraft:bed"
MAX_FIELD_INDEX = 255
DEFAULT_POLICY = "substitute"
POLICIES = {"substitute", "substitute_or_omit", "by_name", "remove", "off_wire", "codec"}
NO_IMAGE_POLICIES = ("by_name", "remove")
NO_TABLE_POLICIES = ("off_wire", "codec")
REGISTRY_SECTIONS = {"renames", "substitutes", "omitted"}
SECTIONS = REGISTRY_SECTIONS | {"policies", "state_remaps", "accessor_owner_renames"}
BIOME_FOLDER = "worldgen/biome"
BIOME_GENERATION_KEYS = {"carvers", "features", "spawners", "spawn_costs", "creature_spawn_probability"}
ATTRIBUTE_REGISTRY = "minecraft:environment_attribute"
WILDCARD = "/*"


def fail(message):
    print(message, file=sys.stderr)
    raise SystemExit(2)


def pascal_case(registry):
    words = re.split(r"[/_]", registry.split(":", 1)[1])
    return "".join(word[:1].upper() + word[1:] for word in words)


def screaming_case(registry):
    return registry.split(":", 1)[1].replace("/", "_").upper()


def dense(label, ids):
    if sorted(ids) != list(range(len(ids))):
        fail(f"{label}: the ids are not dense from 0")


def registry_entries(variant, registries):
    entries = {}
    for registry, content in registries.items():
        if not REGISTRY_NAME.fullmatch(registry):
            fail(f"{variant}: unexpected registry name {registry!r}")
        ids = {}
        for name, value in content["entries"].items():
            if "protocol_id" not in value:
                fail(f"{variant}: {registry} entry {name} has no protocol_id")
            ids[name] = value["protocol_id"]
        if not all(type(value) is int for value in ids.values()):
            fail(f"{variant}: {registry} has an id that is not a number")
        dense(f"{variant}: {registry}", list(ids.values()))
        entries[registry] = ids
    return entries


def state_ids(variant, blocks):
    ids = [state["id"] for block in blocks.values() for state in block["states"]]
    dense(f"{variant}: block states", ids)
    return len(ids)


def policy_table(policies, registries):
    exact = {}
    prefixed = []
    for key, policy in policies.items():
        if policy not in POLICIES:
            fail(f"unknown policy {policy!r} for {key}")
        if key.endswith(WILDCARD):
            prefix = key[: -len(WILDCARD) + 1]
            matched = [registry for registry in registries if registry.startswith(prefix)]
            prefixed.append((len(prefix), matched, policy))
        else:
            matched = [key] if key in registries else []
            exact.update({registry: policy for registry in matched})
        if not matched:
            fail(f"the policy key {key} matches no registry of the reference")
    table = dict.fromkeys(registries, DEFAULT_POLICY)
    for _, matched, policy in sorted(prefixed, key=lambda item: item[0]):
        table.update(dict.fromkeys(matched, policy))
    table.update(exact)
    return table


def check_names(variant, section, registry, names, entries):
    if registry not in entries:
        fail(f"{variant}: {section} names the unknown registry {registry}")
    for name in names:
        if name not in entries[registry]:
            fail(f"{variant}: {section} of {registry} names the unknown entry {name}")


def check_rules(variant, rules, policies, reference, client):
    unknown = sorted(set(rules) - SECTIONS)
    if unknown:
        fail(f"{variant}: unknown key {unknown[0]!r} in the substitutes")
    for section in ("renames", "substitutes"):
        for registry, pairs in rules.get(section, {}).items():
            check_names(variant, section, registry, pairs, reference)
            check_names(variant, section, registry, pairs.values(), client)
    for registry, pairs in rules.get("renames", {}).items():
        if len(set(pairs.values())) != len(pairs):
            fail(f"{variant}: two entries of {registry} are renamed to one name")
        for name, target in pairs.items():
            if name == target:
                fail(f"{variant}: {registry} entry {name} is renamed to itself")
            if target in reference[registry] and target not in pairs:
                fail(f"{variant}: {registry} entry {name} is renamed to {target}, the name of another reference entry")
    for registry, names in rules.get("omitted", {}).items():
        check_names(variant, "omitted", registry, names, reference)
    for section in sorted(REGISTRY_SECTIONS):
        for registry in rules.get(section, {}):
            if policies[registry] == "off_wire":
                fail(f"{variant}: {registry} is off the wire, its {section} are not used")
            if policies[registry] == "codec":
                fail(f"{variant}: {registry} is translated by its codec, its {section} are not used")
    for registry in rules.get("substitutes", {}):
        if policies[registry] in NO_IMAGE_POLICIES:
            fail(f"{variant}: {registry} has the policy {policies[registry]}, its substitutes are not used")
    for registry, names in rules.get("omitted", {}).items():
        if policies[registry] != "substitute_or_omit":
            listed = ", ".join(sorted(names))
            fail(f"{variant}: {registry} has the policy {policies[registry]}, omitted is not used: {listed}")


def name_pairs(reference_names, client_names, renames):
    taken = set(renames.values())
    pairs = {}
    for name in reference_names:
        if name in renames:
            pairs[name] = renames[name]
        elif name not in taken and name in client_names:
            pairs[name] = name
    return pairs


def compress(mapping):
    ranges = []
    for source, target in sorted(mapping.items()):
        offset = target - source
        if ranges:
            start, length, previous = ranges[-1]
            if start + length == source and previous == offset:
                ranges[-1] = (start, length + 1, offset)
                continue
        ranges.append((source, 1, offset))
    return ranges


def registry_maps(variant, registry, policy, rules, reference_ids, client_ids):
    pairs = name_pairs(reference_ids, client_ids, rules.get("renames", {}).get(registry, {}))
    substitutes = rules.get("substitutes", {}).get(registry, {})
    omitted = rules.get("omitted", {}).get(registry, [])
    to_client = {}
    to_reference = {}
    for name, number in sorted(reference_ids.items(), key=lambda item: item[1]):
        if name in substitutes and name in omitted:
            fail(f"{variant}: {registry} entry {name} is both substituted and omitted")
        if name in pairs:
            if name in substitutes or name in omitted:
                fail(f"{variant}: {registry} entry {name} has an image, its rule is not used")
            image = client_ids[pairs[name]]
            to_client[number] = image
            to_reference[image] = number
        elif policy in NO_IMAGE_POLICIES or name in omitted:
            continue
        elif name in substitutes:
            to_client[number] = client_ids[substitutes[name]]
        else:
            fail(f"{variant}: {registry} entry {name} has no image and no substitute")
    return compress(to_client), compress(to_reference)


def check_state_remaps(variant, reference_blocks, substitutes, remaps):
    for name, properties in remaps.items():
        values = reference_blocks.get(name, {}).get("properties", {})
        if name not in substitutes:
            fail(f"{variant}: state_remaps names {name}, which is not substituted")
        for key, pairs in properties.items():
            for value, target in pairs.items():
                if value not in values.get(key, []) or value == target:
                    fail(f"{variant}: state_remaps of {name} changes nothing for {key}={value}")


def block_state_map(variant, reference_blocks, client_blocks, renames, substitutes=None, remaps=None):
    pairs = name_pairs(reference_blocks, client_blocks, renames)
    substitutes = substitutes or {}
    remaps = remaps or {}
    check_state_remaps(variant, reference_blocks, substitutes, remaps)
    mapping = {}
    for name, block in sorted(reference_blocks.items()):
        first = block["states"][0]["id"]
        image_name = pairs.get(name, substitutes.get(name))
        if image_name is None:
            fail(f"{variant}: block {name} is absent, state {first} has no image")
        target = client_blocks[image_name]
        by_properties = {
            tuple(sorted(state.get("properties", {}).items())): state["id"] for state in target["states"]
        }
        default_state = next((state for state in target["states"] if state.get("default")), None)
        if default_state is None:
            fail(f"{variant}: block {image_name} has no default state")
        default = default_state.get("properties", {})
        for state in block["states"]:
            properties = {
                key: remaps.get(name, {}).get(key, {}).get(value, value)
                for key, value in state.get("properties", {}).items()
            }
            wanted = {key: properties.get(key, default.get(key)) for key in target.get("properties", {})}
            image = by_properties.get(tuple(sorted(wanted.items())))
            if image is None:
                fail(f"{variant}: block {name}, state {state['id']} has no image")
            mapping[state["id"]] = image
    return compress(mapping)


def emit_registries(reference, registries, entries, state_count):
    variants = [pascal_case(registry) for registry in registries]
    counts = ", ".join(str(len(entries[registry])) for registry in registries)
    lines = [
        "use rspigot_protocol::Protocol;",
        "",
        f"pub const REFERENCE: Protocol = Protocol::{reference};",
        "",
        f"pub(crate) const ENTRY_COUNTS: [i32; {len(registries)}] = [{counts}];",
        "",
        f"pub(crate) const BLOCK_STATE_COUNT: u32 = {state_count};",
        "",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]",
        "pub enum StaticRegistry {",
        *[f"{variant}," for variant in variants],
        "}",
        "",
        "impl StaticRegistry {",
        "pub const ALL: &'static [StaticRegistry] = &[",
        *[f"StaticRegistry::{variant}," for variant in variants],
        "];",
        "",
        "pub fn from_name(name: &str) -> Option<StaticRegistry> {",
        "match name {",
        *[
            f"{json.dumps(registry)} => Some(StaticRegistry::{variant}),"
            for registry, variant in zip(registries, variants)
        ],
        "_ => None,",
        "}",
        "}",
        "",
        "pub fn name(self) -> &'static str {",
        "match self {",
        *[
            f"StaticRegistry::{variant} => {json.dumps(registry)},"
            for registry, variant in zip(registries, variants)
        ],
        "}",
        "}",
        "}",
    ]
    return "\n".join(lines) + "\n"


def emit_ranges(name, ranges):
    items = ", ".join(f"Range::new({start}, {length}, {offset})" for start, length, offset in ranges)
    return [f"const {name}: &[Range] = &[{items}];", ""]


def emit_protocol_tables(variant, registries, maps, block_states, state_count):
    lines = emit_ranges(f"{variant}_BLOCK_STATES", block_states)
    slots = []
    for registry in registries:
        if registry not in maps:
            slots.append("None")
            continue
        prefix = f"{variant}_{screaming_case(registry)}"
        to_client, to_reference = maps[registry]
        lines += emit_ranges(f"{prefix}_TO_CLIENT", to_client)
        lines += emit_ranges(f"{prefix}_TO_REFERENCE", to_reference)
        slots.append(
            f"Some(RegistryTables {{ to_client: {prefix}_TO_CLIENT, to_reference: {prefix}_TO_REFERENCE }})"
        )
    lines += [
        f"static {variant}: Tables = Tables {{",
        "registries: [%s]," % ", ".join(slots),
        f"block_states: {variant}_BLOCK_STATES,",
        f"block_state_count: {state_count},",
        "};",
        "",
    ]
    return lines


def emit_tables(protocols, reference, body, beds):
    used = "\n".join(body)
    names = [name for name in ("Range", "RegistryTables") if re.search(rf"\b{name}\b", used)] + ["Tables"]
    lines = [
        "use crate::table::{%s};" % ", ".join(names),
        "use rspigot_protocol::Protocol;",
        "",
        *body,
        "pub(crate) fn tables(protocol: Protocol) -> Option<&'static Tables> {",
        "match protocol {",
    ]
    for protocol in protocols:
        variant = protocol["variant"]
        image = "None" if variant == reference else f"Some(&{variant})"
        lines.append(f"Protocol::{variant} => {image},")
    lines += ["}", "}", "", "pub(crate) fn bed_block_entity_type(protocol: Protocol) -> Option<i32> {", "match protocol {"]
    for protocol in protocols:
        variant = protocol["variant"]
        number = beds[variant]
        lines.append(f"Protocol::{variant} => {'None' if number is None else f'Some({number})'},")
    lines += ["}", "}"]
    return "\n".join(lines) + "\n"


def vanilla_names(variant, synced, folder):
    if folder not in synced:
        fail(f"{variant}: the folder {folder} is absent from the synced report")
    names = synced[folder]
    for name in names:
        if not ENTRY_NAME.fullmatch(name):
            fail(f"{variant}: unexpected entry name {name!r} in {folder}")
    return names


def emit_synced_entries(field, lists):
    items = ", ".join(
        "SyncedEntries { registry: %s, entries: &[%s] }"
        % (json.dumps(registry), ", ".join(json.dumps(name) for name in names))
        for registry, names in lists
    )
    return f"{field}: &[{items}],"


def namespaced(name):
    return name if ":" in name else "minecraft:" + name


def tag_value(value):
    if isinstance(value, str):
        return value, True
    return value["id"], value.get("required", True)


def flatten_tag(variant, registry, tags, name, available, static):
    found = {}

    def visit(tag, stack):
        if tag in stack:
            fail(f"{variant}: {registry} tag {tag} is part of a cycle")
        for value in tags[tag]:
            written, required = tag_value(value)
            entry = namespaced(written.removeprefix("#"))
            if not ENTRY_NAME.fullmatch(entry):
                fail(f"{variant}: unexpected entry name {entry!r} in {registry} tag {tag}")
            if written.startswith("#"):
                if entry in tags:
                    visit(entry, stack | {tag})
                elif required:
                    fail(f"{variant}: {registry} tag {tag} names the unknown tag {entry}")
            elif entry in available or (required and not static):
                found[entry] = None
            elif required:
                fail(f"{variant}: {registry} tag {tag} names the unknown entry {entry}")

    visit(name, frozenset())
    return list(found)


def registry_tags(variant, tags, folder, folders):
    nested = [other + "/" for other in folders if other.startswith(folder + "/")]
    own = {}
    for name, values in tags.get(folder, {}).items():
        if not ENTRY_NAME.fullmatch(name):
            fail(f"{variant}: unexpected tag name {name!r} in {folder}")
        path = f"{folder}/{name.split(':', 1)[1]}"
        if not any(path.startswith(prefix) for prefix in nested):
            own[name] = values
    return own


def received_registries(variant, report, synced_folders, absent=()):
    registries = {}
    for registry, ids in registry_entries(variant, report["registries"]).items():
        registries[registry.split(":", 1)[1]] = (registry, ids, True)
    for folder, registry in synced_folders.items():
        if folder not in absent:
            registries[folder] = (registry, set(vanilla_names(variant, report["synced"], folder)), False)
    for folder in absent:
        registries.pop(folder, None)
    return registries


def absent_folders(protocol):
    return {registry.split(":", 1)[1] for registry in protocol.get("absent_synced_registries", [])}


def check_absent_registries(variant, protocol, client, synced_registries):
    declared = protocol.get("absent_synced_registries", [])
    known = {registry["id"]: registry["folder"] for registry in synced_registries}
    for registry in declared:
        if registry not in known:
            fail(f"{variant}: {registry} is declared absent but is not a synchronized registry")
        if known[registry] in client:
            fail(f"{variant}: {registry} is declared absent but the client has it")


def direct_sounds(value, sounds):
    if isinstance(value, dict):
        return {key: direct_sounds(item, sounds) for key, item in value.items()}
    if isinstance(value, list):
        return [direct_sounds(item, sounds) for item in value]
    if isinstance(value, str) and value in sounds:
        return {"sound_id": value}
    return value


def entry_data(datapack, folder, name, attributes, missing_sounds):
    path = datapack / folder / f"{name.split(':', 1)[1]}.json"
    content = load_json(path)
    if folder == BIOME_FOLDER:
        content = {key: value for key, value in content.items() if key not in BIOME_GENERATION_KEYS}
    if "attributes" in content:
        content["attributes"] = {
            key: value for key, value in content["attributes"].items() if key in attributes
        }
    return json.dumps(direct_sounds(content, missing_sounds), sort_keys=True, separators=(",", ":"))


def emit_gaps(variant, skipped, data):
    registries = ", ".join(json.dumps(registry) for registry in skipped)
    entries = ", ".join(
        "SyncedData { registry: %s, entry: %s, json: %s }" % (json.dumps(registry), json.dumps(name), json.dumps(text))
        for registry, name, text in data
    )
    return [
        f"static {variant}_GAPS: RegistryGaps = RegistryGaps {{",
        f"skipped_registries: &[{registries}],",
        f"entries_with_data: &[{entries}],",
        "};",
        "",
    ]


def extra_tags(protocol, reference, reports, synced_registries):
    variant = protocol["variant"]
    synced_folders = {registry["folder"]: registry["id"] for registry in synced_registries}
    known = received_registries(reference, reports[reference], synced_folders)
    for registry in protocol.get("synced_registries", []):
        synced_folders[registry.split(":", 1)[1]] = registry
    absent = absent_folders(protocol)
    received = received_registries(variant, reports[variant], synced_folders, absent)
    result = []
    for folder, (registry, available, static) in sorted(received.items(), key=lambda item: item[1][0]):
        client = registry_tags(variant, reports[variant]["tags"], folder, received)
        sent = registry_tags(reference, reports[reference]["tags"], folder, known) if folder in known else {}
        added = []
        for name in sorted(set(client) - set(sent)):
            names = flatten_tag(variant, registry, client, name, available, static)
            added.append((name, [available[entry] for entry in names] if static else names, static))
        if added:
            result.append((registry, added))
    return result


def emit_tag_entries(entries, static):
    if static:
        return "TagEntries::Ids(&[%s])" % ", ".join(str(number) for number in entries)
    return "TagEntries::Names(&[%s])" % ", ".join(json.dumps(name) for name in entries)


def emit_extra_tags(registries):
    items = ", ".join(
        "ExtraTags { registry: %s, tags: &[%s] }"
        % (
            json.dumps(registry),
            ", ".join(
                "ExtraTag { name: %s, entries: %s }" % (json.dumps(name), emit_tag_entries(entries, static))
                for name, entries, static in tags
            ),
        )
        for registry, tags in registries
    )
    return f"extra_tags: &[{items}],"


def render_plan(protocols, reference, reports, synced_registries, datapack=None):
    reference_synced = next(reports[p["variant"]]["synced"] for p in protocols if p["variant"] == reference)
    reference_report = reports[reference]["registries"]
    reference_sounds = reference_report.get("registries", reference_report).get(SOUND_REGISTRY, {}).get("entries", {})
    for registry in synced_registries:
        if registry["folder"] not in reference_synced:
            fail(f"{reference}: the folder {registry['folder']} is absent from the synced report")
    body = []
    gap_arms = []
    for protocol in protocols:
        variant = protocol["variant"]
        client = reports[variant]["synced"]
        skipped = []
        data = []
        extra_registries = []
        extra_entries = []
        tags = []
        if variant != reference:
            for registry in protocol.get("synced_registries", []):
                folder = registry.split(":", 1)[1]
                if folder not in client:
                    fail(f"{variant}: the synchronized registry {registry} is absent from the synced report")
                extra_registries.append((registry, sorted(vanilla_names(variant, client, folder))))
            check_absent_registries(variant, protocol, client, synced_registries)
            skipped = protocol.get("absent_synced_registries", [])
            for registry in synced_registries:
                folder = registry["folder"]
                if registry["id"] in skipped:
                    continue
                missing = set(reference_synced[folder]) - set(vanilla_names(variant, client, folder))
                if datapack is not None and missing:
                    client_entries = reports[variant]["registries"].get("registries", reports[variant]["registries"])
                    attributes = client_entries[ATTRIBUTE_REGISTRY]["entries"]
                    sounds = set(reference_sounds) - set(client_entries.get(SOUND_REGISTRY, {}).get("entries", {}))
                    for name in sorted(missing):
                        data.append((registry["id"], name, entry_data(datapack, folder, name, attributes, sounds)))
                added = set(vanilla_names(variant, client, folder)) - set(reference_synced[folder])
                if added:
                    extra_entries.append((registry["id"], sorted(added)))
            tags = extra_tags(protocol, reference, reports, synced_registries)
        versions = ", ".join(json.dumps(version) for version in protocol["game_versions"])
        if skipped or data:
            body += emit_gaps(variant, skipped, data)
            gap_arms.append(f"Protocol::{variant} => &{variant}_GAPS,")
        body += [
            f"static {variant}: ConfigPlan = ConfigPlan {{",
            f"core_pack_versions: &[{versions}],",
            emit_synced_entries("extra_registries", extra_registries),
            emit_synced_entries("extra_entries", extra_entries),
            emit_extra_tags(tags),
            "};",
            "",
        ]
    text = "\n".join(body)
    markers = {
        "ExtraTag": "ExtraTag {",
        "ExtraTags": "ExtraTags {",
        "SyncedEntries": "SyncedEntries {",
        "TagEntries": "TagEntries::",
        "SyncedData": "SyncedData {",
    }
    used = ["ConfigPlan", "RegistryGaps"] + [name for name, marker in markers.items() if marker in text]
    fallback = ["_ => &NO_GAPS,"] if len(gap_arms) < len(protocols) else []
    gaps = [
        "static NO_GAPS: RegistryGaps = RegistryGaps {",
        "skipped_registries: &[],",
        "entries_with_data: &[],",
        "};",
        "",
    ]
    lines = [
        "use crate::plan::{%s};" % ", ".join(used),
        "use rspigot_protocol::Protocol;",
        "",
        *(gaps if fallback else []),
        *body,
        "pub(crate) fn gaps(protocol: Protocol) -> &'static RegistryGaps {",
        "match protocol {",
        *gap_arms,
        *fallback,
        "}",
        "}",
        "",
        "pub(crate) fn plan(protocol: Protocol) -> &'static ConfigPlan {",
        "match protocol {",
        *[f"Protocol::{p['variant']} => &{p['variant']}," for p in protocols],
        "}",
        "}",
    ]
    return rustfmt("\n".join(lines) + "\n")


def type_layouts(variant, accessors):
    layouts = {}
    for name, fields in accessors["types"].items():
        if not ENTRY_NAME.fullmatch(name):
            fail(f"{variant}: unexpected entity type name {name!r}")
        keys = {(owner, field): (index, serializer) for index, (owner, field, serializer) in enumerate(fields)}
        if len(keys) != len(fields):
            fail(f"{variant}: {name} has one field twice")
        layouts[name] = keys
    return layouts


def owned_as(layout, owners):
    return {(owners.get(owner, owner), field): value for (owner, field), value in layout.items()}


def reference_owners(variant, renames, reference_layouts, client_layouts):
    known = {owner for layout in reference_layouts.values() for owner, _ in layout}
    present = {owner for layout in client_layouts.values() for owner, _ in layout}
    for owner, client_owner in renames.items():
        if owner not in known or client_owner not in present:
            fail(f"{variant}: accessor_owner_renames of {owner} to {client_owner} matches no field")
    return {client_owner: owner for owner, client_owner in renames.items()}


def client_indexes(variant, name, reference_fields, client_fields):
    indexes = []
    for key, (_, serializer) in reference_fields.items():
        if key not in client_fields:
            indexes.append("None")
            continue
        index, client_serializer = client_fields[key]
        if client_serializer != serializer:
            field = ".".join(key)
            fail(f"{variant}: {name} field {field} changes serializer from {serializer} to {client_serializer}")
        if index > MAX_FIELD_INDEX:
            fail(f"{variant}: {name} has more fields than an index can name")
        indexes.append(f"Some({index})")
    return indexes


def render_metadata(protocols, reference, reports, substitutes=None):
    numbers = registry_entries(reference, reports[reference]["registries"]).get(ENTITY_REGISTRY, {})
    reference_layouts = type_layouts(reference, reports[reference]["accessors"])
    unknown = sorted(set(reference_layouts) - set(numbers))
    if unknown:
        fail(f"{reference}: {unknown[0]} is not in {ENTITY_REGISTRY}")
    body = []
    arms = []
    absent_arms = []
    rules = (substitutes or {}).get("protocols", {})
    for protocol in protocols:
        variant = protocol["variant"]
        if variant == reference:
            arms.append(f"Protocol::{variant} => &[],")
            absent_arms.append(f"Protocol::{variant} => &[],")
            continue
        client_layouts = type_layouts(variant, reports[variant]["accessors"])
        renames = rules.get(variant, {}).get("accessor_owner_renames", {})
        owners = reference_owners(variant, renames, reference_layouts, client_layouts)
        client_layouts = {name: owned_as(layout, owners) for name, layout in client_layouts.items()}
        rows = []
        absent = []
        substituted = rules.get(variant, {}).get("substitutes", {}).get(ENTITY_REGISTRY, {})
        for name in sorted(reference_layouts, key=numbers.get):
            client_name = name if name in client_layouts else substituted.get(name)
            if client_name not in client_layouts:
                absent.append(str(numbers[name]))
                continue
            indexes = client_indexes(variant, name, reference_layouts[name], client_layouts[client_name])
            if list(client_layouts[client_name]) != list(reference_layouts[name]):
                rows.append(
                    "TypeLayout { entity_type: %d, indexes: &[%s] }" % (numbers[name], ", ".join(indexes))
                )
        body += [f"static {variant}: &[TypeLayout] = &[{', '.join(rows)}];", ""]
        body += [f"static {variant}_ABSENT: &[i32] = &[{', '.join(absent)}];", ""]
        arms.append(f"Protocol::{variant} => {variant},")
        absent_arms.append(f"Protocol::{variant} => {variant}_ABSENT,")
    lines = [
        "use crate::metadata::TypeLayout;",
        "use rspigot_protocol::Protocol;",
        "",
        *body,
        "pub(crate) fn metadata(protocol: Protocol) -> &'static [TypeLayout] {",
        "match protocol {",
        *arms,
        "}",
        "}",
        "",
        "pub(crate) fn absent(protocol: Protocol) -> &'static [i32] {",
        "match protocol {",
        *absent_arms,
        "}",
        "}",
    ]
    return rustfmt("\n".join(lines) + "\n")


def emit_module():
    lines = [
        "mod metadata;",
        "mod plan;",
        "mod registries;",
        "mod tables;",
        "",
        "pub(crate) use metadata::{absent, metadata};",
        "pub(crate) use plan::{gaps, plan};",
        "pub(crate) use registries::{BLOCK_STATE_COUNT, ENTRY_COUNTS};",
        "pub use registries::{REFERENCE, StaticRegistry};",
        "pub(crate) use tables::{bed_block_entity_type, tables};",
    ]
    return "\n".join(lines) + "\n"


def rustfmt(text):
    try:
        result = subprocess.run(
            ["rustfmt", "--edition", "2024", "--emit", "stdout", "--quiet"],
            input=text,
            capture_output=True,
            text=True,
            cwd=REPO,
        )
    except FileNotFoundError:
        fail("rustfmt is not on the PATH")
    if result.returncode != 0:
        fail(f"rustfmt rejected the output: {result.stderr}")
    return result.stdout


def render(protocols, reference, reports, substitutes):
    variants = [protocol["variant"] for protocol in protocols]
    if reference not in variants:
        fail(f"the reference {reference} names no protocol of the list")
    entries = {
        variant: registry_entries(variant, reports[variant]["registries"]) for variant in variants
    }
    counts = {variant: state_ids(variant, reports[variant]["blocks"]) for variant in variants}
    registries = sorted(entries[reference])
    policy_table(substitutes["policies"], registries)
    rules = substitutes["protocols"]
    for variant in rules:
        if variant not in variants or variant == reference:
            fail(f"the substitutes list {variant}, which is not a protocol beside the reference")
    body = []
    for variant in variants:
        if variant == reference:
            continue
        own = rules.get(variant, {})
        own_policies = policy_table({**substitutes["policies"], **own.get("policies", {})}, registries)
        check_rules(variant, own, own_policies, entries[reference], entries[variant])
        block_states = block_state_map(
            variant,
            reports[reference]["blocks"],
            reports[variant]["blocks"],
            own.get("renames", {}).get(BLOCK_REGISTRY, {}),
            own.get("substitutes", {}).get(BLOCK_REGISTRY, {}),
            own.get("state_remaps", {}),
        )
        maps = {
            registry: registry_maps(
                variant,
                registry,
                own_policies[registry],
                own,
                entries[reference][registry],
                entries[variant].get(registry, {}),
            )
            for registry in registries
            if own_policies[registry] not in NO_TABLE_POLICIES
        }
        body += emit_protocol_tables(variant, registries, maps, block_states, counts[variant])
    files = {
        "mod.rs": emit_module(),
        "registries.rs": emit_registries(reference, registries, entries[reference], counts[reference]),
        "tables.rs": emit_tables(
            protocols,
            reference,
            body,
            {variant: entries[variant].get(BLOCK_ENTITY_REGISTRY, {}).get(BED_BLOCK_ENTITY) for variant in variants},
        ),
    }
    return {name: rustfmt(text) for name, text in files.items()}


def load_json(path):
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except OSError:
        fail(f"cannot read {path}")
    except ValueError as error:
        fail(f"invalid JSON in {path}: {error}")


def load_protocols(path):
    document = load_json(path)
    if not isinstance(document, dict) or not isinstance(document.get("protocols"), list):
        fail(f'{path} has no "protocols" list')
    if not isinstance(document.get("reference"), str):
        fail(f'{path} has no "reference" name')
    protocols = document["protocols"]
    for protocol in protocols:
        if not isinstance(protocol, dict) or not all(
            isinstance(protocol.get(field), str) for field in ("variant", "reports")
        ):
            fail(f'{path}: a protocol lacks "variant" or "reports"')
        if not VARIANT.fullmatch(protocol["variant"]):
            fail(f'{path}: "variant" must look like V26_3')
        for key in ("synced_registries", "absent_synced_registries"):
            listed = protocol.get(key, [])
            if not isinstance(listed, list) or not all(
                isinstance(name, str) and REGISTRY_NAME.fullmatch(name) for name in listed
            ):
                fail(f'{path}: "{key}" must be a list of registry names')
    if len({protocol["variant"] for protocol in protocols}) != len(protocols):
        fail(f"{path}: duplicate variant")
    return protocols, document["reference"]


def on_disk(folder):
    try:
        return {path.name: path.read_bytes() if path.is_file() else None for path in folder.iterdir()}
    except FileNotFoundError:
        return {}
    except OSError:
        fail(f"cannot read {folder}")


def main(arguments=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("--protocols", type=Path, default=DEFAULT_PROTOCOLS)
    parser.add_argument("--substitutes", type=Path, default=DEFAULT_SUBSTITUTES)
    parser.add_argument("--synced-registries", type=Path, default=DEFAULT_SYNCED_REGISTRIES)
    parser.add_argument("--re-root", type=Path, default=DEFAULT_RE_ROOT)
    parser.add_argument("--datapack", type=Path)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(arguments)
    protocols, reference = load_protocols(args.protocols)
    substitutes = load_json(args.substitutes)
    synced_registries = load_json(args.synced_registries)
    reports = {
        protocol["variant"]: {
            name: load_json(args.re_root / protocol["reports"] / f"{name}.json")
            for name in ("registries", "blocks", "synced", "accessors", "tags")
        }
        for protocol in protocols
    }
    try:
        files = render(protocols, reference, reports, substitutes)
        datapack = args.datapack or args.re_root / "server" / "data" / "minecraft"
        files["plan.rs"] = render_plan(protocols, reference, reports, synced_registries, datapack)
        files["metadata.rs"] = render_metadata(protocols, reference, reports, substitutes)
    except (AttributeError, IndexError, KeyError, StopIteration, TypeError, ValueError) as error:
        fail(f"malformed input: {type(error).__name__} {error}")
    encoded = {name: text.encode("utf-8") for name, text in files.items()}
    if args.check:
        if on_disk(args.out) != encoded:
            print(f"{args.out} is stale", file=sys.stderr)
            return 1
        return 0
    try:
        args.out.mkdir(parents=True, exist_ok=True)
        for name, content in encoded.items():
            (args.out / name).write_bytes(content)
    except OSError:
        fail(f"cannot write {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
