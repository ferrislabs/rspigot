use std::borrow::Cow;

use rspigot_nbt::{Compound, Tag};
use rspigot_protocol::Protocol;
use rspigot_versions::{Ids, StaticRegistry};

use super::{REMOVED_PREFIX, Reg, before_26_3, component_type, qualified, schema};

const MARKER: &str = "rspigot:original";
const MARKER_ITEM: &str = "item";
const MARKER_COMPONENTS: &str = "components";
const CUSTOM_DATA: &str = "minecraft:custom_data";
const ITEM: Reg = Reg::Static(StaticRegistry::Item);

fn client_item(ids: Ids, item: &str) -> Option<&'static str> {
    ITEM.name(ids, ITEM.index(ids, item)?)
}

fn view(ids: Ids, name: &str, value: &Tag, depth: u8) -> Option<Tag> {
    component_type(ids, name)?;
    let node = schema::node(name)?;
    let mut bytes = Vec::new();
    node.encode_nested(ids, value, &mut bytes, depth)?;
    node.decode_nested(ids, &mut bytes.as_slice(), depth)
}

fn survives(ids: Ids, name: &str, value: &Tag, depth: u8) -> bool {
    let reference = Ids::of(Protocol::V26_3);
    match name.strip_prefix(REMOVED_PREFIX) {
        Some(removed) => {
            component_type(ids, removed).is_some() || component_type(reference, removed).is_none()
        }
        None => view(ids, name, value, depth) == view(reference, name, value, depth),
    }
}

pub(super) fn mark<'a>(
    ids: Ids,
    item: &str,
    components: &'a Compound,
    depth: u8,
) -> Cow<'a, Compound> {
    if !before_26_3(ids.protocol()) {
        return Cow::Borrowed(components);
    }
    let item = qualified(item);
    let lost: Compound = components
        .iter()
        .filter(|(name, value)| !survives(ids, name, value, depth))
        .map(|(name, value)| (name.to_owned(), value.clone()))
        .collect();
    let substituted = client_item(ids, &item).is_some_and(|seen| seen != item);
    if !substituted && lost.is_empty() {
        return Cow::Borrowed(components);
    }
    let marker = Compound::new()
        .with(MARKER_ITEM, item.as_ref())
        .with(MARKER_COMPONENTS, lost);
    let custom = components
        .get_compound(CUSTOM_DATA)
        .cloned()
        .unwrap_or_default()
        .with(MARKER, marker);
    let removed_custom = format!("{REMOVED_PREFIX}{CUSTOM_DATA}");
    let mut marked: Compound = components
        .iter()
        .filter(|(name, _)| *name != removed_custom)
        .map(|(name, value)| (name.to_owned(), value.clone()))
        .collect();
    marked.insert(CUSTOM_DATA, custom);
    Cow::Owned(marked)
}

pub(super) fn restore(
    ids: Ids,
    seen: &'static str,
    components: Compound,
) -> (Cow<'static, str>, Compound) {
    let marker = components
        .get_compound(CUSTOM_DATA)
        .and_then(|custom| custom.get_compound(MARKER))
        .filter(|_| before_26_3(ids.protocol()))
        .cloned();
    let Some(marker) = marker else {
        return (Cow::Borrowed(seen), components);
    };
    let mut restored: Compound = components
        .iter()
        .filter_map(|(name, value)| match value {
            Tag::Compound(custom) if name == CUSTOM_DATA => {
                let rest: Compound = custom
                    .iter()
                    .filter(|(key, _)| *key != MARKER)
                    .map(|(key, value)| (key.to_owned(), value.clone()))
                    .collect();
                (!rest.is_empty()).then(|| (name.to_owned(), Tag::Compound(rest)))
            }
            _ => Some((name.to_owned(), value.clone())),
        })
        .collect();
    let Some(original) = marker
        .get_str(MARKER_ITEM)
        .filter(|original| client_item(ids, original) == Some(seen))
    else {
        return (Cow::Borrowed(seen), restored);
    };
    if let Some(lost) = marker.get_compound(MARKER_COMPONENTS) {
        for (name, value) in lost.iter() {
            let opposite = match name.strip_prefix(REMOVED_PREFIX) {
                Some(removed) => removed.to_owned(),
                None => format!("{REMOVED_PREFIX}{name}"),
            };
            restored = restored
                .iter()
                .filter(|(key, _)| *key != opposite)
                .map(|(key, value)| (key.to_owned(), value.clone()))
                .collect();
            restored.insert(name, value.clone());
        }
    }
    (Cow::Owned(original.to_owned()), restored)
}
