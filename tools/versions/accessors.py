#!/usr/bin/env python3
import argparse
import importlib.util
import json
import re
import subprocess
import sys
import zipfile
import zlib
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DEFAULT_RE_ROOT = REPO.parent / "re"
VERSION = re.compile(r"[0-9A-Za-z][0-9A-Za-z._-]*")
CLASS_PATH = re.compile(r"[\w$]+(/[\w$]+)*")
BATCH = 200
GAME_PREFIX = "net/minecraft/"
ENTITY_TYPE = GAME_PREFIX + "world/entity/EntityType"
ENTITY_TYPES = GAME_PREFIX + "world/entity/EntityTypes"
ENTITY_TYPE_IDS = GAME_PREFIX + "world/entity/EntityTypeIds"
PLAYER = GAME_PREFIX + "world/entity/player/Player"
DECLARATION = re.compile(
    r"^(?:public |protected |private |static |final |abstract |sealed |non-sealed |strictfp )*"
    r"(?:class|interface|enum|record) ([\w.$]+)(?:<.*?>)?(?: extends ([\w.$]+))?"
)


def fail(message, code=2):
    print(message, file=sys.stderr)
    raise SystemExit(code)


def fetch_tool():
    spec = importlib.util.spec_from_file_location("fetch", Path(__file__).resolve().parent / "fetch.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def parse_listing(text):
    classes = {}
    current = None
    for line in text.splitlines():
        if line.startswith(("Compiled from", "Classfile ")):
            current = None
            continue
        found = DECLARATION.match(line)
        if found:
            current = found.group(1).replace(".", "/")
            parent = (found.group(2) or "java.lang.Object").replace(".", "/")
            classes[current] = {"super": parent, "lines": []}
            continue
        if current:
            classes[current]["lines"].append(line)
    return classes


def accessors_of(lines):
    found = []
    inside = False
    serializer = pending = None
    for line in lines:
        if line.startswith("  static {};"):
            inside = True
            continue
        if inside and re.match(r"^  \S", line):
            inside = False
        if not inside:
            continue
        match = re.search(r"// Field net/minecraft/network/syncher/EntityDataSerializers\.(\w+):", line)
        if match:
            serializer = match.group(1)
        if "SynchedEntityData.defineId:" in line:
            pending = serializer
        match = re.search(r"putstatic\s+#\d+\s+// Field (\w+):Lnet/minecraft/network/syncher/EntityDataAccessor;", line)
        if match and pending:
            found.append((match.group(1), pending))
            pending = None
    return found


def methods(lines):
    found = {}
    current = None
    for line in lines:
        match = re.match(r"^  (?:[\w.$<>\[\], ?]+ )?([\w$<>]+)\(.*\)(?: throws .*)?;$", line)
        if match:
            current = match.group(1)
            found.setdefault(current, [])
            continue
        if line.startswith("  static {};"):
            current = "<clinit>"
            found[current] = []
            continue
        if current:
            found[current].append(line)
    return found


def bootstrap(lines):
    table = {}
    index = None
    inside = False
    for line in lines:
        if line.startswith("BootstrapMethods:"):
            inside = True
            continue
        if not inside:
            continue
        match = re.match(r"^\s{2}(\d+): (.*)$", line)
        if match:
            index = int(match.group(1))
            table[index] = ""
        elif index is not None:
            table[index] += " " + line.strip()
    return table


def entity_type_keys(lines):
    keys = {}
    last = None
    for line in lines:
        match = re.search(r"// String (\w+)$", line)
        if match:
            last = match.group(1)
        match = re.search(r"putstatic\s+#\d+\s+// Field (\w+):Lnet/minecraft/resources/ResourceKey;", line)
        if match and last:
            keys[match.group(1)] = last
            last = None
    return keys


def entity_types(lines, holder, keys):
    boot = bootstrap(lines)
    body = methods(lines)

    def first_new(method, seen):
        if method in seen:
            return None
        seen.add(method)
        for line in body.get(method, []):
            match = re.search(r"new\s+#\d+\s+// class (net/minecraft/world/entity/[\w/$]+)", line)
            if match:
                return match.group(1)
            match = re.search(r"InvokeDynamic #(\d+):", line)
            if match:
                target = resolve(boot.get(int(match.group(1)), ""), seen)
                if target:
                    return target
            match = re.search(r"// Method (\w+):", line)
            if match and match.group(1) in body:
                target = first_new(match.group(1), seen)
                if target:
                    return target
        return None

    def resolve(text, seen):
        match = re.search(r"REF_newInvokeSpecial (net/minecraft/world/entity/[\w/$]+)\.\"<init>\"", text)
        if match:
            return match.group(1)
        match = re.search(r"REF_invokeStatic net/minecraft/world/entity/" + holder + r"\.([\w$]+):", text)
        if match:
            return first_new(match.group(1), seen)
        return None

    declared = {}
    for line in lines:
        match = re.match(r"^  public static final net\.minecraft\.world\.entity\.EntityType<([\w.$]+)(?:<.*>)?> (\w+);$", line)
        if match:
            declared[match.group(2)] = match.group(1).replace(".", "/")
    types = {}
    name = None
    target = None
    for line in body.get("<clinit>", []):
        match = re.search(r"// Field net/minecraft/world/entity/EntityTypeIds\.(\w+):", line)
        if match and name is None:
            name = keys.get(match.group(1), match.group(1).lower())
        match = re.search(r"// String (\w+)$", line)
        if match and name is None:
            name = match.group(1)
        match = re.search(r"InvokeDynamic #(\d+):create:", line)
        if match and target is None:
            target = resolve(boot.get(int(match.group(1)), ""), set())
        match = re.search(r"// Method (\w+):\(.*\)Lnet/minecraft/world/entity/EntityType\$EntityFactory;", line)
        if match and target is None:
            target = first_new(match.group(1), set())
        match = re.search(r"putstatic\s+#\d+\s+// Field (\w+):Lnet/minecraft/world/entity/EntityType;", line)
        if match:
            if name:
                types[name] = target or declared.get(match.group(1))
            name = None
            target = None
    return types


def layout(cls, classes):
    chain = []
    while cls in classes:
        chain.append(cls)
        cls = classes[cls][0]
    return [
        [owner.rsplit("/", 1)[-1], field, serializer]
        for owner in reversed(chain)
        for field, serializer in classes[owner][1]
    ]


def class_names(classpath):
    if classpath.is_dir():
        paths = (path.relative_to(classpath).as_posix() for path in classpath.rglob("*.class"))
        return {path.removesuffix(".class") for path in paths}
    with zipfile.ZipFile(classpath) as archive:
        return {name.removesuffix(".class") for name in archive.namelist() if name.endswith(".class")}


def disassemble(javap, classpath, classes, verbose=False):
    found = {}
    classes = sorted(classes)
    flags = ["-v", "-p", "-c"] if verbose else ["-p", "-c"]
    for start in range(0, len(classes), BATCH):
        batch = [name.replace("/", ".") for name in classes[start : start + BATCH]]
        result = subprocess.run(
            [str(javap), *flags, "-cp", str(classpath), *batch], capture_output=True, text=True
        )
        if result.returncode != 0:
            fail(f"javap failed on {classpath}: {result.stderr.strip()}", 1)
        found.update(parse_listing(result.stdout))
    return found


def read_types(javap, classpath):
    names = class_names(classpath)
    holder = ENTITY_TYPES if ENTITY_TYPES in names else ENTITY_TYPE
    if holder not in names:
        fail(f"{classpath} has no {ENTITY_TYPE}")
    keys = {}
    if ENTITY_TYPE_IDS in names:
        keys = entity_type_keys(disassemble(javap, classpath, [ENTITY_TYPE_IDS])[ENTITY_TYPE_IDS]["lines"])
    listing = disassemble(javap, classpath, [holder], verbose=True)[holder]["lines"]
    types = entity_types(listing, holder.rsplit("/", 1)[-1], keys)
    if not types.get("player"):
        types["player"] = PLAYER
    for name, cls in types.items():
        if cls not in names or not CLASS_PATH.fullmatch(cls):
            fail(f"{classpath}: no class found for the entity type {name}")
    classes = {}
    wanted = set(types.values())
    while wanted:
        for name, info in disassemble(javap, classpath, wanted).items():
            classes[name] = (info["super"], accessors_of(info["lines"]))
        parents = {parent for parent, _ in classes.values() if parent.startswith(GAME_PREFIX)}
        wanted = (parents & names) - set(classes)
    return {f"minecraft:{name}": layout(cls, classes) for name, cls in types.items()}


def write_report(target, content):
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(content, indent=1, sort_keys=True) + "\n", encoding="utf-8")


def main(arguments=None):
    parser = argparse.ArgumentParser()
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("version", nargs="?")
    source.add_argument("--reference", action="store_true")
    parser.add_argument("--re-root", type=Path, default=DEFAULT_RE_ROOT)
    parser.add_argument("--java")
    args = parser.parse_args(arguments)
    if args.version is not None and not VERSION.fullmatch(args.version):
        fail(f"unexpected version name {args.version!r}")
    javap = Path(fetch_tool().find_java(args.java)).parent / "javap"
    try:
        if args.reference:
            classpath = args.re_root / "server"
            base = args.re_root / "datagen"
        else:
            base = args.re_root / "versions" / args.version
            classpath = base / "run" / "versions" / args.version / f"server-{args.version}.jar"
        types = read_types(javap, classpath.resolve())
        write_report(base / "generated" / "reports" / "accessors.json", {"types": types})
    except (zipfile.BadZipFile, zlib.error) as error:
        fail(f"invalid jar: {error}")
    except OSError as error:
        fail(f"cannot read or write: {error}", 1)
    print(f"entity types: {len(types)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
