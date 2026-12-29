#!/usr/bin/env python3
import argparse
import difflib
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path
from typing import NamedTuple

REPO = Path(__file__).resolve().parents[2]
DEFAULT_RE_ROOT = REPO.parent / "re"
SYNCED_FILE = REPO / "crates" / "rspigot-data" / "src" / "generated" / "synced.rs"
SECTIONS = ("packets", "registries", "blocks", "commands", "synced", "classes", "entity-data")
JAR_SECTIONS = ("synced", "classes", "entity-data")
JAVAP_SECTIONS = ("classes", "entity-data")
REPORT_SECTIONS = ("packets", "registries", "blocks", "commands")
STATES = ["handshake", "status", "login", "configuration", "play"]
CODEC_MARKERS = (
    b"net/minecraft/network/codec/",
    b"network/FriendlyByteBuf",
    b"network/RegistryFriendlyByteBuf",
    b"network/syncher/EntityDataAccessor",
    b"io/netty/buffer/ByteBuf",
)
NETWORK_PACKAGE = "net/minecraft/network/"
ENTITY_PACKAGE = "net/minecraft/world/entity/"
ACCESSOR_DESCRIPTOR = "Lnet/minecraft/network/syncher/EntityDataAccessor;"
ACCESSOR_MARKER = b"network/syncher/EntityDataAccessor"
SERIALIZERS_CLASS = "net/minecraft/network/syncher/EntityDataSerializers"
JAVAP_BATCH = 150
CONSTANT_INDEX = re.compile(r"#\d+,?")
GENERATED_NUMBER = re.compile(r"(?<=[\w>])\$\d+")
INVOKE_DYNAMIC = re.compile(r"InvokeDynamic #(\d+):")
SKIPPED_ATTRIBUTES = (
    "LineNumberTable:",
    "LocalVariableTable:",
    "LocalVariableTypeTable:",
    "StackMapTable:",
    "MethodParameters:",
    "AnnotationDefault:",
    "Runtime",
)
CODE_SIZES = re.compile(r"^stack=\d+, locals=\d+, args_size=\d+$")
SWITCH_CASE = re.compile(r"^(-?\d+|default):\s*\d+$")
HANDLER = re.compile(r"^\d+\s+\d+\s+\d+\s+(any|Class \S+)$")
OFFSET = re.compile(r"^\d+: ")
JUMP = re.compile(r"\b(goto|goto_w|jsr|jsr_w|if\w*)\s+\d+")
WIDE_LOAD = re.compile(r"\bldc_w\b")
SERIALIZER_FIELD = re.compile(r"// Field (\w+):Lnet/minecraft/network/syncher/EntityDataSerializer;")


class Listing(NamedTuple):
    header: list
    members: dict


class Version(NamedTuple):
    folder: Path
    jar_path: Path | None
    jar: zipfile.ZipFile | None


def fail(message):
    print(message, file=sys.stderr)
    raise SystemExit(2)


def load_report(folder, name):
    path = folder / "generated" / "reports" / f"{name}.json"
    try:
        document = json.loads(path.read_text(encoding="utf-8"))
    except OSError:
        fail(f"cannot read {path}")
    except ValueError as error:
        fail(f"invalid JSON in {path}: {error}")
    if not isinstance(document, dict):
        fail(f"{path} is not a JSON object")
    return document


def changes(old, new):
    return sorted(set(new) - set(old)), sorted(set(old) - set(new)), sorted(set(old) & set(new))


def id_changes(old, new):
    added, removed, common = changes(old, new)
    moved = [key for key in common if old[key] != new[key]]
    return (
        sorted(added, key=lambda key: (new[key], key)),
        sorted(removed, key=lambda key: (old[key], key)),
        sorted(moved, key=lambda key: (old[key], key)),
    )


def id_lines(label, old, new):
    added, removed, moved = id_changes(old, new)
    if not (added or removed or moved):
        return []
    lines = [f"{label}: {len(old)} -> {len(new)}, added {len(added)}, removed {len(removed)}, renumbered {len(moved)}"]
    lines += [f"  + {key} = {new[key]}" for key in added]
    lines += [f"  - {key} (was {old[key]})" for key in removed]
    lines += [f"  ~ {key} {old[key]} -> {new[key]}" for key in moved]
    return lines


def ids(entries):
    return {key: entry["protocol_id"] for key, entry in entries.items()}


def diff_packets(old, new):
    lines = []
    states = STATES + sorted((set(old) | set(new)) - set(STATES))
    for state in states:
        for direction in sorted(set(old.get(state, {})) | set(new.get(state, {}))):
            before = ids(old.get(state, {}).get(direction, {}))
            after = ids(new.get(state, {}).get(direction, {}))
            lines += id_lines(f"{state} {direction}", before, after)
    return lines


def diff_registries(old, new):
    added, removed, common = changes(old, new)
    lines = [f"registries: {len(old)} -> {len(new)}"]
    lines += [f"+ registry {name} ({len(new[name]['entries'])} entries)" for name in added]
    lines += [f"- registry {name} ({len(old[name]['entries'])} entries)" for name in removed]
    for name in common:
        lines += id_lines(name, ids(old[name]["entries"]), ids(new[name]["entries"]))
    return lines


def state_count(report):
    return sum(len(block["states"]) for block in report.values())


def palette_bits(states):
    return max(states - 1, 0).bit_length()


def property_change(old, new):
    if list(old) != list(new):
        return f"properties {', '.join(old) or 'none'} -> {', '.join(new) or 'none'}"
    return "; ".join(
        f"values of {name}: {', '.join(old[name])} -> {', '.join(new[name])}" for name in old if old[name] != new[name]
    )


def diff_blocks(old, new):
    added, removed, common = changes(old, new)
    before, after = state_count(old), state_count(new)
    lines = [
        f"blocks: {len(old)} -> {len(new)}",
        f"states: {before} -> {after}",
        f"direct palette bits: {palette_bits(before)} -> {palette_bits(after)}",
    ]
    lines += [f"+ {name} ({len(new[name]['states'])} states)" for name in added]
    lines += [f"- {name} ({len(old[name]['states'])} states)" for name in removed]
    for name in common:
        properties = (old[name].get("properties", {}), new[name].get("properties", {}))
        counts = (len(old[name]["states"]), len(new[name]["states"]))
        if properties[0] == properties[1] and counts[0] == counts[1]:
            continue
        detail = property_change(*properties)
        lines.append(f"~ {name}: states {counts[0]} -> {counts[1]}" + (f", {detail}" if detail else ""))
    return lines


def parsers(node):
    found = set()
    if node.get("type") == "argument":
        found.add(node["parser"] if "parser" in node else node["argument"]["type"])
    for child in node.get("children", {}).values():
        found |= parsers(child)
    return found


def set_lines(title, noun, old, new):
    lines = [f"{title}: {len(old)} -> {len(new)}"]
    lines += [f"+ {noun} {name}" for name in sorted(set(new) - set(old))]
    lines += [f"- {noun} {name}" for name in sorted(set(old) - set(new))]
    return lines


def diff_commands(old, new):
    return set_lines("parsers", "parser", parsers(old), parsers(new)) + set_lines(
        "root commands", "command", set(old.get("children", {})), set(new.get("children", {}))
    )


REPORT_DIFFS = {
    "packets": diff_packets,
    "registries": diff_registries,
    "blocks": diff_blocks,
    "commands": diff_commands,
}


def synced_registries(path):
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        fail(f"cannot read {path}")
    found = re.findall(r'\bid: "([a-z0-9_.-]+:[a-z0-9_./-]+)"', text)
    if not found:
        fail(f"no synchronized registry found in {path}")
    return sorted(found)


def registry_entries(jar, registry):
    namespace, path = registry.split(":", 1)
    prefix = f"data/{namespace}/{path}/"
    return {
        f"{namespace}:{name[len(prefix):-len('.json')]}": jar.read(name)
        for name in jar.namelist()
        if name.startswith(prefix) and name.endswith(".json")
    }


def data_folders(jar):
    found = {}
    for name in jar.namelist():
        parts = name.split("/")
        if len(parts) > 3 and parts[0] == "data" and name.endswith(".json"):
            folder = f"{parts[1]}:{parts[2]}"
            found[folder] = found.get(folder, 0) + 1
    return found


def folder_lines(old, new):
    before, after = data_folders(old), data_folders(new)
    added, removed, _ = changes(before, after)
    lines = [f"data folders: {len(before)} -> {len(after)}"]
    lines += [f"+ data folder {name} ({after[name]} files)" for name in added]
    lines += [f"- data folder {name} ({before[name]} files)" for name in removed]
    return lines


def diff_synced(old, new, registries):
    lines = [f"synchronized registries: {len(registries)}"]
    for registry in registries:
        before, after = registry_entries(old, registry), registry_entries(new, registry)
        added, removed, common = changes(before, after)
        changed = [key for key in common if before[key] != after[key]]
        if not (added or removed or changed):
            continue
        lines.append(
            f"{registry}: {len(before)} -> {len(after)}, "
            f"added {len(added)}, removed {len(removed)}, changed {len(changed)}"
        )
        lines += [f"  + {key}" for key in added]
        lines += [f"  - {key}" for key in removed]
        lines += [f"  ~ {key}" for key in changed]
    return lines + folder_lines(old, new)


def class_names(jar):
    return {name[: -len(".class")] for name in jar.namelist() if name.endswith(".class")}


def anonymous_group(name):
    return GENERATED_NUMBER.sub("$N", name)


def is_anonymous(name):
    return re.search(r"\$\d", name) is not None


def codec_classes(jar):
    found = set()
    for name in class_names(jar):
        if not name.startswith("net/minecraft/") or name.endswith("package-info"):
            continue
        if name.startswith(NETWORK_PACKAGE):
            found.add(name)
            continue
        data = jar.read(f"{name}.class")
        if any(marker in data for marker in CODEC_MARKERS):
            found.add(name)
    return found


def run_javap(javap, jar_path, classes):
    command = [javap, "-J-Duser.language=en", "-J-Dstdout.encoding=UTF-8", "-v", "-p", "-c", "-cp", str(jar_path)]
    command += [name.replace("/", ".") for name in classes]
    try:
        result = subprocess.run(command, capture_output=True, encoding="utf-8", errors="replace", cwd=jar_path.parent)
    except OSError as error:
        fail(f"cannot run javap: {error}")
    if result.returncode != 0:
        first = (result.stderr.strip().splitlines() or ["no message"])[0]
        fail(f"javap failed on {jar_path}: {first}")
    return result.stdout


def split_classes(text):
    classes = {}
    current = None
    for line in text.splitlines():
        if line.startswith("Classfile "):
            current = line.split("!/")[-1].removesuffix(".class")
            classes[current] = []
        elif current is not None:
            classes[current].append(line)
    return classes


def renumber(text):
    code, separator, comment = text.partition("//")
    if comment.lstrip().startswith("String "):
        return GENERATED_NUMBER.sub("$N", code) + separator + comment
    return GENERATED_NUMBER.sub("$N", text)


def bootstrap_methods(lines):
    table = {}
    index = None
    inside = False
    for line in lines:
        if line.startswith("BootstrapMethods:"):
            inside = True
        elif inside:
            if line and not line.startswith(" "):
                break
            entry = re.match(r"^  (\d+): (.*)$", line)
            if entry:
                index = int(entry.group(1))
                table[index] = []
                line = entry.group(2)
            if index is not None and line.strip() != "Method arguments:":
                table[index].append(renumber(re.sub(r"^#\d+\s+", "", line.strip())))
    return {key: " | ".join(value) for key, value in table.items()}


def normalize_line(line, bootstrap):
    code, separator, comment = line.strip().partition("//")
    code = CONSTANT_INDEX.sub("", code).strip()
    if CODE_SIZES.match(code):
        return ""
    case = SWITCH_CASE.match(code)
    handler = HANDLER.match(code)
    if case:
        code = f"case {case.group(1)}: @"
    elif handler:
        code = f"catch {handler.group(1)}"
    else:
        code = OFFSET.sub("", code)
        code = JUMP.sub(r"\1 @", code)
        code = WIDE_LOAD.sub("ldc", code)
    comment = INVOKE_DYNAMIC.sub(
        lambda match: "InvokeDynamic {" + bootstrap.get(int(match.group(1)), "?") + "}:", comment
    )
    return renumber(" ".join(code.split()) + (" //" + comment if separator else ""))


def normalize_class(lines):
    bootstrap = bootstrap_methods(lines)
    header = []
    members = {}
    inside = False
    body = None
    skipped_indent = None
    for line in lines:
        stripped = line.strip()
        indent = len(line) - len(line.lstrip(" "))
        if line == "{":
            inside = True
        elif line == "}":
            inside = False
        elif not inside:
            if not members and indent == 0 and re.search(r"\b(class|interface|enum) ", line):
                header.append(renumber(stripped))
            elif not members and stripped.startswith("flags:"):
                header.append(stripped)
        elif not stripped:
            continue
        elif indent == 2:
            body = []
            skipped_indent = None
            members.setdefault(renumber(stripped), []).append(body)
        elif skipped_indent is not None and indent > skipped_indent:
            continue
        elif stripped.startswith(SKIPPED_ATTRIBUTES):
            skipped_indent = indent
        else:
            skipped_indent = None
            text = normalize_line(line, bootstrap)
            if text and body is not None:
                body.append("    " + text)
    return Listing(header, {key: sorted("\n".join(part) for part in bodies) for key, bodies in members.items()})


def parse_listing(text):
    return {name: normalize_class(lines) for name, lines in split_classes(text).items()}


def member_changes(old, new):
    added, removed, common = changes(old.members, new.members)
    return added, removed, [key for key in common if old.members[key] != new.members[key]]


def listings(disassemble, javap, version, classes):
    ordered = sorted(classes)
    found = {}
    for start in range(0, len(ordered), JAVAP_BATCH):
        found |= parse_listing(disassemble(javap, version.jar_path, ordered[start : start + JAVAP_BATCH]))
    missing = sorted(classes - set(found))
    if missing:
        fail(f"javap did not list {missing[0]} of {version.jar_path}")
    return found


def class_diff(old, new):
    lines = []
    parts = [("class declaration", old.header, new.header)]
    for key in sorted(set(old.members) | set(new.members)):
        parts.append((key, old.members.get(key), new.members.get(key)))
    for key, before, after in parts:
        if before == after:
            continue
        lines.append(f"=== {key}")
        lines += difflib.unified_diff(
            "\n".join(before or []).splitlines(), "\n".join(after or []).splitlines(), "old", "new", lineterm="", n=2
        )
    return "\n".join(lines) + "\n"


def write_diffs(out, diffs):
    try:
        out.mkdir(parents=True, exist_ok=True)
        for name, text in diffs.items():
            (out / f"{name.replace('/', '.')}.diff").write_text(text, encoding="utf-8")
    except OSError:
        fail(f"cannot write in {out}")


def anonymous_digests(classes):
    groups = {}
    for name, listing in classes.items():
        if is_anonymous(name):
            groups.setdefault(anonymous_group(name), []).append(repr((listing.header, sorted(listing.members.items()))))
    return {group: sorted(digests) for group, digests in groups.items()}


def diff_classes(old, new, disassemble, javap, out):
    wanted = codec_classes(old.jar) | codec_classes(new.jar)
    groups = {anonymous_group(name) for name in wanted if is_anonymous(name)}
    sides = []
    for version in (old, new):
        names = class_names(version.jar)
        selected = (wanted & names) | {name for name in names if is_anonymous(name) and anonymous_group(name) in groups}
        sides.append(listings(disassemble, javap, version, selected))
    before, after = sides
    added, removed, common = changes(
        [name for name in before if not is_anonymous(name)], [name for name in after if not is_anonymous(name)]
    )
    changed = [name for name in common if before[name] != after[name]]
    old_groups, new_groups = anonymous_digests(before), anonymous_digests(after)
    anonymous = sorted(
        group for group in set(old_groups) | set(new_groups) if old_groups.get(group) != new_groups.get(group)
    )
    lines = [
        f"classes compared: {len(before)} -> {len(after)}",
        f"changed: {len(changed)}, added: {len(added)}, removed: {len(removed)}, "
        f"anonymous groups changed: {len(anonymous)}",
    ]
    lines += [f"+ {name}" for name in added]
    lines += [f"- {name}" for name in removed]
    for name in changed:
        lines.append(f"~ {name}")
        if before[name].header != after[name].header:
            lines.append("    declaration changed")
        for label, members in zip(("added", "removed", "changed"), member_changes(before[name], after[name])):
            lines += [f"    {label} {member}" for member in members]
    lines += [f"~ {group} ({len(old_groups.get(group, []))} -> {len(new_groups.get(group, []))})" for group in anonymous]
    if out is not None:
        write_diffs(out, {name: class_diff(before[name], after[name]) for name in changed})
    return lines


def accessor_fields(data):
    position = 8
    (count,) = struct.unpack_from(">H", data, position)
    position += 2
    pool = {}
    index = 1
    while index < count:
        tag = data[position]
        if tag == 1:
            (length,) = struct.unpack_from(">H", data, position + 1)
            pool[index] = data[position + 3 : position + 3 + length].decode("utf-8", "replace")
            position += 3 + length
        elif tag in (3, 4, 9, 10, 11, 12, 17, 18):
            position += 5
        elif tag in (5, 6):
            position += 9
            index += 1
        elif tag in (7, 8, 16, 19, 20):
            position += 3
        elif tag == 15:
            position += 4
        else:
            raise ValueError(f"unknown constant pool tag {tag}")
        index += 1
    position += 6
    (interfaces,) = struct.unpack_from(">H", data, position)
    position += 2 + 2 * interfaces
    (fields,) = struct.unpack_from(">H", data, position)
    position += 2
    found = []
    for _ in range(fields):
        _, name, descriptor, attributes = struct.unpack_from(">HHHH", data, position)
        position += 8
        for _ in range(attributes):
            (length,) = struct.unpack_from(">I", data, position + 2)
            position += 6 + length
        if pool.get(descriptor) == ACCESSOR_DESCRIPTOR:
            found.append(pool.get(name, "?"))
    return found


def accessor_classes(version):
    found = {}
    for name in class_names(version.jar):
        if not name.startswith("net/minecraft/"):
            continue
        data = version.jar.read(f"{name}.class")
        if ACCESSOR_MARKER not in data:
            continue
        try:
            fields = accessor_fields(data)
        except (ValueError, IndexError, struct.error) as error:
            fail(f"cannot read {name} of {version.folder / 'server.jar'}: {error}")
        if fields:
            found[name] = fields
    return found


def serializer_order(disassemble, javap, version):
    if SERIALIZERS_CLASS not in class_names(version.jar):
        fail(f"{version.folder / 'server.jar'} has no {SERIALIZERS_CLASS}")
    order = []
    field = None
    for line in split_classes(disassemble(javap, version.jar_path, [SERIALIZERS_CLASS])).get(SERIALIZERS_CLASS, []):
        found = SERIALIZER_FIELD.search(line)
        if found:
            field = found.group(1)
        elif "Method registerSerializer:" in line and field:
            order.append(field)
    if not order:
        fail(f"no serializer registration found in {version.folder / 'server.jar'}")
    return order


def diff_entity_data(old, new, disassemble, javap):
    before, after = accessor_classes(old), accessor_classes(new)
    old_names, new_names = class_names(old.jar), class_names(new.jar)
    lines = []
    for name in sorted(set(before) | set(after)):
        if name in old_names and name in new_names and before.get(name) != after.get(name):
            lines.append(f"~ {name}")
            lines.append(f"    old: {', '.join(before.get(name, [])) or 'none'}")
            lines.append(f"    new: {', '.join(after.get(name, [])) or 'none'}")
    for name in sorted(set(after) - old_names):
        if name.startswith(ENTITY_PACKAGE):
            lines.append(f"+ {name}: {', '.join(after[name])}")
    for name in sorted(set(before) - new_names):
        if name.startswith(ENTITY_PACKAGE):
            lines.append(f"- {name}: {', '.join(before[name])}")
    orders = [serializer_order(disassemble, javap, version) for version in (old, new)]
    if orders[0] != orders[1]:
        lines.append(f"serializer order old: {', '.join(orders[0])}")
        lines.append(f"serializer order new: {', '.join(orders[1])}")
    return lines


def open_jar(folder, work, label):
    path = folder / "server.jar"
    if not path.is_file():
        fail(f"missing jar: {path}")
    try:
        with zipfile.ZipFile(path) as outer:
            nested = sorted(
                name for name in outer.namelist() if name.startswith("META-INF/versions/") and name.endswith(".jar")
            )
            if nested:
                inner = work / f"{label}.jar"
                inner.write_bytes(outer.read(nested[0]))
                path = inner
        return path, zipfile.ZipFile(path)
    except (OSError, zipfile.BadZipFile, zlib.error) as error:
        fail(f"cannot read {folder / 'server.jar'}: {error}")


def find_javap(option):
    if option:
        candidate = option
    elif os.environ.get("JAVA_HOME"):
        candidate = str(Path(os.environ["JAVA_HOME"]) / "bin" / "javap")
    else:
        candidate = "javap"
    found = shutil.which(candidate)
    if found is None:
        fail(f"javap not found: {candidate}")
    return os.path.abspath(found)


def chosen_sections(option):
    if option is None:
        return list(SECTIONS)
    names = [name.strip() for name in option.split(",")]
    unknown = [name for name in names if name not in SECTIONS]
    if unknown:
        fail(f"unknown section {unknown[0]!r}, expected one of {', '.join(SECTIONS)}")
    return [name for name in SECTIONS if name in names]


def section_lines(section, old, new, options):
    if section in REPORT_SECTIONS:
        reports = [load_report(version.folder, section) for version in (old, new)]
        try:
            return REPORT_DIFFS[section](*reports)
        except (KeyError, TypeError, AttributeError):
            fail(f"unexpected shape of {section}.json in {old.folder} or {new.folder}")
    try:
        if section == "synced":
            return diff_synced(old.jar, new.jar, synced_registries(options["synced"]))
        if section == "classes":
            return diff_classes(old, new, options["disassemble"], options["javap"], options["out"])
        return diff_entity_data(old, new, options["disassemble"], options["javap"])
    except (zipfile.BadZipFile, zlib.error) as error:
        fail(f"cannot read server.jar of {old.folder} or {new.folder}: {error}")


def report(args, folders, sections, options):
    with tempfile.TemporaryDirectory() as work:
        versions = []
        for label, folder in zip(("from", "to"), folders):
            jar_path = jar = None
            if any(section in JAR_SECTIONS for section in sections):
                jar_path, jar = open_jar(folder, Path(work), label)
            versions.append(Version(folder, jar_path, jar))
        try:
            lines = [f"{args.old} -> {args.new}"]
            for section in sections:
                lines += ["", f"== {section}", *section_lines(section, *versions, options)]
            return "\n".join(lines) + "\n"
        finally:
            for version in versions:
                if version.jar is not None:
                    version.jar.close()


def main(arguments=None, disassemble=run_javap, synced_file=SYNCED_FILE):
    parser = argparse.ArgumentParser()
    parser.add_argument("old", metavar="from")
    parser.add_argument("new", metavar="to")
    parser.add_argument("--re-root", type=Path, default=DEFAULT_RE_ROOT)
    parser.add_argument("--from-dir", type=Path)
    parser.add_argument("--to-dir", type=Path)
    parser.add_argument("--javap")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--sections")
    args = parser.parse_args(arguments)
    sections = chosen_sections(args.sections)
    folders = [
        (override or args.re_root / "versions" / name).resolve()
        for override, name in ((args.from_dir, args.old), (args.to_dir, args.new))
    ]
    for folder in folders:
        if not folder.is_dir():
            fail(f"missing version folder: {folder}")
    javap = find_javap(args.javap) if any(section in JAVAP_SECTIONS for section in sections) else None
    options = {"disassemble": disassemble, "javap": javap, "synced": synced_file, "out": args.out}
    sys.stdout.write(report(args, folders, sections, options))
    return 0


if __name__ == "__main__":
    sys.exit(main())
