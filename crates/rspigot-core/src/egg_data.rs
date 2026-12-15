use rspigot_domain::dye::dye_color_id;
use rspigot_domain::entity::{
    Entity,
    save::{load_entity, save_entity},
};
use rspigot_domain::item::ItemStack;
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::{Compound, Tag};

pub(crate) const ENTITY_DATA: &str = "minecraft:entity_data";
const ID: &str = "id";
const NAMESPACE: &str = "minecraft:";
const OPERATOR_ONLY: [Kind; 3] = [
    Kind::FallingBlock,
    Kind::CommandBlockMinecart,
    Kind::SpawnerMinecart,
];
const PARROT_VARIANTS: [&str; 5] = ["red_blue", "blue", "green", "yellow_blue", "gray"];
const LLAMA_VARIANTS: [&str; 4] = ["creamy", "white", "brown", "gray"];
const RABBIT_VARIANTS: [(&str, i32); 7] = [
    ("brown", 0),
    ("white", 1),
    ("black", 2),
    ("white_splotched", 3),
    ("gold", 4),
    ("salt", 5),
    ("evil", 99),
];

#[derive(Clone, Copy)]
enum Conversion {
    Same,
    Dye,
    Index(&'static [&'static str]),
    Rabbit,
    Axolotl,
}

const VARIANTS: [(&str, &str, Conversion); 23] = [
    ("minecraft:cat/variant", "variant", Conversion::Same),
    (
        "minecraft:cat/sound_variant",
        "sound_variant",
        Conversion::Same,
    ),
    ("minecraft:cat/collar", "CollarColor", Conversion::Dye),
    ("minecraft:wolf/variant", "variant", Conversion::Same),
    (
        "minecraft:wolf/sound_variant",
        "sound_variant",
        Conversion::Same,
    ),
    ("minecraft:wolf/collar", "CollarColor", Conversion::Dye),
    ("minecraft:pig/variant", "variant", Conversion::Same),
    (
        "minecraft:pig/sound_variant",
        "sound_variant",
        Conversion::Same,
    ),
    ("minecraft:cow/variant", "variant", Conversion::Same),
    (
        "minecraft:cow/sound_variant",
        "sound_variant",
        Conversion::Same,
    ),
    ("minecraft:chicken/variant", "variant", Conversion::Same),
    (
        "minecraft:chicken/sound_variant",
        "sound_variant",
        Conversion::Same,
    ),
    ("minecraft:frog/variant", "variant", Conversion::Same),
    ("minecraft:sheep/color", "Color", Conversion::Dye),
    ("minecraft:shulker/color", "Color", Conversion::Dye),
    ("minecraft:mooshroom/variant", "Type", Conversion::Same),
    ("minecraft:fox/variant", "Variant", Conversion::Same),
    ("minecraft:salmon/size", "type", Conversion::Same),
    ("minecraft:axolotl/variant", "Variant", Conversion::Axolotl),
    ("minecraft:rabbit/variant", "RabbitType", Conversion::Rabbit),
    (
        "minecraft:parrot/variant",
        "Variant",
        Conversion::Index(&PARROT_VARIANTS),
    ),
    (
        "minecraft:llama/variant",
        "Variant",
        Conversion::Index(&LLAMA_VARIANTS),
    ),
    (
        "minecraft:zombie_nautilus/variant",
        "variant",
        Conversion::Same,
    ),
];

fn bare(name: &str) -> &str {
    name.strip_prefix(NAMESPACE).unwrap_or(name)
}

fn convert(conversion: Conversion, value: &str) -> Option<Tag> {
    match conversion {
        Conversion::Same => Some(Tag::String(value.to_owned())),
        Conversion::Dye => dye_color_id(value).map(|id| Tag::Byte(id as i8)),
        Conversion::Index(names) => names
            .iter()
            .position(|name| *name == bare(value))
            .map(|index| Tag::Int(index as i32)),
        Conversion::Rabbit => RABBIT_VARIANTS
            .iter()
            .find(|(name, _)| *name == bare(value))
            .map(|(_, id)| Tag::Int(*id)),
        Conversion::Axolotl => {
            rspigot_domain::entity::species::axolotl::Variant::from_name(bare(value))
                .map(|variant| Tag::Int(variant.id()))
        }
    }
}

pub(crate) fn data_of(stack: &ItemStack) -> Option<&Compound> {
    stack.components.get_compound(ENTITY_DATA)
}

pub(crate) fn kind_of(stack: &ItemStack) -> Option<Kind> {
    let egg = Kind::from_spawn_egg(stack.item.0)?;
    Some(
        data_of(stack)
            .and_then(|data| data.get_str(ID))
            .and_then(Kind::from_name)
            .unwrap_or(egg),
    )
}

pub(crate) fn operator_only(kind: Kind) -> bool {
    OPERATOR_ONLY.contains(&kind)
}

pub(crate) fn merge(base: &mut Compound, extra: &Compound) {
    for (key, value) in extra.iter() {
        let merged = match (base.get(key), value) {
            (Some(Tag::Compound(existing)), Tag::Compound(more)) => {
                let mut combined = existing.clone();
                merge(&mut combined, more);
                Tag::Compound(combined)
            }
            _ => value.clone(),
        };
        base.insert(key, merged);
    }
}

pub(crate) fn variants_of(stack: &ItemStack) -> Compound {
    let mut out = Compound::new();
    for (component, key, conversion) in VARIANTS {
        if let Some(tag) = stack
            .components
            .get_str(component)
            .and_then(|value| convert(conversion, value))
        {
            out.insert(key, tag);
        }
    }
    out
}

pub(crate) fn data_without_id(stack: &ItemStack) -> Option<Compound> {
    let mut data = data_of(stack)?.clone();
    data.remove(ID);
    Some(data)
}

pub(crate) fn apply(entity: &mut Entity, stack: &ItemStack, data_allowed: bool) {
    let mut extra = variants_of(stack);
    if data_allowed && let Some(data) = data_without_id(stack) {
        merge(&mut extra, &data);
    }
    if extra.is_empty() {
        return;
    }
    let Some(mut saved) = save_entity(entity, None) else {
        return;
    };
    merge(&mut saved, &extra);
    if let Ok(loaded) = load_entity(&saved, entity.base.id, entity.base.uuid) {
        *entity = loaded;
    }
}

pub(crate) fn may_set_data(kind: Kind, operator: bool) -> bool {
    operator || !operator_only(kind)
}
