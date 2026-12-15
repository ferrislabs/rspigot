import argparse
import os
import re
import subprocess
import sys

DEFAULT_JAR = "/Users/baptiste.parmantier/Development/rspigot/re/server"
DEFAULT_JAVAP = "/opt/homebrew/opt/openjdk@25/bin/javap"
DEFAULT_OUT = os.path.normpath(
    os.path.join(
        os.path.dirname(os.path.abspath(__file__)),
        "..",
        "crates",
        "rspigot-data",
        "src",
        "generated",
        "block_sound_types.rs",
    )
)

BLOCKS = "net.minecraft.world.level.block.Blocks"
BLOCK_ITEM_IDS = "net.minecraft.references.BlockItemIds"
BLOCK_IDS = "net.minecraft.references.BlockIds"
SOUND_TYPE = "net.minecraft.world.level.block.SoundType"
SOUND_EVENTS = "net.minecraft.sounds.SoundEvents"
BLOCK_PACKAGE = "net/minecraft/world/level/block"
PROPERTIES = "BlockBehaviour$Properties"
DEFAULT_SOUND = "STONE"
COLORS = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
]
WEATHER_PREFIXES = ["", "exposed_", "weathered_", "oxidized_"]
STATE_OVERRIDE_CLASSES = {"DecoratedPotBlock"}


def javap(javap_path, jar, classes, verbose):
    args = [javap_path, "-p", "-c", "-constants"]
    if verbose:
        args.append("-v")
    args += ["-cp", jar] + classes
    result = subprocess.run(args, capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit("javap failed: " + result.stderr.strip())
    return result.stdout


def split_descriptor(desc):
    inner = desc[1 : desc.index(")")]
    count = 0
    i = 0
    while i < len(inner):
        while inner[i] == "[":
            i += 1
        if inner[i] == "L":
            i = inner.index(";", i)
        i += 1
        count += 1
    return count, desc[desc.index(")") + 1 :] == "V"


INSN = re.compile(r"^\s+(\d+): (\w+)\s*(.*)$")
SWITCH_CASE = re.compile(r"^\s+(\w+): (\d+)$")
DESC = re.compile(r"^\s+descriptor: (\(.*)$")
HEADER = re.compile(r"^  [a-zA-Z].*[ >](<?[\w$]+>?)\(.*\)(?: throws .*)?;$")


def parse_methods(text):
    methods = {}
    current = None
    name = None
    in_switch = False
    for line in text.splitlines():
        if line.startswith("BootstrapMethods:"):
            break
        if line == "  static {};":
            name = "<clinit>"
            current = None
            continue
        header = HEADER.match(line)
        if header and not line.startswith("   "):
            name = header.group(1)
            current = None
            continue
        desc = DESC.match(line)
        if desc and name:
            current = []
            methods[(name, desc.group(1))] = current
            continue
        case = SWITCH_CASE.match(line)
        if case and in_switch and current is not None:
            current[-1][4].append(int(case.group(2)))
            continue
        insn = INSN.match(line)
        if insn and current is not None:
            comment = insn.group(3).split("// ", 1)
            operand = comment[0].strip()
            current.append(
                [
                    int(insn.group(1)),
                    insn.group(2),
                    operand,
                    comment[1].strip() if len(comment) > 1 else "",
                    [],
                ]
            )
            in_switch = insn.group(2) in ("tableswitch", "lookupswitch")
            continue
        if line.strip() == "}":
            in_switch = False
    return methods


def parse_bootstrap(text):
    targets = {}
    index = text.find("\nBootstrapMethods:")
    if index < 0:
        return targets
    key = None
    for line in text[index:].splitlines():
        head = re.match(r"^  (\d+): #\d+ ", line)
        if head:
            key = int(head.group(1))
            continue
        target = re.match(r"^\s+#\d+ REF_invokeStatic ([\w/$]+)\.([\w$]+):(\(.*)$", line)
        if target and key is not None and "LambdaMetafactory" not in line:
            targets[key] = (target.group(1), target.group(2), target.group(3))
            key = None
    return targets


def same(a, b):
    if a is None or b is None:
        return a is b
    if isinstance(a, tuple) or isinstance(b, tuple):
        return a == b
    return type(a) is type(b) and getattr(a, "sound", None) == getattr(b, "sound", None)


class Props:
    def __init__(self, sound):
        self.sound = sound


class Block:
    def __init__(self, sound, name=None):
        self.sound = sound
        self.name = name


class Collection:
    def __init__(self, ident, sound):
        self.ident = ident
        self.sound = sound


class Closure:
    def __init__(self, target, captured):
        self.target = target
        self.captured = captured


class Interpreter:
    def __init__(self, methods, bootstrap):
        self.methods = methods
        self.bootstrap = bootstrap
        self.blocks = {}
        self.collections = {}

    def run(self, key, args):
        code = self.methods[key]
        offsets = {insn[0]: index for index, insn in enumerate(code)}
        fork = key[0] != "<clinit>"
        results = []
        work = [(0, [], dict(enumerate(args)))]
        budget = 20000
        while work:
            index, stack, local = work.pop()
            while True:
                budget -= 1
                if budget < 0:
                    sys.exit("path explosion in %r" % (key,))
                offset, op, operand, comment, cases = code[index]
                self.where = key
                if op == "athrow":
                    break
                if op in ("return",):
                    results.append(None)
                    break
                if op in ("areturn", "ireturn", "freturn", "dreturn", "lreturn"):
                    results.append(stack.pop())
                    break
                if op == "goto":
                    index = offsets[int(operand)]
                    continue
                if op in ("tableswitch", "lookupswitch"):
                    stack.pop()
                    if not fork:
                        sys.exit("switch in static initializer")
                    for target in cases:
                        work.append((offsets[target], list(stack), dict(local)))
                    break
                if re.match(r"^(ifeq|ifne|iflt|ifge|ifgt|ifle|ifnull|ifnonnull|if_icmp\w+|if_acmp\w+)$", op):
                    stack.pop()
                    if op.startswith("if_"):
                        stack.pop()
                    if fork:
                        work.append((offsets[int(operand)], list(stack), dict(local)))
                    index += 1
                    continue
                self.step(op, comment, stack, local)
                index += 1
        if not results:
            return None
        first = results[0]
        for other in results[1:]:
            if not same(first, other):
                sys.exit("paths of %r disagree" % (key,))
        return first

    def step(self, op, comment, stack, local):
        if op in ("nop", "checkcast", "i2f", "i2d", "f2d", "d2f", "f2i", "d2i", "i2l", "l2i", "fneg", "dneg", "ineg", "instanceof", "arraylength"):
            if op == "instanceof" or op == "arraylength":
                stack.pop()
                stack.append(None)
            return None
        if op in ("pop",):
            stack.pop()
            return None
        if op == "dup":
            stack.append(stack[-1])
            return None
        if op == "new":
            stack.append(None)
            return None
        simple_push = re.match(
            r"^(aconst_null|iconst_\w+|fconst_\d|dconst_\d|lconst_\d|bipush|sipush|ldc|ldc_w|ldc2_w)$", op
        )
        if simple_push:
            stack.append(None)
            return None
        load = re.match(r"^([aifdl])load(?:_(\d))?$", op)
        if load:
            index = int(load.group(2)) if load.group(2) is not None else None
            if index is None:
                sys.exit("wide local load not supported: " + comment)
            stack.append(local.get(index))
            return None
        store = re.match(r"^([aifdl])store(?:_(\d))?$", op)
        if store:
            index = int(store.group(2)) if store.group(2) is not None else None
            if index is None:
                sys.exit("wide local store not supported")
            local[index] = stack.pop()
            return None
        if re.match(r"^[aifdlbcs]aload$", op):
            stack.pop()
            stack.pop()
            stack.append(None)
            return None
        if re.match(r"^[aifdlbcs]astore$", op):
            stack.pop()
            stack.pop()
            stack.pop()
            return None
        if op in ("newarray", "anewarray"):
            stack.pop()
            stack.append(None)
            return None
        if op == "iinc":
            return None
        if re.match(r"^[ifdl](add|sub|mul|div|rem|cmpl|cmpg|and|or|xor|shl|shr)$", op) or op in ("fcmpl", "fcmpg", "dcmpl", "dcmpg", "lcmp"):
            stack.pop()
            stack.pop()
            stack.append(None)
            return None
        if op == "getstatic":
            stack.append(self.get_static(comment))
            return None
        if op == "putstatic":
            self.put_static(comment, stack.pop())
            return None
        if op == "putfield":
            stack.pop()
            stack.pop()
            return None
        if op == "getfield":
            stack.pop()
            stack.append(None)
            return None
        if op == "invokedynamic":
            self.invoke_dynamic(comment, stack)
            return None
        if op.startswith("invoke"):
            self.invoke(op, comment, stack)
            return None
        sys.exit("unsupported opcode %s %s in %s" % (op, comment, self.where))

    def get_static(self, comment):
        match = re.match(r"^Field (?:([\w/$]+)\.)?([\w$]+):", comment)
        owner, name = match.group(1), match.group(2)
        if owner is None:
            return self.blocks_by_field.get(name)
        if owner.endswith("/SoundType"):
            return ("sound", name)
        if owner.endswith("/BlockItemIds") or owner.endswith("/BlockIds"):
            return ("id", owner.rsplit("/", 1)[1] + "." + name)
        return None

    def put_static(self, comment, value):
        match = re.match(r"^Field ([\w$]+):(\S+)", comment)
        name, kind = match.group(1), match.group(2)
        if kind == "Lnet/minecraft/world/level/block/Block;":
            if not isinstance(value, Block):
                sys.exit("block field %s holds no block" % name)
            self.blocks[value.name or name.lower()] = value.sound
            self.blocks_by_field[name] = value
        elif isinstance(value, Collection):
            self.collections[value.ident] = value.sound
            self.blocks_by_field[name] = value

    def invoke_dynamic(self, comment, stack):
        match = re.match(r"^InvokeDynamic #(\d+):[\w$]+:(\(.*)$", comment)
        count, _ = split_descriptor(match.group(2))
        captured = [stack.pop() for _ in range(count)][::-1]
        stack.append(Closure(self.bootstrap.get(int(match.group(1))), captured))

    def invoke(self, op, comment, stack):
        match = re.match(r"^(?:Interface)?Method (?:([\w/$]+)\.)?(\"?<?[\w$]+>?\"?):(\(.*)$", comment)
        owner, name, desc = match.group(1), match.group(2), match.group(3)
        count, void = split_descriptor(desc)
        args = [stack.pop() for _ in range(count)][::-1]
        receiver = None
        if op != "invokestatic":
            receiver = stack.pop()
        result = self.call(owner, name, desc, receiver, args)
        if not void:
            stack.append(result)

    def call(self, owner, name, desc, receiver, args):
        if owner is None or owner.endswith("/Blocks"):
            if name == "register":
                props = args[-1]
                if not isinstance(props, Props):
                    sys.exit("register without properties")
                ident = args[0]
                named = None
                if isinstance(ident, tuple) and ident[0] == "id":
                    named = self.id_names.get(ident[1])
                return Block(props.sound, named)
            key = (name, desc)
            if key in self.methods:
                return self.run(key, args)
            return None
        if owner.endswith("/" + PROPERTIES) or owner.endswith(PROPERTIES):
            if name == "of":
                return Props(DEFAULT_SOUND)
            if name in ("ofFullCopy", "ofLegacyCopy"):
                if not isinstance(args[0], Block):
                    sys.exit("copy of an unknown block %r in %r" % (args, self.where))
                return Props(args[0].sound)
            if name == "sound":
                if not (isinstance(args[0], tuple) and args[0][0] == "sound"):
                    sys.exit("sound without a constant")
                return Props(args[0][1])
            if desc.endswith("L%s/%s;" % (BLOCK_PACKAGE + "/state", PROPERTIES)):
                return receiver
            return None
        if owner is not None and owner.endswith("/BlockItemId") and name == "block":
            return receiver
        if isinstance(receiver, Collection) and name in ("weathering", "waxed"):
            return receiver
        if isinstance(receiver, Collection) and name == "pick":
            return Block(receiver.sound)
        if owner.endswith("/ColorCollection") and name == "zipMap":
            return self.zip_sound(args)
        if owner.endswith("/ColorCollection") and name == "registerBlocks":
            return self.collection_sound(args)
        if owner.endswith("/WeatheringCopperCollection") and name == "registerBlocks":
            return self.collection_sound(args)
        return None

    def zip_sound(self, args):
        _, ident, closure = args
        if not (isinstance(ident, tuple) and ident[0] == "id" and isinstance(closure, Closure)):
            sys.exit("unexpected collection zip %r" % (args,))
        owner, name, desc = closure.target
        count, _ = split_descriptor(desc)
        if count - len(closure.captured) != 2:
            sys.exit("unexpected zip function shape %r" % (closure.target,))
        block = self.run((name, desc), closure.captured + [None, ident])
        if not isinstance(block, Block):
            sys.exit("zip function returns no block")
        return Collection(ident[1], block.sound)

    def collection_sound(self, args):
        ident = args[0]
        closure = args[-1]
        if not (isinstance(ident, tuple) and ident[0] == "id") or not isinstance(closure, Closure):
            sys.exit("unexpected collection registration %r" % (args,))
        owner, name, desc = closure.target
        count, _ = split_descriptor(desc)
        opaque = [None] * (count - len(closure.captured))
        props = self.run((name, desc), closure.captured + opaque)
        if not isinstance(props, Props):
            sys.exit("collection function returns no properties %r %r" % (closure.target, props))
        return Collection(ident[1], props.sound)


def parse_sound_events(text):
    names = {}
    last = None
    for line in text.splitlines():
        string = re.search(r"// String (.*)$", line)
        if string:
            last = string.group(1)
            continue
        put = re.search(r"putstatic .*// Field ([\w$]+):Lnet/minecraft/sounds/SoundEvent;", line)
        if put and last is not None:
            names[put.group(1)] = last
            last = None
    return names


def parse_sound_types(text, events):
    types = []
    pending = None
    clinit = text[text.index("static {};") :]
    for line in clinit.splitlines():
        insn = INSN.match(line)
        if not insn:
            continue
        op, rest = insn.group(2), insn.group(3)
        comment = rest.split("// ", 1)[1].strip() if "//" in rest else ""
        if op == "new":
            pending = []
        elif pending is not None and op.startswith("fconst_"):
            pending.append(float(op[-1]))
        elif pending is not None and op in ("ldc", "ldc_w"):
            match = re.match(r"^float ([\d.eE+-]+)f$", comment)
            if not match:
                sys.exit("unexpected constant in SoundType: " + comment)
            pending.append(float(match.group(1)))
        elif pending is not None and op == "getstatic":
            match = re.match(r"^Field net/minecraft/sounds/SoundEvents\.([\w$]+):", comment)
            if not match:
                sys.exit("unexpected field in SoundType: " + comment)
            pending.append(events[match.group(1)])
        elif pending is not None and op == "putstatic":
            match = re.match(r"^Field ([\w$]+):", comment)
            if len(pending) != 7:
                sys.exit("SoundType %s has %d arguments" % (match.group(1), len(pending)))
            types.append((match.group(1), pending))
            pending = None
    return types


def parse_id_names(text, owner):
    names = {}
    strings = []
    for line in text[text.index("static {};") :].splitlines():
        insn = INSN.match(line)
        if not insn:
            continue
        op, rest = insn.group(2), insn.group(3)
        comment = rest.split("// ", 1)[1].strip() if "//" in rest else ""
        string = re.match(r"^String (.*)$", comment)
        if string:
            strings.append(string.group(1))
            continue
        put = re.match(r"^Field ([\w$]+):", comment)
        if op == "putstatic" and put:
            if strings:
                names[owner + "." + put.group(1)] = strings[0]
            strings = []
    return names


def parse_collection_names(text, owner):
    strings = []
    simple = {}
    special = None
    for line in text[text.index("static {};") :].splitlines():
        insn = INSN.match(line)
        if not insn:
            continue
        op, rest = insn.group(2), insn.group(3)
        comment = rest.split("// ", 1)[1].strip() if "//" in rest else ""
        string = re.match(r"^String (.*)$", comment)
        if string:
            strings.append(string.group(1))
            continue
        if op == "invokestatic" and re.search(r"Method createSimpleColored:", comment):
            simple["__pending"] = ("colored", strings[-1])
        elif op == "invokestatic" and re.search(r"Method createSimpleCopper:", comment):
            simple["__pending"] = ("copper", strings[-1])
        put = re.match(r"^Field ([\w$]+):", comment)
        if op == "putstatic" and put:
            if put.group(1) == "COPPER_BLOCK_SPECIAL_NAMES":
                special = strings[-4:]
            elif "__pending" in simple:
                simple[owner + "." + put.group(1)] = simple.pop("__pending")
    return simple, special


def weathering_names(base):
    names = []
    for prefix, name in zip(WEATHER_PREFIXES, base):
        names.append(prefix + name)
    return names


def expand_collections(collections, simple, special):
    names = {}
    for ident, sound in collections.items():
        if ident == "BlockItemIds.COPPER_BLOCK":
            base = special
        elif ident in simple:
            kind, value = simple[ident]
            if kind == "colored":
                for color in COLORS:
                    names["%s_%s" % (color, value)] = sound
                continue
            base = [value] * 4
        else:
            sys.exit("collection %s has no name rule" % ident)
        unwaxed = weathering_names(base)
        for name in unwaxed:
            names[name] = sound
            names["waxed_" + name] = sound
    return names


def state_overrides(javap_path, jar):
    listing = subprocess.run(
        ["find", os.path.join(jar, BLOCK_PACKAGE), "-name", "*.class"],
        capture_output=True,
        text=True,
    ).stdout.split()
    classes = sorted(
        os.path.relpath(path, jar)[: -len(".class")].replace("/", ".") for path in listing
    )
    found = {}
    text = javap(javap_path, jar, classes, False)
    owner = None
    for line in text.splitlines():
        head = re.match(r"^(?:public |final |abstract )*(?:class|interface|enum) ([\w.$]+)", line)
        if head:
            owner = head.group(1).split(".")[-1]
        if re.search(r" getSoundType\(net\.minecraft\.world\.level\.block\.state\.BlockState\);", line):
            if owner != "BlockBehaviour":
                found[owner] = True
    unknown = set(found) - STATE_OVERRIDE_CLASSES
    if unknown:
        sys.exit("unhandled getSoundType overrides: %s" % ", ".join(sorted(unknown)))
    return found


def cracked_pot(javap_path, jar):
    text = javap(javap_path, jar, ["net.minecraft.world.level.block.DecoratedPotBlock"], False)
    body = text[text.index("SoundType getSoundType(") :]
    sounds = re.findall(r"Field net/minecraft/world/level/block/SoundType\.(\w+):", body.split("\n\n", 1)[0])
    if sounds != ["DECORATED_POT_CRACKED", "DECORATED_POT"]:
        sys.exit("unexpected decorated pot sound types: %r" % sounds)
    return sounds


def fmt_float(value):
    text = repr(float(value))
    return text


def render(javap_path, jar):
    blocks_text = javap(javap_path, jar, [BLOCKS], True)
    interpreter = Interpreter(parse_methods(blocks_text), parse_bootstrap(blocks_text))
    interpreter.blocks_by_field = {}
    ids_text = javap(javap_path, jar, [BLOCK_ITEM_IDS], False)
    ids2_text = javap(javap_path, jar, [BLOCK_IDS], False)
    interpreter.id_names = parse_id_names(ids_text, "BlockItemIds")
    interpreter.id_names.update(parse_id_names(ids2_text, "BlockIds"))
    interpreter.run(("<clinit>", "()V"), [])
    simple, special = parse_collection_names(ids_text, "BlockItemIds")
    more, _ = parse_collection_names(ids2_text, "BlockIds")
    simple.update(more)
    names = dict(interpreter.blocks)
    for name, sound in expand_collections(interpreter.collections, simple, special).items():
        if name in names:
            sys.exit("block %s registered twice" % name)
        names[name] = sound
    events = parse_sound_events(javap(javap_path, jar, [SOUND_EVENTS], False))
    types = parse_sound_types(javap(javap_path, jar, [SOUND_TYPE], False), events)
    index = {name: position for position, (name, _) in enumerate(types)}
    for name, sound in names.items():
        if sound not in index:
            sys.exit("block %s uses unknown sound type %s" % (name, sound))
    overrides = state_overrides(javap_path, jar)
    cracked = cracked_pot(javap_path, jar)
    if overrides:
        names["decorated_pot"] = cracked[1]
    lines = [
        "use crate::block_sounds::SoundType;",
        "",
        "pub(crate) static SOUND_TYPES: [SoundType; %d] = [" % len(types),
    ]
    for name, (volume, pitch, break_, step, place, hit, fall) in types:
        lines += [
            "    SoundType {",
            '        name: "%s",' % name,
            "        volume: %s," % fmt_float(volume),
            "        pitch: %s," % fmt_float(pitch),
            '        break_sound: "minecraft:%s",' % break_,
            '        step_sound: "minecraft:%s",' % step,
            '        place_sound: "minecraft:%s",' % place,
            '        hit_sound: "minecraft:%s",' % hit,
            '        fall_sound: "minecraft:%s",' % fall,
            "    },",
        ]
    lines += ["];", ""]
    lines.append("pub(crate) static BLOCK_SOUND_TYPES: [(&str, u8); %d] = [" % len(names))
    for name in sorted(names):
        lines.append('    ("%s", %d),' % (name, index[names[name]]))
    lines += ["];", ""]
    if overrides:
        lines.append("pub(crate) static CRACKED_SOUND_TYPES: [(&str, u8); 1] = [")
        lines.append('    ("decorated_pot", %d),' % index[cracked[0]])
        lines += ["];", ""]
    text = "\n".join(lines)
    assert "//" not in text
    return text


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--jar", default=DEFAULT_JAR)
    parser.add_argument("--javap", default=DEFAULT_JAVAP)
    parser.add_argument("--out", default=DEFAULT_OUT)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    text = render(args.javap, args.jar)
    if args.check:
        if not os.path.exists(args.out) or open(args.out).read() != text:
            sys.exit("%s is stale" % args.out)
        return
    with open(args.out, "w", encoding="utf-8") as handle:
        handle.write(text)


main()
