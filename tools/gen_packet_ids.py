import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
DEFAULT_PROTOCOLS = REPO / "tools" / "versions" / "protocols.json"
DEFAULT_RE_ROOT = REPO.parent / "re"
DEFAULT_OUT = REPO / "crates" / "rspigot-protocol" / "src" / "ids.rs"
STATES = ["handshake", "status", "login", "configuration", "play"]
DIRECTIONS = ["clientbound", "serverbound"]
FIELDS = {"variant": str, "number": int, "game_versions": list, "reports": str}
VARIANT = re.compile(r"V[0-9]+(_[0-9]+)*")
PACKET_NAME = re.compile(r"[a-z0-9_]+:[a-z_][a-z0-9_/]*")


def fail(message):
    print(message, file=sys.stderr)
    raise SystemExit(2)


def const_name(key):
    return key.split(":", 1)[1].replace("/", "_").upper()


def check_protocols(protocols):
    if not protocols:
        fail("no protocol listed")
    for index, protocol in enumerate(protocols):
        for field, kind in FIELDS.items():
            if not isinstance(protocol, dict) or type(protocol.get(field)) is not kind:
                fail(f'protocol {index}: "{field}" is missing or is not of type {kind.__name__}')
        if not VARIANT.fullmatch(protocol["variant"]):
            fail(f'protocol {index}: "variant" must look like V26_3')
        versions = protocol["game_versions"]
        if not versions or not all(isinstance(version, str) for version in versions):
            fail(f'protocol {index}: "game_versions" must be a list of names, not empty')
    for field in ("number", "variant"):
        values = [protocol[field] for protocol in protocols]
        if len(set(values)) != len(values):
            fail(f"duplicate {field} in the protocol list")
    numbers = [protocol["number"] for protocol in protocols]
    if numbers != sorted(numbers):
        fail("the protocol list must be sorted by number")


def check_report(variant, packets):
    if not isinstance(packets, dict):
        fail(f"{variant}: the packet report is not an object")
    for state, directions in packets.items():
        if state not in STATES:
            fail(f"{variant}: unknown state {state!r}")
        if not isinstance(directions, dict):
            fail(f"{variant}: {state} is not an object")
        for direction, entries in directions.items():
            if direction not in DIRECTIONS:
                fail(f"{variant}: unknown direction {direction!r} in {state}")
            if not isinstance(entries, dict):
                fail(f"{variant}: {state} {direction} is not an object")
            for key, entry in entries.items():
                if not PACKET_NAME.fullmatch(key):
                    fail(f"{variant}: unexpected packet name {key!r} in {state} {direction}")
                if not isinstance(entry, dict) or type(entry.get("protocol_id")) is not int:
                    fail(f"{variant}: {key} has no protocol_id in {state} {direction}")


def check_reports(protocols, reports):
    for protocol in protocols:
        check_report(protocol["variant"], reports[protocol["variant"]])
    first = protocols[0]["variant"]
    for protocol in protocols[1:]:
        variant = protocol["variant"]
        if reports[variant].get("handshake") != reports[first].get("handshake"):
            fail(f"the handshake table differs between {first} and {variant}")


def table(variant, packets, state, direction):
    entries = packets.get(state, {}).get(direction, {})
    keys = sorted(entries, key=lambda key: entries[key]["protocol_id"])
    if [entries[key]["protocol_id"] for key in keys] != list(range(len(keys))):
        fail(f"{variant}: the ids of {state} {direction} are not contiguous from 0")
    return keys


def collect(protocols, reports):
    kinds = []
    tables = []
    for state in STATES:
        for direction in DIRECTIONS:
            by_variant = {
                protocol["variant"]: table(protocol["variant"], reports[protocol["variant"]], state, direction)
                for protocol in protocols
            }
            index = {}
            for protocol in protocols:
                for key in by_variant[protocol["variant"]]:
                    if key not in index:
                        index[key] = len(kinds)
                        ids = [
                            by_variant[other["variant"]].index(key) if key in by_variant[other["variant"]] else None
                            for other in protocols
                        ]
                        kinds.append((state, direction, key, ids))
            for variant, keys in by_variant.items():
                if keys:
                    tables.append((variant, state, direction, [index[key] for key in keys]))
    return kinds, tables


def emit_protocol(protocols):
    variants = [protocol["variant"] for protocol in protocols]
    lines = [
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]",
        "pub enum Protocol {",
        *[f"{variant}," for variant in variants],
        "}",
        "",
        "impl Protocol {",
        "pub const ALL: &'static [Protocol] = &[%s];" % ", ".join(f"Protocol::{variant}" for variant in variants),
        "",
        "pub const fn number(self) -> i32 {",
        "match self {",
        *[f"Protocol::{protocol['variant']} => {protocol['number']}," for protocol in protocols],
        "}",
        "}",
        "",
        "pub fn from_number(number: i32) -> Option<Protocol> {",
        "match number {",
        *[f"{protocol['number']} => Some(Protocol::{protocol['variant']})," for protocol in protocols],
        "_ => None,",
        "}",
        "}",
        "",
        "pub const fn game_versions(self) -> &'static [&'static str] {",
        "match self {",
    ]
    for protocol in protocols:
        versions = ", ".join(json.dumps(version) for version in protocol["game_versions"])
        lines.append(f"Protocol::{protocol['variant']} => &[{versions}],")
    lines += ["}", "}", "}", ""]
    return lines


def emit_types(protocol_count, kinds, tables):
    lines = []
    for name, variants in (("State", [state.capitalize() for state in STATES]), ("Direction", ["Clientbound", "Serverbound"])):
        lines += [
            "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]",
            f"pub enum {name} {{",
            *[f"{variant}," for variant in variants],
            "}",
            "",
        ]
    lines += [
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]",
        "pub struct PacketKind(u16);",
        "",
        "impl PacketKind {",
        "pub const fn id(self, protocol: Protocol) -> Option<i32> {",
        "KINDS[self.0 as usize].ids[protocol as usize]",
        "}",
        "",
        "pub fn from_id(protocol: Protocol, state: State, direction: Direction, id: i32) -> Option<PacketKind> {",
        "let table: &[PacketKind] = match (protocol, state, direction) {",
    ]
    for variant, state, direction, members in tables:
        items = ", ".join(f"PacketKind({member})" for member in members)
        lines.append(
            f"(Protocol::{variant}, State::{state.capitalize()}, Direction::{direction.capitalize()}) => &[{items}],"
        )
    lines += [
        "_ => &[],",
        "};",
        "usize::try_from(id).ok().and_then(|index| table.get(index).copied())",
        "}",
        "",
        "pub fn name(self) -> &'static str {",
        "KINDS[self.0 as usize].name",
        "}",
        "",
        "pub fn state(self) -> State {",
        "KINDS[self.0 as usize].state",
        "}",
        "",
        "pub fn direction(self) -> Direction {",
        "KINDS[self.0 as usize].direction",
        "}",
        "}",
        "",
        "struct KindInfo {",
        "name: &'static str,",
        "state: State,",
        "direction: Direction,",
        f"ids: [Option<i32>; {protocol_count}],",
        "}",
        "",
        f"static KINDS: [KindInfo; {len(kinds)}] = [",
    ]
    for state, direction, key, ids in kinds:
        values = ", ".join("None" if value is None else f"Some({value})" for value in ids)
        lines += [
            "KindInfo {",
            f"name: {json.dumps(key)},",
            f"state: State::{state.capitalize()},",
            f"direction: Direction::{direction.capitalize()},",
            f"ids: [{values}],",
            "},",
        ]
    lines += ["];", ""]
    return lines


def emit_modules(kinds):
    lines = []
    for state in STATES:
        lines.append(f"pub mod {state} {{")
        for direction in DIRECTIONS:
            members = [
                (index, key)
                for index, (kind_state, kind_direction, key, _) in enumerate(kinds)
                if (kind_state, kind_direction) == (state, direction)
            ]
            if not members:
                continue
            lines += [f"pub mod {direction} {{", "use super::super::PacketKind;", ""]
            lines += [f"pub const {const_name(key)}: PacketKind = PacketKind({index});" for index, key in members]
            lines.append("}")
        lines += ["}", ""]
    return lines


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


def render(protocols, reports):
    kinds, tables = collect(protocols, reports)
    lines = emit_protocol(protocols) + emit_types(len(protocols), kinds, tables) + emit_modules(kinds)
    return rustfmt("\n".join(lines))


def load_json(path):
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except OSError:
        fail(f"cannot read {path}")
    except ValueError as error:
        fail(f"invalid JSON in {path}: {error}")


def load_protocols(path):
    document = load_json(path)
    protocols = document.get("protocols") if isinstance(document, dict) else None
    if not isinstance(protocols, list):
        fail(f'{path} has no "protocols" list')
    return protocols


def existing(path):
    try:
        return path.read_bytes()
    except FileNotFoundError:
        return None
    except OSError:
        fail(f"cannot read {path}")


def main(arguments=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("--protocols", type=Path, default=DEFAULT_PROTOCOLS)
    parser.add_argument("--re-root", type=Path, default=DEFAULT_RE_ROOT)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(arguments)
    protocols = load_protocols(args.protocols)
    check_protocols(protocols)
    reports = {
        protocol["variant"]: load_json(args.re_root / protocol["reports"] / "packets.json") for protocol in protocols
    }
    check_reports(protocols, reports)
    text = render(protocols, reports)
    if args.check:
        if existing(args.out) != text.encode("utf-8"):
            print(f"{args.out} is stale", file=sys.stderr)
            return 1
        return 0
    try:
        args.out.write_text(text, encoding="utf-8")
    except OSError:
        fail(f"cannot write {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
