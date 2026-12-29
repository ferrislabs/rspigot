mod hash;
mod marker;
mod schema;

use std::borrow::Cow;

use rspigot_domain::entity::save::component_from_tag;
use rspigot_nbt::{Compound, Tag};
use rspigot_protocol::Protocol;
use rspigot_protocol::play::slot::{ComponentValue, DataComponentPatch};
use rspigot_protocol::play::wire::{read_var, write_var};
use rspigot_versions::{Ids, StaticRegistry};

use crate::registry::{client_index, reference_index, reference_name};
use crate::text::to_nbt;

const REMOVED_PREFIX: &str = "!";
const MAX_STRING_BYTES: usize = 32767 * 3;
const MAX_NESTING: u8 = 8;
static EMPTY_COMPONENTS: std::sync::LazyLock<Compound> = std::sync::LazyLock::new(Compound::new);
const DISPENSE_BEHAVIOR_ID: i32 = 45;

fn before_26_3(protocol: Protocol) -> bool {
    protocol < Protocol::V26_3
}

#[derive(Clone, Copy)]
pub(crate) enum Reg {
    Static(StaticRegistry),
    Synced(&'static str),
}

impl Reg {
    pub(crate) fn index(self, ids: Ids, name: &str) -> Option<i32> {
        let name = qualified(name);
        match self {
            Self::Static(registry) => client_index(ids, registry, &name),
            Self::Synced(registry) => rspigot_data::registries::synced_index(registry, &name)
                .and_then(|id| i32::try_from(id).ok()),
        }
    }

    pub(crate) fn name(self, ids: Ids, id: i32) -> Option<&'static str> {
        match self {
            Self::Static(registry) => reference_name(ids, registry, id),
            Self::Synced(registry) => rspigot_data::registries::synced_entries(registry)?
                .get(usize::try_from(id).ok()?)
                .copied(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Def {
    Bool(bool),
    Int(i32),
    Float(f32),
    Str(&'static str),
    Empty,
    With(fn() -> Tag),
}

impl Def {
    fn tag(self) -> Tag {
        match self {
            Self::Bool(value) => Tag::Byte(i8::from(value)),
            Self::Int(value) => Tag::Int(value),
            Self::Float(value) => Tag::Float(value),
            Self::Str(value) => Tag::String(value.to_owned()),
            Self::Empty => Tag::List(Vec::new()),
            Self::With(build) => build(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Rule {
    Req,
    Opt,
    Def(Def),
    WrittenFrom264(Def),
    From263(Def),
    SplitLines,
}

fn since_26_4(ids: Ids) -> bool {
    ids.protocol() >= Protocol::V26_4
}

#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub(crate) name: &'static str,
    pub(crate) node: Node,
    pub(crate) rule: Rule,
}

pub(crate) type HashForm = fn(&Tag, Protocol, u8) -> Option<u32>;

#[derive(Clone, Copy)]
pub(crate) struct Custom {
    pub(crate) enc: fn(Ids, &Tag, &mut Vec<u8>) -> Option<()>,
    pub(crate) dec: fn(Ids, &mut &[u8]) -> Option<Tag>,
    pub(crate) hash: Option<HashForm>,
}

#[derive(Clone, Copy)]
pub(crate) enum Node {
    Unit,
    Bool,
    Int,
    Var,
    Float,
    Double,
    Str,
    Ident,
    Text,
    Nbt,
    Enum(&'static [&'static str]),
    Reg(Reg),
    Holder(Reg, &'static Node),
    Set(Reg),
    Fixed(&'static Node, usize),
    EnumIds(&'static [(&'static str, i32)]),
    Wrap(&'static str, &'static Node),
    Filterable(&'static Node),
    Constant(&'static Node),
    Positive(&'static Node),
    Compact(&'static Node, usize),
    List(&'static Node, usize),
    Rec(&'static [Field]),
    Stack,
    Never,
    Custom(Custom),
}

pub(crate) const fn req(name: &'static str, node: Node) -> Field {
    Field {
        name,
        node,
        rule: Rule::Req,
    }
}

pub(crate) const fn opt(name: &'static str, node: Node) -> Field {
    Field {
        name,
        node,
        rule: Rule::Opt,
    }
}

pub(crate) const fn def(name: &'static str, node: Node, default: Def) -> Field {
    Field {
        name,
        node,
        rule: Rule::Def(default),
    }
}

pub(crate) fn qualified(name: &str) -> std::borrow::Cow<'_, str> {
    if name.contains(':') {
        std::borrow::Cow::Borrowed(name)
    } else {
        std::borrow::Cow::Owned(format!("minecraft:{name}"))
    }
}

pub(crate) fn write_string(value: &str, out: &mut Vec<u8>) -> Option<()> {
    if value.len() > MAX_STRING_BYTES {
        return None;
    }
    write_var(i32::try_from(value.len()).ok()?, out);
    out.extend_from_slice(value.as_bytes());
    Some(())
}

pub(crate) fn read_string(input: &mut &[u8]) -> Option<String> {
    let len = usize::try_from(read_var(input).ok()?).ok()?;
    if len > MAX_STRING_BYTES {
        return None;
    }
    String::from_utf8(take(input, len)?.to_vec()).ok()
}

pub(crate) fn take<'a>(input: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    if input.len() < len {
        return None;
    }
    let (head, tail) = input.split_at(len);
    *input = tail;
    Some(head)
}

fn read_len(input: &mut &[u8], max: usize) -> Option<usize> {
    let len = usize::try_from(read_var(input).ok()?).ok()?;
    (len <= max).then_some(len)
}

fn positive(node: Node, protocol: Protocol, tag: &Tag) -> Cow<'_, Tag> {
    if !before_26_3(protocol) || tag.as_f64().is_none_or(|value| value > 0.0) {
        return Cow::Borrowed(tag);
    }
    Cow::Owned(match node {
        Node::Float => Tag::Float(f32::MIN_POSITIVE),
        _ => Tag::Int(1),
    })
}

fn number(tag: &Tag) -> Option<i64> {
    tag.as_i64()
}

fn float(tag: &Tag) -> Option<f64> {
    tag.as_f64()
}

fn read_array<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
    take(input, N)?.try_into().ok()
}

impl Node {
    pub(crate) fn encode(self, ids: Ids, tag: &Tag, out: &mut Vec<u8>) -> Option<()> {
        match self {
            Self::Unit => {
                tag.as_compound()?;
            }
            Self::Bool => out.push(u8::from(number(tag)? != 0)),
            Self::Int => out.extend(i32::try_from(number(tag)?).ok()?.to_be_bytes()),
            Self::Var => write_var(i32::try_from(number(tag)?).ok()?, out),
            Self::Float => out.extend((float(tag)? as f32).to_be_bytes()),
            Self::Double => out.extend(float(tag)?.to_be_bytes()),
            Self::Str => write_string(tag.as_str()?, out)?,
            Self::Ident => write_string(&qualified(tag.as_str()?), out)?,
            Self::Text => rspigot_nbt::write_network(out, &to_nbt(&component_from_tag(tag)?)),
            Self::Nbt => {
                rspigot_nbt::write_network(out, &Tag::Compound(tag.as_compound()?.clone()))
            }
            Self::Enum(names) => {
                let name = tag.as_str()?;
                let index = names.iter().position(|candidate| *candidate == name)?;
                write_var(i32::try_from(index).ok()?, out);
            }
            Self::Reg(registry) => write_var(registry.index(ids, tag.as_str()?)?, out),
            Self::Holder(registry, direct) => match tag {
                Tag::String(name) => match registry.index(ids, name) {
                    Some(index) => write_var(index.checked_add(1)?, out),
                    None => write_unindexed_sound(registry, name, out)?,
                },
                other => {
                    write_var(0, out);
                    direct.encode(ids, other, out)?;
                }
            },
            Self::Set(registry) => encode_set(ids, registry, tag, out)?,
            Self::Fixed(element, len) => {
                let items = tag.as_list()?;
                if items.len() != len {
                    return None;
                }
                for item in items {
                    element.encode(ids, item, out)?;
                }
            }
            Self::EnumIds(names) => {
                let name = tag.as_str()?;
                write_var(
                    names.iter().find(|(candidate, _)| *candidate == name)?.1,
                    out,
                );
            }
            Self::Wrap(key, inner) => match tag {
                Tag::Compound(_) => inner.encode(ids, tag, out)?,
                other => inner.encode(
                    ids,
                    &Tag::Compound(Compound::new().with(key, other.clone())),
                    out,
                )?,
            },
            Self::Filterable(inner) => encode_filterable(ids, inner, tag, out)?,
            Self::Compact(inner, max) => match tag {
                Tag::List(_) => Self::List(inner, max).encode(ids, tag, out)?,
                single => {
                    write_var(1, out);
                    inner.encode(ids, single, out)?;
                }
            },
            Self::Positive(inner) => {
                inner.encode(ids, &positive(*inner, ids.protocol(), tag), out)?;
            }
            Self::Constant(inner) => {
                out.push(1);
                inner.encode(ids, tag, out)?;
            }
            Self::List(element, max) => {
                let items = tag.as_list()?;
                if items.len() > max {
                    return None;
                }
                write_var(i32::try_from(items.len()).ok()?, out);
                for item in items {
                    element.encode(ids, item, out)?;
                }
            }
            Self::Rec(fields) => {
                let compound = tag.as_compound()?;
                for field in fields {
                    field.encode(ids, compound, out)?;
                }
            }
            Self::Stack => encode_stack(ids, tag, out, MAX_NESTING)?,
            Self::Never => return None,
            Self::Custom(custom) => (custom.enc)(ids, tag, out)?,
        }
        Some(())
    }

    pub(crate) fn decode(self, ids: Ids, input: &mut &[u8]) -> Option<Tag> {
        Some(match self {
            Self::Unit => Tag::Compound(Compound::new()),
            Self::Bool => Tag::Byte(match take(input, 1)?[0] {
                0 => 0,
                1 => 1,
                _ => return None,
            }),
            Self::Int => Tag::Int(i32::from_be_bytes(read_array(input)?)),
            Self::Var => Tag::Int(read_var(input).ok()?),
            Self::Float => Tag::Float(f32::from_be_bytes(read_array(input)?)),
            Self::Double => Tag::Double(f64::from_be_bytes(read_array(input)?)),
            Self::Str | Self::Ident => Tag::String(read_string(input)?),
            Self::Text => rspigot_nbt::read_network(input).ok()??,
            Self::Nbt => Tag::Compound(rspigot_nbt::read_network_compound(input).ok()??),
            Self::Enum(names) => {
                let index = usize::try_from(read_var(input).ok()?).ok()?;
                Tag::String((*names.get(index)?).to_owned())
            }
            Self::Reg(registry) => {
                Tag::String(registry.name(ids, read_var(input).ok()?)?.to_owned())
            }
            Self::Holder(registry, direct) => match read_var(input).ok()? {
                0 => direct.decode(ids, input)?,
                id => Tag::String(registry.name(ids, id.checked_sub(1)?)?.to_owned()),
            },
            Self::Set(registry) => decode_set(ids, registry, input)?,
            Self::Fixed(element, len) => {
                let mut items = Vec::with_capacity(len);
                for _ in 0..len {
                    items.push(element.decode(ids, input)?);
                }
                Tag::List(items)
            }
            Self::EnumIds(names) => {
                let id = read_var(input).ok()?;
                Tag::String(
                    names
                        .iter()
                        .find(|(_, candidate)| *candidate == id)?
                        .0
                        .to_owned(),
                )
            }
            Self::Wrap(_, inner) => inner.decode(ids, input)?,
            Self::Filterable(inner) => decode_filterable(ids, inner, input)?,
            Self::Compact(inner, max) => Self::List(inner, max).decode(ids, input)?,
            Self::Positive(inner) => inner.decode(ids, input)?,
            Self::Constant(inner) => {
                if take(input, 1)?[0] != 1 {
                    return None;
                }
                inner.decode(ids, input)?
            }
            Self::List(element, max) => {
                let len = read_len(input, max)?;
                let mut items = Vec::with_capacity(len.min(input.len()));
                for _ in 0..len {
                    items.push(element.decode(ids, input)?);
                }
                Tag::List(items)
            }
            Self::Rec(fields) => {
                let mut compound = Compound::new();
                for field in fields {
                    field.decode(ids, &mut compound, input)?;
                }
                Tag::Compound(compound)
            }
            Self::Stack => decode_stack(ids, input, MAX_NESTING)?,
            Self::Never => return None,
            Self::Custom(custom) => (custom.dec)(ids, input)?,
        })
    }
}

impl Field {
    fn encode(&self, ids: Ids, compound: &Compound, out: &mut Vec<u8>) -> Option<()> {
        let value = compound.get(self.name);
        match (self.rule, value) {
            (Rule::SplitLines, _) => {
                if since_26_4(ids) {
                    out.push(1);
                }
                Some(())
            }
            (Rule::WrittenFrom264(default), value) => {
                if since_26_4(ids) {
                    out.push(1);
                }
                match value {
                    Some(value) => self.node.encode(ids, value, out),
                    None => self.node.encode(ids, &default.tag(), out),
                }
            }
            (Rule::From263(_), _) if before_26_3(ids.protocol()) => Some(()),
            (Rule::From263(default), None) => self.node.encode(ids, &default.tag(), out),
            (Rule::From263(_), Some(value)) => self.node.encode(ids, value, out),
            (Rule::Req, Some(value)) => self.node.encode(ids, value, out),
            (Rule::Req, None) => None,
            (Rule::Opt, Some(value)) => {
                out.push(1);
                self.node.encode(ids, value, out)
            }
            (Rule::Opt, None) => {
                out.push(0);
                Some(())
            }
            (Rule::Def(_), Some(value)) => self.node.encode(ids, value, out),
            (Rule::Def(default), None) => self.node.encode(ids, &default.tag(), out),
        }
    }

    fn decode(&self, ids: Ids, compound: &mut Compound, input: &mut &[u8]) -> Option<()> {
        match self.rule {
            Rule::Opt if !read_presence(input)? => return Some(()),
            Rule::SplitLines => {
                if since_26_4(ids) {
                    read_presence(input)?;
                }
                return Some(());
            }
            Rule::WrittenFrom264(default) if since_26_4(ids) && !read_presence(input)? => {
                compound.insert(self.name, default.tag());
                return Some(());
            }
            Rule::From263(default) if before_26_3(ids.protocol()) => {
                compound.insert(self.name, default.tag());
                return Some(());
            }
            _ => {}
        }
        compound.insert(self.name, self.node.decode(ids, input)?);
        Some(())
    }
}

fn read_presence(input: &mut &[u8]) -> Option<bool> {
    match take(input, 1)?[0] {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn write_unindexed_sound(registry: Reg, name: &str, out: &mut Vec<u8>) -> Option<()> {
    if !matches!(registry, Reg::Static(StaticRegistry::SoundEvent)) {
        return None;
    }
    let name = rspigot_protocol::common::Identifier::parse(name).ok()?;
    write_var(0, out);
    write_string(name.as_str(), out)?;
    out.push(0);
    Some(())
}

fn encode_filterable(ids: Ids, inner: &Node, tag: &Tag, out: &mut Vec<u8>) -> Option<()> {
    match tag
        .as_compound()
        .filter(|compound| compound.contains_key("raw"))
    {
        Some(filterable) => {
            inner.encode(ids, filterable.get("raw")?, out)?;
            match filterable.get("filtered") {
                Some(filtered) => {
                    out.push(1);
                    inner.encode(ids, filtered, out)
                }
                None => {
                    out.push(0);
                    Some(())
                }
            }
        }
        None => {
            inner.encode(ids, tag, out)?;
            out.push(0);
            Some(())
        }
    }
}

fn decode_filterable(ids: Ids, inner: &Node, input: &mut &[u8]) -> Option<Tag> {
    let raw = inner.decode(ids, input)?;
    match take(input, 1)?[0] {
        0 => Some(raw),
        1 => Some(Tag::Compound(
            Compound::new()
                .with("raw", raw)
                .with("filtered", inner.decode(ids, input)?),
        )),
        _ => None,
    }
}

fn encode_set(ids: Ids, registry: Reg, tag: &Tag, out: &mut Vec<u8>) -> Option<()> {
    match tag {
        Tag::String(name) => match name.strip_prefix('#') {
            Some(key) => {
                write_var(0, out);
                write_string(&qualified(key), out)
            }
            None => {
                write_var(2, out);
                write_var(registry.index(ids, name)?, out);
                Some(())
            }
        },
        Tag::List(entries) => {
            write_var(i32::try_from(entries.len()).ok()?.checked_add(1)?, out);
            for entry in entries {
                write_var(registry.index(ids, entry.as_str()?)?, out);
            }
            Some(())
        }
        _ => None,
    }
}

fn decode_set(ids: Ids, registry: Reg, input: &mut &[u8]) -> Option<Tag> {
    match read_var(input).ok()? {
        0 => Some(Tag::String(format!("#{}", read_string(input)?))),
        count if count > 0 => {
            let count = usize::try_from(count - 1).ok()?;
            let mut entries = Vec::with_capacity(count.min(input.len()));
            for _ in 0..count {
                entries.push(Tag::String(
                    registry.name(ids, read_var(input).ok()?)?.to_owned(),
                ));
            }
            Some(Tag::List(entries))
        }
        _ => None,
    }
}

fn encode_stack(ids: Ids, tag: &Tag, out: &mut Vec<u8>, depth: u8) -> Option<()> {
    let depth = depth.checked_sub(1)?;
    let (item, count, components) = match tag {
        Tag::String(item) => (item.as_str(), 1, None),
        Tag::Compound(stack) => (
            stack.get_str("id")?,
            stack.get_i32("count").unwrap_or(1),
            stack.get_compound("components"),
        ),
        _ => return None,
    };
    if count < 1 {
        return None;
    }
    write_var(Reg::Static(StaticRegistry::Item).index(ids, item)?, out);
    write_var(count, out);
    let components = match components {
        Some(components) => marker::mark(ids, item, components, depth),
        None => marker::mark(ids, item, &EMPTY_COMPONENTS, depth),
    };
    match Some(components).filter(|components| !components.is_empty()) {
        Some(components) => encode_patch(ids, &components, out, depth),
        None => {
            out.extend([0, 0]);
            Some(())
        }
    }
}

fn decode_stack(ids: Ids, input: &mut &[u8], depth: u8) -> Option<Tag> {
    let depth = depth.checked_sub(1)?;
    let item = Reg::Static(StaticRegistry::Item).name(ids, read_var(input).ok()?)?;
    let count = read_var(input).ok()?;
    if count < 1 {
        return None;
    }
    let (item, components) = marker::restore(ids, item, decode_patch(ids, input, depth)?);
    let mut stack = Compound::new()
        .with("id", item.as_ref())
        .with("count", count);
    if !components.is_empty() {
        stack.insert("components", components);
    }
    Some(Tag::Compound(stack))
}

fn encode_patch(ids: Ids, components: &Compound, out: &mut Vec<u8>, depth: u8) -> Option<()> {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (name, value) in components.iter() {
        match name.strip_prefix(REMOVED_PREFIX) {
            Some(name) => removed.extend(component_type(ids, name)),
            None => {
                if let Some(node) = schema::node(name)
                    && let Some(type_id) = component_type(ids, name)
                {
                    let mut data = Vec::new();
                    node.encode_nested(ids, value, &mut data, depth)?;
                    added.push((type_id, data));
                }
            }
        }
    }
    added.sort_by_key(|(type_id, _)| *type_id);
    removed.sort_unstable();
    write_var(i32::try_from(added.len()).ok()?, out);
    write_var(i32::try_from(removed.len()).ok()?, out);
    for (type_id, data) in added {
        write_var(type_id, out);
        out.extend(data);
    }
    for type_id in removed {
        write_var(type_id, out);
    }
    Some(())
}

fn decode_patch(ids: Ids, input: &mut &[u8], depth: u8) -> Option<Compound> {
    let added = read_len(input, 256)?;
    let removed = read_len(input, 256)?;
    let mut components = Compound::new();
    for _ in 0..added {
        let type_id = read_var(input).ok()?;
        if since_26_4(ids) && type_id == DISPENSE_BEHAVIOR_ID {
            rspigot_nbt::read_network(input).ok()??;
            continue;
        }
        let name = component_name(ids, type_id)?;
        let value = schema::node(name)?.decode_nested(ids, input, depth)?;
        components.insert(name, value);
    }
    for _ in 0..removed {
        let type_id = read_var(input).ok()?;
        if since_26_4(ids) && type_id == DISPENSE_BEHAVIOR_ID {
            continue;
        }
        let name = component_name(ids, type_id)?;
        components.insert(format!("{REMOVED_PREFIX}{name}"), Compound::new());
    }
    Some(components)
}

impl Node {
    fn encode_nested(self, ids: Ids, tag: &Tag, out: &mut Vec<u8>, depth: u8) -> Option<()> {
        match self {
            Self::Stack => encode_stack(ids, tag, out, depth),
            other => other.encode(ids, tag, out),
        }
    }

    fn decode_nested(self, ids: Ids, input: &mut &[u8], depth: u8) -> Option<Tag> {
        match self {
            Self::Stack => decode_stack(ids, input, depth),
            other => other.decode(ids, input),
        }
    }
}

#[cfg(test)]
pub(crate) use hash::component_hash;
pub(crate) use hash::component_hasher;
pub(crate) use schema::encode_resolvable_profile;

pub(crate) fn component_type(ids: Ids, name: &str) -> Option<i32> {
    Reg::Static(StaticRegistry::DataComponentType).index(ids, name)
}

pub(crate) fn component_name(ids: Ids, id: i32) -> Option<&'static str> {
    Reg::Static(StaticRegistry::DataComponentType).name(ids, id)
}

pub(crate) fn encode_value(ids: Ids, name: &str, value: &Tag) -> Option<ComponentValue> {
    let mut data = Vec::new();
    schema::node(name)?.encode(ids, value, &mut data)?;
    Some(ComponentValue {
        type_id: component_type(ids, name)?,
        data,
    })
}

pub(crate) fn encode_components(ids: Ids, components: &Compound) -> DataComponentPatch {
    let mut patch = DataComponentPatch::EMPTY;
    for (name, value) in components.iter() {
        match name.strip_prefix(REMOVED_PREFIX) {
            Some(name) => patch.removed.extend(component_type(ids, name)),
            None => patch.added.extend(encode_value(ids, name, value)),
        }
    }
    patch.added.sort_by_key(|value| value.type_id);
    patch.removed.sort_unstable();
    patch
}

pub(crate) fn encode_item_components(
    ids: Ids,
    item: i32,
    components: &Compound,
) -> DataComponentPatch {
    let item = usize::try_from(item)
        .ok()
        .zip(rspigot_data::registries::static_entries(
            StaticRegistry::Item.name(),
        ))
        .and_then(|(index, entries)| entries.get(index));
    match item {
        Some(item) => encode_components(ids, &marker::mark(ids, item, components, MAX_NESTING)),
        None => encode_components(ids, components),
    }
}

pub(crate) fn restore_item(ids: Ids, item: i32, components: Compound) -> (i32, Compound) {
    let Some(seen) = rspigot_data::registries::static_entries(StaticRegistry::Item.name())
        .and_then(|entries| entries.get(usize::try_from(item).ok()?).copied())
    else {
        return (item, components);
    };
    let (name, components) = marker::restore(ids, seen, components);
    let item = reference_index(StaticRegistry::Item, &name).unwrap_or(item);
    (item, components)
}

pub(crate) fn decode_components(ids: Ids, patch: &DataComponentPatch) -> Compound {
    let mut components = Compound::new();
    for value in &patch.added {
        let Some(name) = component_name(ids, value.type_id) else {
            continue;
        };
        let Some(node) = schema::node(name) else {
            continue;
        };
        let mut data = value.data.as_slice();
        if let Some(decoded) = node.decode_nested(ids, &mut data, MAX_NESTING)
            && data.is_empty()
        {
            components.insert(name, decoded);
        }
    }
    for type_id in &patch.removed {
        if let Some(name) = component_name(ids, *type_id) {
            components.insert(format!("{REMOVED_PREFIX}{name}"), Compound::new());
        }
    }
    components
}

pub(crate) fn names_unknown_content(ids: Ids, patch: &DataComponentPatch) -> bool {
    patch.added.iter().any(|value| {
        let Some(node) = component_name(ids, value.type_id).and_then(schema::node) else {
            return false;
        };
        let mut data = value.data.as_slice();
        node.decode_nested(ids, &mut data, MAX_NESTING).is_none() || !data.is_empty()
    })
}

#[cfg(test)]
mod tests;
