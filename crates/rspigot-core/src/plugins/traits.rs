use rspigot_domain::EntityId;
use rspigot_domain::attribute;
use rspigot_domain::entity::species::villager::{self, Profession};
use rspigot_domain::entity::species::{self, cat, cube, rabbit, wolf};
use rspigot_domain::entity::{Entity, EntityState, armor_stand, arrow};
use rspigot_entities::EntityKind as Kind;

use crate::commands::{CommandContext, Target};
use crate::plugins::{
    ActionError, ActionErrorKind, Answer, AttributeInstanceView, AttributeModifierView, EntityTrait,
};
use crate::ports::ClientLink;
use crate::server::Server;
use rspigot_domain::Identifier;
use rspigot_domain::effect::{AttributeModifier, AttributeOperation};

const DYES: u32 = 16;
const VILLAGER_TYPES: u32 = 7;
const STAND_PARTS: u32 = 6;
const MAX_PIERCE_LEVEL: i32 = 127;
const RABBIT_VARIANTS: [i32; 7] = [0, 1, 2, 3, 4, 5, 99];

impl<L: ClientLink> Server<L> {
    fn attribute_target(&self, id: EntityId) -> Option<Target> {
        if let Some(player) = self.player_of_entity(id) {
            return Some(Target::Player(player));
        }
        self.entities.store.get(id).map(|_| Target::Entity(id))
    }

    fn attribute_key(&self, target: Target, attribute: &str) -> Result<&'static str, String> {
        let kind = match target {
            Target::Player(_) => Kind::Player,
            Target::Entity(id) => self
                .entities
                .store
                .get(id)
                .map_or(Kind::Player, |entity| entity.base.kind),
        };
        kind.default_attributes()
            .iter()
            .map(|(name, _)| *name)
            .find(|name| *name == attribute)
            .ok_or_else(|| format!("the entity has no attribute {attribute}"))
    }

    pub(super) fn set_attribute_for_plugin(
        &mut self,
        id: EntityId,
        attribute: &str,
        value: f64,
    ) -> Result<(), String> {
        let target = self
            .attribute_target(id)
            .ok_or_else(|| "the entity is gone".to_owned())?;
        if !value.is_finite() {
            return Err(format!("{value} is not a number"));
        }
        let name = self.attribute_key(target, attribute)?;
        CommandContext::set_attribute_base(self, target, name, value);
        Ok(())
    }

    pub(super) fn attribute_value_of(&mut self, id: EntityId, attribute: &str) -> Answer {
        let Some(target) = self.attribute_target(id) else {
            return Answer::NotFound;
        };
        let name = match self.attribute_key(target, attribute) {
            Ok(name) => name,
            Err(reason) => return Answer::Refused(reason),
        };
        CommandContext::attribute_state(self, target, name).map_or(Answer::NotFound, |state| {
            Answer::AttributeValue(attribute::value(&state))
        })
    }

    pub(super) fn add_modifier_for_plugin(
        &mut self,
        id: EntityId,
        attribute: &str,
        key: &str,
        amount: f64,
        operation: AttributeOperation,
    ) -> Result<(), ActionError> {
        let target = self
            .attribute_target(id)
            .ok_or_else(|| ActionError::new(ActionErrorKind::TargetGone, "the entity is gone"))?;
        let name = self.attribute_key(target, attribute)?;
        let key = Identifier::parse(key)
            .map_err(|_| format!("{key} is not a valid modifier key"))?
            .to_string();
        if !amount.is_finite() {
            return Err(format!("{amount} is not a number").into());
        }
        let modifier = AttributeModifier {
            id: key.into(),
            amount,
            operation,
        };
        if CommandContext::add_attribute_modifier(self, target, name, modifier) {
            Ok(())
        } else {
            Err(ActionError::new(
                ActionErrorKind::IncompatibleState,
                "modifier already applied",
            ))
        }
    }

    pub(super) fn remove_modifier_for_plugin(
        &mut self,
        id: EntityId,
        attribute: &str,
        key: &str,
    ) -> Result<(), ActionError> {
        let target = self
            .attribute_target(id)
            .ok_or_else(|| ActionError::new(ActionErrorKind::TargetGone, "the entity is gone"))?;
        let name = self.attribute_key(target, attribute)?;
        let key = Identifier::parse(key)
            .map_err(|_| format!("{key} is not a valid modifier key"))?
            .to_string();
        CommandContext::remove_attribute_modifier(self, target, name, &key);
        Ok(())
    }

    pub(super) fn attribute_instance_of(&mut self, id: EntityId, attribute: &str) -> Answer {
        let Some(target) = self.attribute_target(id) else {
            return Answer::NotFound;
        };
        let name = match self.attribute_key(target, attribute) {
            Ok(name) => name,
            Err(reason) => return Answer::Refused(reason),
        };
        CommandContext::attribute_state(self, target, name).map_or(Answer::NotFound, |state| {
            Answer::AttributeInstance(AttributeInstanceView {
                base: state.base,
                value: attribute::value(&state),
                modifiers: state
                    .modifiers
                    .iter()
                    .map(|modifier| AttributeModifierView {
                        key: modifier.id.to_string(),
                        amount: modifier.amount,
                        operation: modifier.operation,
                    })
                    .collect(),
            })
        })
    }

    pub(super) fn change_entity(
        &mut self,
        id: EntityId,
        change: EntityTrait,
    ) -> Result<(), String> {
        let entity = self
            .entities
            .store
            .get_mut(id)
            .ok_or_else(|| "the entity is gone".to_owned())?;
        let required = match change {
            EntityTrait::ArmorStandPose { .. }
            | EntityTrait::ArmorStandSmall(_)
            | EntityTrait::ArmorStandArms(_)
            | EntityTrait::ArmorStandNoBasePlate(_)
            | EntityTrait::ArmorStandMarker(_) => {
                return change_stand(entity, change);
            }
            EntityTrait::ArrowCrit(_)
            | EntityTrait::ArrowPierceLevel(_)
            | EntityTrait::ArrowBaseDamage(_)
            | EntityTrait::ArrowPickup(_) => return change_arrow(entity, change),
            EntityTrait::VillagerType(_) | EntityTrait::VillagerLevel(_) => Kind::Villager,
            EntityTrait::ZombieBaby(_) => Kind::Zombie,
            EntityTrait::CreeperPowered(_) => Kind::Creeper,
            EntityTrait::SheepColor(_) | EntityTrait::SheepSheared(_) => Kind::Sheep,
            EntityTrait::SlimeSize(_) => Kind::Slime,
            EntityTrait::VillagerProfession(_) => Kind::Villager,
            EntityTrait::WolfCollar(_) => Kind::Wolf,
            EntityTrait::CatCollar(_) => Kind::Cat,
            EntityTrait::RabbitVariant(_) => Kind::Rabbit,
        };
        if entity.base.kind != required {
            return Err(format!("the entity is not a {}", change.species()));
        }
        let Entity { base, state, .. } = entity;
        let EntityState::Living(living) = state else {
            return Err(format!("the entity is not a {}", change.species()));
        };
        match change {
            EntityTrait::ZombieBaby(baby) => {
                species::set_zombie_baby(base, &mut living.attributes, baby);
            }
            EntityTrait::CreeperPowered(powered) => species::set_powered(base, powered),
            EntityTrait::SheepColor(color) => species::set_wool_color(base, dye(color)?),
            EntityTrait::SheepSheared(sheared) => species::set_sheared(base, sheared),
            EntityTrait::SlimeSize(size) => {
                if size < 1 {
                    return Err(format!("{size} is not a size"));
                }
                cube::set_size(base, living, size, true);
            }
            EntityTrait::VillagerProfession(index) => {
                let profession = usize::try_from(index)
                    .ok()
                    .and_then(|index| Profession::ALL.get(index).copied())
                    .ok_or_else(|| format!("{index} is not a profession"))?;
                let (_, _, level) = villager::villager_data(base);
                match living.mob.as_mut().and_then(|mob| mob.merchant.as_mut()) {
                    Some(merchant) => villager::set_profession(base, merchant, profession, level),
                    None => return Err("the villager cannot trade".to_owned()),
                }
            }
            EntityTrait::VillagerType(kind) => {
                if kind >= VILLAGER_TYPES {
                    return Err(format!("{kind} is not a villager type"));
                }
                let (_, profession, level) = villager::villager_data(base);
                villager::set_villager_data(base, kind, profession, level);
            }
            EntityTrait::VillagerLevel(level) => {
                if !(villager::MIN_LEVEL..=villager::MAX_LEVEL).contains(&level) {
                    return Err(format!("{level} is not a villager level"));
                }
                let (kind, profession, _) = villager::villager_data(base);
                villager::set_villager_data(base, kind, profession, level);
            }
            EntityTrait::WolfCollar(color) => wolf::set_collar_color(base, dye(color)?),
            EntityTrait::CatCollar(color) => cat::set_collar_color(base, dye(color)?),
            EntityTrait::ArmorStandPose { .. }
            | EntityTrait::ArmorStandSmall(_)
            | EntityTrait::ArmorStandArms(_)
            | EntityTrait::ArmorStandNoBasePlate(_)
            | EntityTrait::ArmorStandMarker(_)
            | EntityTrait::ArrowCrit(_)
            | EntityTrait::ArrowPierceLevel(_)
            | EntityTrait::ArrowBaseDamage(_)
            | EntityTrait::ArrowPickup(_) => {}
            EntityTrait::RabbitVariant(id) => {
                let id = i32::try_from(id)
                    .ok()
                    .filter(|id| RABBIT_VARIANTS.contains(id))
                    .ok_or_else(|| format!("{id} is not a rabbit variant"))?;
                rabbit::set_variant(base, &mut living.attributes, rabbit::Variant::by_id(id));
            }
        }
        Ok(())
    }
}

fn change_stand(entity: &mut Entity, change: EntityTrait) -> Result<(), String> {
    if entity.base.kind != Kind::ArmorStand {
        return Err(format!("the entity is not a {}", change.species()));
    }
    let base = &mut entity.base;
    match change {
        EntityTrait::ArmorStandPose { part, x, y, z } => {
            if part >= STAND_PARTS || ![x, y, z].iter().all(|angle| angle.is_finite()) {
                return Err("the pose is not valid".to_owned());
            }
            let data = armor_stand::DATA_HEAD_POSE + part as u8;
            armor_stand::set_pose(base, data, (x, y, z));
        }
        EntityTrait::ArmorStandSmall(small) => armor_stand::set_small(base, small),
        EntityTrait::ArmorStandArms(arms) => armor_stand::set_show_arms(base, arms),
        EntityTrait::ArmorStandNoBasePlate(none) => armor_stand::set_no_base_plate(base, none),
        EntityTrait::ArmorStandMarker(marker) => armor_stand::set_marker(base, marker),
        _ => return Err("this change is not for an armor stand".to_owned()),
    }
    Ok(())
}

fn change_arrow(entity: &mut Entity, change: EntityTrait) -> Result<(), String> {
    if !matches!(entity.base.kind, Kind::Arrow | Kind::SpectralArrow) {
        return Err(format!("the entity is not a {}", change.species()));
    }
    let Entity { base, state, .. } = entity;
    let EntityState::Arrow(arrow_state) = state else {
        return Err(format!("the entity is not a {}", change.species()));
    };
    match change {
        EntityTrait::ArrowCrit(crit) => arrow::set_crit(base, crit),
        EntityTrait::ArrowPierceLevel(level) => {
            if !(0..=MAX_PIERCE_LEVEL).contains(&level) {
                return Err(format!("{level} is not a pierce level"));
            }
            arrow::set_pierce_level(base, level as i8);
        }
        EntityTrait::ArrowBaseDamage(damage) => {
            if !damage.is_finite() || damage < 0.0 {
                return Err(format!("{damage} is not a damage"));
            }
            arrow_state.base_damage = damage;
        }
        EntityTrait::ArrowPickup(status) => {
            let status = i8::try_from(status)
                .ok()
                .filter(|status| (0..=2).contains(status))
                .ok_or_else(|| format!("{status} is not a pickup status"))?;
            arrow_state.pickup = arrow::Pickup::from_id(status);
        }
        _ => return Err("this change is not for an arrow".to_owned()),
    }
    Ok(())
}

fn dye(color: u32) -> Result<u8, String> {
    if color < DYES {
        Ok(color as u8)
    } else {
        Err(format!("the colour {color} is not a dye"))
    }
}
