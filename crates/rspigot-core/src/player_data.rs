use rspigot_domain::Identifier;
use rspigot_domain::effect::EffectInstance;
use rspigot_domain::entity::MAX_AIR_SUPPLY;
use rspigot_domain::entity::living::AttributeInstance;
use rspigot_domain::entity::save::{
    attribute_instance_from_nbt, attribute_instance_to_nbt_where, effect_from_nbt, effect_to_nbt,
    item_stack_from_nbt, item_stack_to_nbt, read_uuid, uuid_tag,
};
use rspigot_domain::experience::PlayerExperience;
use rspigot_domain::food::{FoodData, MAX_FOOD};
use rspigot_domain::item::{Inventory, Slot, menu_slot};
use rspigot_domain::player::GameMode;
use rspigot_domain::{BlockPos, Rotation, Vec3};
use rspigot_entities::EntityKind;
use rspigot_nbt::{Compound, Tag};

use crate::containers::{read_items_at, write_items_at};
use crate::events::Abilities;
use crate::player::Player;

const STORAGE_SLOTS: i64 = 36;
const EQUIPMENT: [(usize, &str); 5] = [
    (36, "feet"),
    (37, "legs"),
    (38, "chest"),
    (39, "head"),
    (40, "offhand"),
];
const MAX_COORDINATE: f64 = 3.0e7;
const MAX_HEALTH: f32 = 20.0;
const ENDER_SLOTS: usize = 27;
const MAX_TAGS: usize = 1024;
const ENDER_ITEMS: &str = "EnderItems";
const DEFAULT_FLY_SPEED: f32 = 0.05;
const DEFAULT_WALK_SPEED: f32 = 0.1;
const CREATIVE_MODIFIERS: [&str; 2] = [
    "minecraft:creative_mode_block_range",
    "minecraft:creative_mode_entity_range",
];
const ENCHANTMENT_MODIFIER_PREFIX: &str = "minecraft:enchantment.";
const FALL_FLYING: &str = "FallFlying";
const PORTAL_COOLDOWN: &str = "PortalCooldown";
const SLEEPING_POS: &str = "sleeping_pos";
const ENTERED_NETHER_POS: &str = "entered_nether_pos";
const RAID_OMEN_POSITION: &str = "raid_omen_position";
const ROOT_VEHICLE: &str = "RootVehicle";
const VEHICLE_ATTACH: &str = "Attach";
const VEHICLE_ENTITY: &str = "Entity";

pub(crate) fn unix_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

fn is_derived_modifier(id: &str) -> bool {
    CREATIVE_MODIFIERS.contains(&id) || id.starts_with(ENCHANTMENT_MODIFIER_PREFIX)
}

fn saved_attributes(edits: &[AttributeInstance]) -> Vec<AttributeInstance> {
    edits
        .iter()
        .filter_map(|edit| {
            let modifiers: Vec<_> = edit
                .modifiers
                .iter()
                .filter(|modifier| !is_derived_modifier(&modifier.id))
                .cloned()
                .collect();
            let default = EntityKind::Player
                .default_attributes()
                .iter()
                .find(|(name, _)| *name == edit.attribute)
                .map(|(_, base)| *base);
            (!modifiers.is_empty() || default != Some(edit.base)).then_some(AttributeInstance {
                attribute: edit.attribute,
                base: edit.base,
                modifiers,
            })
        })
        .collect()
}

fn player_attribute(name: &str) -> Option<&'static str> {
    EntityKind::Player
        .default_attributes()
        .iter()
        .map(|(candidate, _)| *candidate)
        .find(|candidate| *candidate == name)
}

fn may_build(mode: Option<GameMode>) -> bool {
    !matches!(mode, Some(GameMode::Adventure | GameMode::Spectator))
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PlayerDataError {
    #[error("no position")]
    MissingPosition,
    #[error("position is not a finite coordinate inside the world")]
    InvalidPosition,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedVehicle {
    pub attach: uuid::Uuid,
    pub entity: Compound,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSave {
    pub dimension: Identifier,
    pub position: Vec3,
    pub rotation: Rotation,
    pub game_mode: Option<GameMode>,
    pub previous_game_mode: Option<GameMode>,
    pub inventory: Inventory,
    pub health: f32,
    pub absorption: f32,
    pub food: FoodData,
    pub experience: PlayerExperience,
    pub effects: Vec<EffectInstance>,
    pub fire_ticks: i32,
    pub air: i32,
    pub fall_distance: f64,
    pub on_ground: bool,
    pub flying: bool,
    pub ender_items: Vec<Slot>,
    pub seen_credits: bool,
    pub recipe_book: crate::recipe_book::RecipeBook,
    pub warden_tracker: rspigot_domain::warden::WardenSpawnTracker,
    pub respawn: Option<rspigot_domain::bed::RespawnConfig>,
    pub sleep_timer: i16,
    pub score: i32,
    pub attributes: Vec<AttributeInstance>,
    pub last_death: Option<(Identifier, BlockPos)>,
    pub fly_speed: f32,
    pub walk_speed: f32,
    pub abilities: Abilities,
    pub first_played_ms: Option<i64>,
    pub last_played_ms: i64,
    pub last_known_name: String,
    pub meta: rspigot_domain::meta::Metadata,
    pub ender_pearls: Vec<Compound>,
    pub shoulder_left: Option<Compound>,
    pub shoulder_right: Option<Compound>,
    pub tags: Vec<String>,
    pub fall_flying: bool,
    pub portal_cooldown: i32,
    pub sleeping_pos: Option<BlockPos>,
    pub entered_nether_pos: Option<Vec3>,
    pub raid_omen_position: Option<BlockPos>,
    pub root_vehicle: Option<SavedVehicle>,
}

impl PlayerSave {
    pub fn capture<L>(player: &Player<L>) -> Self {
        let vitals = &player.vitals;
        Self {
            dimension: player.dim.clone(),
            position: player.position,
            rotation: player.rotation,
            game_mode: Some(player.game_mode),
            previous_game_mode: player.previous_game_mode,
            inventory: player.inventory.clone(),
            health: if vitals.dead { 0.0 } else { vitals.health },
            absorption: vitals.absorption,
            food: vitals.food,
            experience: vitals.experience,
            effects: player.effects.iter().copied().collect(),
            fire_ticks: vitals.fire_ticks,
            air: vitals.air,
            fall_distance: vitals.fall_distance,
            on_ground: player.on_ground,
            flying: player.flying,
            ender_items: player.ender_items.clone(),
            seen_credits: player.seen_credits,
            recipe_book: player.recipe_book.clone(),
            warden_tracker: vitals.warden_tracker,
            respawn: player.respawn.clone(),
            sleep_timer: player.sleep_counter.clamp(0, i32::from(i16::MAX)) as i16,
            score: vitals.score,
            attributes: saved_attributes(&player.attribute_edits),
            last_death: vitals.death_dimension.clone().zip(vitals.death_location),
            fly_speed: player.fly_speed,
            walk_speed: player.walk_speed,
            abilities: player.abilities(),
            first_played_ms: Some(player.first_played_ms),
            last_played_ms: unix_millis(),
            last_known_name: player.profile.name.clone(),
            meta: player.meta.clone(),
            ender_pearls: Vec::new(),
            shoulder_left: player.shoulders.left.clone(),
            shoulder_right: player.shoulders.right.clone(),
            tags: player.tags.clone(),
            fall_flying: player.fall_flying,
            portal_cooldown: player.portal_cooldown,
            sleeping_pos: player.sleeping,
            entered_nether_pos: player
                .advancements
                .nether_entry()
                .map(|pos| Vec3::new(f64::from(pos.x), f64::from(pos.y), f64::from(pos.z))),
            raid_omen_position: None,
            root_vehicle: None,
        }
    }

    pub(crate) fn restore_progress<L>(&self, player: &mut Player<L>) {
        player
            .advancements
            .set_nether_entry(self.entered_nether_pos.map(|at| at.block()));
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    pub fn restore<L>(&self, player: &mut Player<L>, spawn: Vec3, spawn_angle: f32) {
        if let Some(mode) = self.game_mode {
            player.game_mode = mode;
        }
        player.previous_game_mode = self.previous_game_mode;
        player.seen_credits = self.seen_credits;
        player.recipe_book = self.recipe_book.clone();
        player.inventory = self.inventory.clone();
        player.ender_items = self.ender_items.clone();
        player.ender_items.resize(ENDER_SLOTS, None);
        player.vitals.experience = self.experience;
        player.vitals.warden_tracker = self.warden_tracker;
        player.respawn = self.respawn.clone();
        player.meta = self.meta.clone();
        player.tags.clone_from(&self.tags);
        player.sleep_counter = i32::from(self.sleep_timer);
        player.shoulders.left = self.shoulder_left.clone();
        player.shoulders.right = self.shoulder_right.clone();
        player.vitals.score = self.score;
        player.attribute_edits = self.attributes.clone();
        if let Some((dimension, pos)) = &self.last_death {
            player.vitals.death_location = Some(*pos);
            player.vitals.death_dimension = Some(dimension.clone());
        }
        player.fly_speed = self.fly_speed;
        player.walk_speed = self.walk_speed;
        player.first_played_ms = self.first_played_ms.unwrap_or(player.first_played_ms);
        if self.is_dead() {
            player.position = spawn;
            player.rotation = Rotation::new(spawn_angle, 0.0);
            return;
        }
        player.position = self.position;
        player.rotation = self.rotation;
        player.on_ground = self.on_ground;
        player.flying = self.flying && player.abilities().may_fly;
        player.vitals.health = self.health;
        player.vitals.absorption = self.absorption;
        player.vitals.food = self.food;
        player.vitals.fire_ticks = self.fire_ticks;
        player.vitals.air = self.air;
        player.vitals.fall_distance = self.fall_distance;
        player.fall_flying = self.fall_flying;
        player.portal_cooldown = self.portal_cooldown.max(0);
    }

    pub fn to_nbt(&self) -> Compound {
        let mut out = Compound::new();
        out.insert(
            "Pos",
            Tag::List(vec![
                Tag::Double(self.position.x),
                Tag::Double(self.position.y),
                Tag::Double(self.position.z),
            ]),
        );
        out.insert(
            "Rotation",
            Tag::List(vec![
                Tag::Float(self.rotation.yaw),
                Tag::Float(self.rotation.pitch),
            ]),
        );
        out.insert("Dimension", self.dimension.as_str());
        if let Some(mode) = self.game_mode {
            out.insert("playerGameType", i32::from(mode.id()));
        }
        if let Some(mode) = self.previous_game_mode {
            out.insert("previousPlayerGameType", i32::from(mode.id()));
        }
        out.insert("seenCredits", self.seen_credits);
        out.insert(crate::recipe_book::RECIPE_BOOK, self.recipe_book.to_nbt());
        out.insert("Health", self.health);
        out.insert("AbsorptionAmount", self.absorption);
        out.insert(
            rspigot_domain::warden::TRACKER_KEY,
            self.warden_tracker.to_nbt(),
        );
        if let Some(respawn) = &self.respawn {
            out.insert("respawn", respawn.to_nbt());
        }
        out.insert("SleepTimer", self.sleep_timer);
        out.insert("foodLevel", self.food.food);
        out.insert("foodSaturationLevel", self.food.saturation);
        out.insert("foodExhaustionLevel", self.food.exhaustion);
        out.insert("foodTickTimer", self.food.tick_timer());
        out.insert("XpLevel", self.experience.level);
        out.insert("XpP", self.experience.progress);
        out.insert("XpTotal", self.experience.total);
        out.insert("XpSeed", self.experience.seed);
        out.insert(
            "Fire",
            self.fire_ticks.clamp(-1, i32::from(i16::MAX)) as i16,
        );
        out.insert(
            "Air",
            self.air.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        );
        out.insert("fall_distance", self.fall_distance);
        out.insert("OnGround", self.on_ground);
        out.insert("Score", self.score);
        out.insert(
            "attributes",
            Tag::List(
                self.attributes
                    .iter()
                    .map(|instance| {
                        Tag::Compound(attribute_instance_to_nbt_where(instance, |_| true))
                    })
                    .collect(),
            ),
        );
        if let Some((dimension, pos)) = &self.last_death {
            out.insert(
                "LastDeathLocation",
                Compound::new()
                    .with("dimension", dimension.as_str())
                    .with("pos", Tag::IntArray(vec![pos.x, pos.y, pos.z])),
            );
        }
        out.insert(
            "abilities",
            Compound::new()
                .with("invulnerable", self.abilities.invulnerable)
                .with("flying", self.abilities.flying)
                .with("mayfly", self.abilities.may_fly)
                .with("instabuild", self.abilities.instant_build)
                .with("mayBuild", may_build(self.game_mode))
                .with("flySpeed", self.fly_speed)
                .with("walkSpeed", self.walk_speed),
        );
        let mut bukkit = Compound::new();
        if let Some(first) = self.first_played_ms {
            bukkit.insert("firstPlayed", Tag::Long(first));
        }
        bukkit.insert("lastPlayed", Tag::Long(self.last_played_ms));
        bukkit.insert("lastKnownName", self.last_known_name.as_str());
        out.insert("bukkit", bukkit);
        out.insert(
            "active_effects",
            Tag::List(
                self.effects
                    .iter()
                    .map(|effect| Tag::Compound(effect_to_nbt(effect)))
                    .collect(),
            ),
        );
        let mut slots = Vec::new();
        let mut equipment = Compound::new();
        for index in 0..=40usize {
            let Some(stack) = menu_slot(index).and_then(|menu| self.inventory.get(menu)) else {
                continue;
            };
            let mut entry = item_stack_to_nbt(stack);
            if let Some((_, key)) = EQUIPMENT.iter().find(|(slot, _)| *slot == index) {
                equipment.insert(*key, entry);
            } else {
                entry.insert("Slot", index as i8);
                slots.push(Tag::Compound(entry));
            }
        }
        out.insert("Inventory", Tag::List(slots));
        out.insert(
            "SelectedItemSlot",
            i32::from(self.inventory.selected_hotbar),
        );
        if !equipment.is_empty() {
            out.insert("equipment", equipment);
        }
        write_items_at(&mut out, ENDER_ITEMS, &self.ender_items);
        if !self.meta.is_empty() {
            out.insert("BukkitValues", self.meta.to_nbt());
        }
        if let Some(left) = &self.shoulder_left {
            out.insert("ShoulderEntityLeft", Tag::Compound(left.clone()));
        }
        if let Some(right) = &self.shoulder_right {
            out.insert("ShoulderEntityRight", Tag::Compound(right.clone()));
        }
        if !self.tags.is_empty() {
            out.insert(
                "Tags",
                Tag::List(
                    self.tags
                        .iter()
                        .map(|tag| Tag::String(tag.clone()))
                        .collect(),
                ),
            );
        }
        out.insert(FALL_FLYING, self.fall_flying);
        out.insert(PORTAL_COOLDOWN, self.portal_cooldown);
        if let Some(pos) = self.sleeping_pos {
            out.insert(SLEEPING_POS, block_pos_tag(pos));
        }
        if let Some(at) = self.entered_nether_pos {
            out.insert(
                ENTERED_NETHER_POS,
                Tag::List(vec![
                    Tag::Double(at.x),
                    Tag::Double(at.y),
                    Tag::Double(at.z),
                ]),
            );
        }
        if let Some(pos) = self.raid_omen_position {
            out.insert(RAID_OMEN_POSITION, block_pos_tag(pos));
        }
        if let Some(vehicle) = &self.root_vehicle {
            out.insert(
                ROOT_VEHICLE,
                Compound::new()
                    .with(VEHICLE_ATTACH, uuid_tag(vehicle.attach))
                    .with(VEHICLE_ENTITY, vehicle.entity.clone()),
            );
        }
        if !self.ender_pearls.is_empty() {
            out.insert(
                "ender_pearls",
                Tag::List(
                    self.ender_pearls
                        .iter()
                        .cloned()
                        .map(Tag::Compound)
                        .collect(),
                ),
            );
        }
        out
    }

    pub fn from_nbt(data: &Compound) -> Result<Self, PlayerDataError> {
        let position = read_position(data)?;
        let rotation = read_rotation(data);
        let mut inventory = Inventory::default();
        if let Some(entries) = data.get_list("Inventory") {
            for entry in entries.iter().filter_map(Tag::as_compound) {
                let slot = entry
                    .get_i64("Slot")
                    .filter(|s| (0..STORAGE_SLOTS).contains(s));
                let stack = item_stack_from_nbt(entry);
                if let (Some(slot), Some(stack)) = (slot, stack)
                    && let Some(menu) = menu_slot(slot as usize)
                {
                    inventory.set(menu, Some(stack));
                }
            }
        }
        if let Some(equipment) = data.get_compound("equipment") {
            for (index, key) in EQUIPMENT {
                let stack = equipment.get_compound(key).and_then(item_stack_from_nbt);
                if let (Some(stack), Some(menu)) = (stack, menu_slot(index)) {
                    inventory.set(menu, Some(stack));
                }
            }
        }
        let selected = data.get_i64("SelectedItemSlot").unwrap_or(0).clamp(0, 8);
        inventory.selected_hotbar = selected as u8;
        let food = FoodData::restore(
            data.get_i32("foodLevel")
                .unwrap_or(MAX_FOOD)
                .clamp(0, MAX_FOOD),
            finite(data.get_f64("foodSaturationLevel"), 5.0).clamp(0.0, 20.0) as f32,
            finite(data.get_f64("foodExhaustionLevel"), 0.0).clamp(0.0, 40.0) as f32,
            data.get_i32("foodTickTimer").unwrap_or(0).max(0),
        );
        let experience = PlayerExperience {
            level: data.get_i32("XpLevel").unwrap_or(0).max(0),
            progress: finite(data.get_f64("XpP"), 0.0).clamp(0.0, 1.0) as f32,
            total: data.get_i32("XpTotal").unwrap_or(0).max(0),
            seed: data.get_i32("XpSeed").unwrap_or(0),
            ..PlayerExperience::default()
        };
        let stored = data.get_compound("abilities");
        let flag = |key: &str| stored.and_then(|a| a.get_bool(key)).unwrap_or(false);
        let speed = |key: &str, default: f32| {
            finite(stored.and_then(|a| a.get_f64(key)), f64::from(default)) as f32
        };
        let fly_speed = speed("flySpeed", DEFAULT_FLY_SPEED);
        let walk_speed = speed("walkSpeed", DEFAULT_WALK_SPEED);
        let abilities = Abilities {
            invulnerable: flag("invulnerable"),
            flying: flag("flying"),
            may_fly: flag("mayfly"),
            instant_build: flag("instabuild"),
            fly_speed,
            walk_speed,
        };
        let bukkit = data.get_compound("bukkit");
        let effects = data
            .get_list("active_effects")
            .unwrap_or_default()
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(effect_from_nbt)
            .collect();
        Ok(Self {
            dimension: data
                .get_str("Dimension")
                .and_then(|raw| Identifier::parse(raw).ok())
                .unwrap_or_else(|| Identifier::minecraft("overworld")),
            position,
            rotation,
            game_mode: data.get_i32("playerGameType").and_then(GameMode::from_id),
            previous_game_mode: data
                .get_i32("previousPlayerGameType")
                .and_then(GameMode::from_id),
            inventory,
            health: finite(data.get_f64("Health"), f64::from(MAX_HEALTH)).clamp(0.0, 1024.0) as f32,
            absorption: finite(data.get_f64("AbsorptionAmount"), 0.0).clamp(0.0, 1024.0) as f32,
            food,
            experience,
            effects,
            fire_ticks: data.get_i32("Fire").unwrap_or(0).max(-1),
            air: data.get_i32("Air").unwrap_or(MAX_AIR_SUPPLY),
            fall_distance: finite(data.get_f64("fall_distance"), 0.0).max(0.0),
            on_ground: data.get_bool("OnGround").unwrap_or(false),
            flying: abilities.flying,
            fly_speed,
            walk_speed,
            abilities,
            score: data.get_i32("Score").unwrap_or(0),
            attributes: data
                .get_list("attributes")
                .unwrap_or_default()
                .iter()
                .filter_map(Tag::as_compound)
                .filter_map(|entry| attribute_instance_from_nbt(entry, player_attribute))
                .collect(),
            last_death: data.get_compound("LastDeathLocation").and_then(|death| {
                let dimension = Identifier::parse(death.get_str("dimension")?).ok()?;
                let [x, y, z] = *death.get_int_array("pos")? else {
                    return None;
                };
                Some((dimension, BlockPos::new(x, y, z)))
            }),
            first_played_ms: bukkit.and_then(|b| b.get_i64("firstPlayed")),
            last_played_ms: bukkit.and_then(|b| b.get_i64("lastPlayed")).unwrap_or(0),
            last_known_name: bukkit
                .and_then(|b| b.get_str("lastKnownName"))
                .unwrap_or_default()
                .to_owned(),
            ender_items: read_items_at(data, ENDER_ITEMS, ENDER_SLOTS),
            seen_credits: data.get_bool("seenCredits").unwrap_or(false),
            recipe_book: crate::recipe_book::RecipeBook::from_nbt(
                data.get_compound(crate::recipe_book::RECIPE_BOOK),
            ),
            warden_tracker: rspigot_domain::warden::WardenSpawnTracker::read_or_default(
                data.get_compound(rspigot_domain::warden::TRACKER_KEY),
            ),
            respawn: data
                .get_compound("respawn")
                .and_then(rspigot_domain::bed::RespawnConfig::from_nbt),
            sleep_timer: data
                .get_i32("SleepTimer")
                .unwrap_or(0)
                .clamp(0, i32::from(i16::MAX)) as i16,
            meta: data
                .get_compound("BukkitValues")
                .map(rspigot_domain::meta::Metadata::from_nbt)
                .unwrap_or_default(),
            ender_pearls: data
                .get_list("ender_pearls")
                .unwrap_or_default()
                .iter()
                .filter_map(Tag::as_compound)
                .cloned()
                .collect(),
            shoulder_left: data
                .get_compound("ShoulderEntityLeft")
                .filter(|tag| !tag.is_empty())
                .cloned(),
            shoulder_right: data
                .get_compound("ShoulderEntityRight")
                .filter(|tag| !tag.is_empty())
                .cloned(),
            tags: read_tags(data),
            fall_flying: data.get_bool(FALL_FLYING).unwrap_or(false),
            portal_cooldown: data.get_i32(PORTAL_COOLDOWN).unwrap_or(0),
            sleeping_pos: read_block_pos(data, SLEEPING_POS),
            entered_nether_pos: read_vec3(data, ENTERED_NETHER_POS),
            raid_omen_position: read_block_pos(data, RAID_OMEN_POSITION),
            root_vehicle: read_root_vehicle(data),
        })
    }
}

fn block_pos_tag(pos: BlockPos) -> Tag {
    Tag::IntArray(vec![pos.x, pos.y, pos.z])
}

fn read_block_pos(data: &Compound, key: &str) -> Option<BlockPos> {
    let [x, y, z] = *data.get_int_array(key)? else {
        return None;
    };
    Some(BlockPos::new(x, y, z))
}

fn read_vec3(data: &Compound, key: &str) -> Option<Vec3> {
    let list = data.get_list(key).filter(|list| list.len() == 3)?;
    let mut axes = [0.0; 3];
    for (axis, tag) in axes.iter_mut().zip(list) {
        *axis = tag.as_f64().filter(|value| value.is_finite())?;
    }
    Some(Vec3::new(axes[0], axes[1], axes[2]))
}

fn read_root_vehicle(data: &Compound) -> Option<SavedVehicle> {
    let vehicle = data.get_compound(ROOT_VEHICLE)?;
    let attach = read_uuid(vehicle.get(VEHICLE_ATTACH)?)?;
    let entity = vehicle
        .get_compound(VEHICLE_ENTITY)
        .filter(|entity| !entity.is_empty())?;
    Some(SavedVehicle {
        attach,
        entity: entity.clone(),
    })
}

fn read_tags(data: &Compound) -> Vec<String> {
    let Some(list) = data.get_list("Tags").filter(|list| list.len() <= MAX_TAGS) else {
        return Vec::new();
    };
    let mut tags: Vec<String> = Vec::with_capacity(list.len());
    for tag in list.iter().filter_map(Tag::as_str) {
        if !tags.iter().any(|known| known == tag) {
            tags.push(tag.to_owned());
        }
    }
    tags
}

fn finite(value: Option<f64>, default: f64) -> f64 {
    value.filter(|v| v.is_finite()).unwrap_or(default)
}

fn read_position(data: &Compound) -> Result<Vec3, PlayerDataError> {
    let list = data
        .get_list("Pos")
        .filter(|list| list.len() == 3)
        .ok_or(PlayerDataError::MissingPosition)?;
    let mut axes = [0.0; 3];
    for (axis, tag) in axes.iter_mut().zip(list) {
        *axis = tag.as_f64().ok_or(PlayerDataError::MissingPosition)?;
        if !axis.is_finite() || axis.abs() > MAX_COORDINATE {
            return Err(PlayerDataError::InvalidPosition);
        }
    }
    Ok(Vec3::new(axes[0], axes[1], axes[2]))
}

fn read_rotation(data: &Compound) -> Rotation {
    let angles = data
        .get_list("Rotation")
        .filter(|list| list.len() == 2)
        .and_then(|list| Some((list[0].as_f64()?, list[1].as_f64()?)))
        .filter(|(yaw, pitch)| yaw.is_finite() && pitch.is_finite());
    angles.map_or_else(Rotation::default, |(yaw, pitch)| {
        Rotation::new(yaw as f32, (pitch as f32).clamp(-90.0, 90.0))
    })
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use rspigot_domain::effect::{AttributeModifier, AttributeOperation, EffectDuration, EffectId};
    use rspigot_domain::entity::living::AttributeInstance;
    use rspigot_domain::item::{HOTBAR_START, ItemStack, OFFHAND_SLOT};
    use rspigot_items::ItemKind;

    use super::*;

    fn stack(name: &str, count: u8) -> ItemStack {
        let kind = ItemKind::from_name(name).expect("known item");
        ItemStack::new(kind.id(), NonZeroU8::new(count).expect("non zero"))
    }

    fn sample() -> PlayerSave {
        let mut inventory = Inventory::default();
        inventory.set(HOTBAR_START + 2, Some(stack("minecraft:diamond", 3)));
        inventory.set(20, Some(stack("minecraft:cobblestone", 64)));
        inventory.set(5, Some(stack("minecraft:iron_helmet", 1)));
        inventory.set(8, Some(stack("minecraft:iron_boots", 1)));
        inventory.set(OFFHAND_SLOT, Some(stack("minecraft:shield", 1)));
        inventory.selected_hotbar = 2;
        let experience = PlayerExperience {
            level: 7,
            progress: 0.25,
            total: 91,
            ..PlayerExperience::default()
        };
        let speed = EffectId::from_name("minecraft:speed").expect("speed");
        PlayerSave {
            dimension: Identifier::minecraft("the_end"),
            position: Vec3::new(120.5, 71.0, -33.25),
            rotation: Rotation::new(90.0, -12.5),
            game_mode: Some(GameMode::Creative),
            previous_game_mode: Some(GameMode::Survival),
            inventory,
            health: 13.5,
            absorption: 2.0,
            food: FoodData::restore(14, 3.5, 1.25, 40),
            experience,
            effects: vec![EffectInstance::new(
                speed,
                EffectDuration::Ticks(600),
                1,
                true,
            )],
            fire_ticks: 20,
            air: 120,
            fall_distance: 2.5,
            on_ground: true,
            flying: true,
            warden_tracker: rspigot_domain::warden::WardenSpawnTracker {
                ticks_since_last_warning: 30,
                warning_level: 2,
                cooldown_ticks: 9,
            },
            ender_items: {
                let mut ender = vec![None; ENDER_SLOTS];
                ender[3] = Some(stack("minecraft:diamond", 5));
                ender[26] = Some(stack("minecraft:emerald", 1));
                ender
            },
            respawn: Some(rspigot_domain::bed::RespawnConfig {
                dimension: Identifier::minecraft("overworld"),
                pos: rspigot_domain::BlockPos::new(12, 70, -4),
                yaw: 45.0,
                pitch: 0.0,
                forced: false,
            }),
            sleep_timer: 7,
            score: 42,
            attributes: vec![AttributeInstance {
                attribute: "minecraft:max_health",
                base: 30.0,
                modifiers: vec![AttributeModifier {
                    id: std::borrow::Cow::Borrowed("rspigot:test"),
                    amount: 4.0,
                    operation: AttributeOperation::AddValue,
                }],
            }],
            last_death: Some((
                Identifier::minecraft("the_nether"),
                rspigot_domain::BlockPos::new(1, 64, -3),
            )),
            fly_speed: 0.1,
            walk_speed: 0.2,
            abilities: Abilities {
                invulnerable: true,
                flying: true,
                may_fly: true,
                instant_build: true,
                fly_speed: 0.1,
                walk_speed: 0.2,
            },
            first_played_ms: Some(1_700_000_000_000),
            last_played_ms: 1_700_000_500_000,
            last_known_name: "Alice".to_owned(),
            ender_pearls: Vec::new(),
            shoulder_left: None,
            shoulder_right: None,
            tags: vec!["vip".to_owned(), "team:red".to_owned()],
            fall_flying: true,
            portal_cooldown: 7,
            sleeping_pos: Some(BlockPos::new(3, 65, -8)),
            entered_nether_pos: Some(Vec3::new(10.5, 70.0, -4.25)),
            raid_omen_position: Some(BlockPos::new(-20, 64, 33)),
            root_vehicle: Some(SavedVehicle {
                attach: uuid::Uuid::from_u128(0x0123_4567_89ab_cdef_0011_2233_4455_6677),
                entity: Compound::new()
                    .with("id", "minecraft:oak_boat")
                    .with("Pos", Tag::List(vec![Tag::Double(1.0)])),
            }),
            meta: {
                let mut meta = rspigot_domain::meta::Metadata::from_nbt(
                    &Compound::new().with("plugin:count", Tag::Int(3)),
                );
                meta.set(
                    "marker:kind",
                    rspigot_domain::meta::MetaValue::Text("vip".to_owned()),
                )
                .expect("a valid key");
                meta
            },
            seen_credits: true,
            recipe_book: {
                let mut book = crate::recipe_book::RecipeBook::default();
                book.settings
                    .set(crate::recipe_book::BookKind::Smoker, true, true);
                book.settings
                    .set(crate::recipe_book::BookKind::Furnace, false, true);
                book.add("minecraft:stick");
                book.add("minecraft:acacia_planks");
                book.see("minecraft:stick");
                book
            },
        }
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let save = sample();
        let decoded = PlayerSave::from_nbt(&save.to_nbt()).expect("decodes");
        assert_eq!(decoded, save);
    }

    #[test]
    fn tags_are_saved_as_a_list_of_strings_under_the_vanilla_key() {
        let nbt = sample().to_nbt();
        assert_eq!(
            nbt.get("Tags"),
            Some(&Tag::List(vec![
                Tag::String("vip".to_owned()),
                Tag::String("team:red".to_owned()),
            ]))
        );
    }

    #[test]
    fn an_empty_tag_set_writes_no_key() {
        let mut save = sample();
        save.tags.clear();
        assert_eq!(save.to_nbt().get("Tags"), None);
    }

    #[test]
    fn a_save_without_tags_loads_none() {
        let mut nbt = sample().to_nbt();
        nbt.remove("Tags");
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert!(decoded.tags.is_empty());
    }

    #[test]
    fn the_live_state_keys_use_the_vanilla_names_and_types() {
        let nbt = sample().to_nbt();
        assert_eq!(nbt.get("FallFlying"), Some(&Tag::Byte(1)));
        assert_eq!(nbt.get("PortalCooldown"), Some(&Tag::Int(7)));
        assert_eq!(nbt.get_int_array("sleeping_pos"), Some(&[3, 65, -8][..]));
        assert_eq!(
            nbt.get_list("entered_nether_pos"),
            Some(&[Tag::Double(10.5), Tag::Double(70.0), Tag::Double(-4.25)][..])
        );
        assert_eq!(
            nbt.get_int_array("raid_omen_position"),
            Some(&[-20, 64, 33][..])
        );
        let vehicle = nbt.get_compound("RootVehicle").expect("RootVehicle");
        assert_eq!(
            vehicle.get_int_array("Attach"),
            Some(&[0x0123_4567, 0x89ab_cdefu32 as i32, 0x0011_2233, 0x4455_6677][..])
        );
        assert_eq!(
            vehicle.get_compound("Entity").and_then(|e| e.get_str("id")),
            Some("minecraft:oak_boat")
        );
    }

    #[test]
    fn the_live_state_keys_round_trip() {
        let save = sample();
        let decoded = PlayerSave::from_nbt(&save.to_nbt()).expect("decodes");
        assert!(decoded.fall_flying);
        assert_eq!(decoded.portal_cooldown, 7);
        assert_eq!(decoded.sleeping_pos, save.sleeping_pos);
        assert_eq!(decoded.entered_nether_pos, save.entered_nether_pos);
        assert_eq!(decoded.raid_omen_position, save.raid_omen_position);
        assert_eq!(decoded.root_vehicle, save.root_vehicle);
    }

    #[test]
    fn an_absent_optional_position_writes_no_key_and_fall_flying_is_always_written() {
        let mut save = sample();
        save.fall_flying = false;
        save.sleeping_pos = None;
        save.entered_nether_pos = None;
        save.raid_omen_position = None;
        save.root_vehicle = None;
        let nbt = save.to_nbt();
        assert_eq!(nbt.get("FallFlying"), Some(&Tag::Byte(0)));
        for key in [
            "sleeping_pos",
            "entered_nether_pos",
            "raid_omen_position",
            "RootVehicle",
        ] {
            assert!(nbt.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn a_save_without_live_state_loads_the_defaults() {
        let mut nbt = sample().to_nbt();
        for key in [
            "FallFlying",
            "PortalCooldown",
            "sleeping_pos",
            "entered_nether_pos",
            "raid_omen_position",
            "RootVehicle",
        ] {
            nbt.remove(key);
        }
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert!(!decoded.fall_flying);
        assert_eq!(decoded.portal_cooldown, 0);
        assert_eq!(decoded.sleeping_pos, None);
        assert_eq!(decoded.entered_nether_pos, None);
        assert_eq!(decoded.raid_omen_position, None);
        assert_eq!(decoded.root_vehicle, None);
    }

    #[test]
    fn a_vehicle_without_an_attach_uuid_or_an_entity_is_ignored() {
        let mut nbt = sample().to_nbt();
        nbt.insert(
            "RootVehicle",
            Compound::new().with("Entity", Compound::new().with("id", "minecraft:oak_boat")),
        );
        assert_eq!(
            PlayerSave::from_nbt(&nbt).expect("decodes").root_vehicle,
            None
        );
        nbt.insert(
            "RootVehicle",
            Compound::new().with("Attach", uuid_tag(uuid::Uuid::nil())),
        );
        assert_eq!(
            PlayerSave::from_nbt(&nbt).expect("decodes").root_vehicle,
            None
        );
    }

    #[test]
    fn air_is_saved_as_a_short_and_reloaded() {
        let nbt = sample().to_nbt();
        assert_eq!(nbt.get("Air"), Some(&Tag::Short(120)));
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.air, 120);
    }

    #[test]
    fn a_save_without_air_loads_full_air() {
        let mut nbt = sample().to_nbt();
        nbt.remove("Air");
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.air, 300);
    }

    #[test]
    fn negative_air_is_saved_and_reloaded() {
        let mut save = sample();
        save.air = -7;
        let decoded = PlayerSave::from_nbt(&save.to_nbt()).expect("decodes");
        assert_eq!(decoded.air, -7);
    }

    #[test]
    fn the_respawn_point_is_saved_under_respawn_like_vanilla() {
        let nbt = sample().to_nbt();
        let respawn = nbt.get_compound("respawn").expect("respawn");
        assert_eq!(respawn.get_str("dimension"), Some("minecraft:overworld"));
        assert_eq!(respawn.get_int_array("pos"), Some(&[12, 70, -4][..]));
        assert_eq!(respawn.get_bool("forced"), Some(false));
        assert_eq!(nbt.get_i32("SleepTimer"), Some(7));
        let mut bare = nbt.clone();
        bare.remove("respawn");
        assert!(
            PlayerSave::from_nbt(&bare)
                .expect("decodes")
                .respawn
                .is_none()
        );
    }

    #[test]
    fn the_credits_flag_is_saved_as_seen_credits_and_defaults_to_unseen() {
        let nbt = sample().to_nbt();
        assert_eq!(nbt.get_bool("seenCredits"), Some(true));
        let mut bare = nbt.clone();
        bare.remove("seenCredits");
        assert!(!PlayerSave::from_nbt(&bare).expect("decodes").seen_credits);
    }

    #[test]
    fn a_save_without_a_dimension_is_in_the_overworld() {
        let mut nbt = sample().to_nbt();
        nbt.remove("Dimension");
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.dimension, Identifier::minecraft("overworld"));
    }

    #[test]
    fn the_ender_chest_items_are_saved_under_ender_items() {
        let nbt = sample().to_nbt();
        let slots: Vec<i64> = nbt
            .get_list("EnderItems")
            .expect("EnderItems")
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(|entry| entry.get_i64("Slot"))
            .collect();
        assert_eq!(slots, vec![3, 26]);
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(
            decoded.ender_items[3].as_ref().map(|s| s.count.get()),
            Some(5)
        );
    }

    #[test]
    fn a_save_without_ender_items_has_an_empty_ender_chest() {
        let mut nbt = sample().to_nbt();
        nbt.remove("EnderItems");
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.ender_items.len(), ENDER_SLOTS);
        assert!(decoded.ender_items.iter().all(Option::is_none));
    }

    #[test]
    fn nbt_uses_the_vanilla_field_names() {
        let nbt = sample().to_nbt();
        let pos = nbt.get_list("Pos").expect("Pos");
        assert_eq!(pos.len(), 3);
        assert_eq!(pos[0].as_f64(), Some(120.5));
        assert_eq!(nbt.get_str("Dimension"), Some("minecraft:the_end"));
        assert_eq!(nbt.get_i32("playerGameType"), Some(1));
        assert_eq!(nbt.get_i32("previousPlayerGameType"), Some(0));
        assert_eq!(nbt.get_i32("XpLevel"), Some(7));
        assert_eq!(nbt.get_i32("foodLevel"), Some(14));
        assert_eq!(nbt.get_i32("SelectedItemSlot"), Some(2));
        let slots: Vec<i64> = nbt
            .get_list("Inventory")
            .expect("Inventory")
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(|entry| entry.get_i64("Slot"))
            .collect();
        assert_eq!(slots, vec![2, 20]);
        let equipment = nbt.get_compound("equipment").expect("equipment");
        assert!(equipment.get_compound("head").is_some());
        assert!(equipment.get_compound("feet").is_some());
        assert!(equipment.get_compound("offhand").is_some());
        assert!(equipment.get_compound("chest").is_none());
    }

    #[test]
    fn missing_position_is_rejected() {
        let mut nbt = sample().to_nbt();
        nbt.remove("Pos");
        assert_eq!(
            PlayerSave::from_nbt(&nbt),
            Err(PlayerDataError::MissingPosition)
        );
    }

    #[test]
    fn position_outside_the_world_is_rejected() {
        let mut nbt = sample().to_nbt();
        nbt.insert(
            "Pos",
            Tag::List(vec![
                Tag::Double(f64::NAN),
                Tag::Double(64.0),
                Tag::Double(0.0),
            ]),
        );
        assert_eq!(
            PlayerSave::from_nbt(&nbt),
            Err(PlayerDataError::InvalidPosition)
        );
        nbt.insert(
            "Pos",
            Tag::List(vec![
                Tag::Double(5.0e9),
                Tag::Double(64.0),
                Tag::Double(0.0),
            ]),
        );
        assert_eq!(
            PlayerSave::from_nbt(&nbt),
            Err(PlayerDataError::InvalidPosition)
        );
    }

    #[test]
    fn only_the_position_is_required() {
        let nbt = Compound::new().with(
            "Pos",
            Tag::List(vec![Tag::Double(1.0), Tag::Double(2.0), Tag::Double(3.0)]),
        );
        let save = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(save.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(save.game_mode, None);
        assert_eq!(save.health, MAX_HEALTH);
        assert_eq!(save.food, FoodData::restore(MAX_FOOD, 5.0, 0.0, 0));
        assert_eq!(save.inventory, Inventory::default());
    }

    #[test]
    fn corrupt_values_fall_back_to_safe_ones() {
        let mut nbt = sample().to_nbt();
        nbt.insert("Health", f64::NAN);
        nbt.insert("foodLevel", 999);
        nbt.insert("XpP", 7.0f32);
        nbt.insert("SelectedItemSlot", 42);
        nbt.insert("playerGameType", 9);
        let save = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(save.health, MAX_HEALTH);
        assert_eq!(save.food.food, MAX_FOOD);
        assert_eq!(save.experience.progress, 1.0);
        assert_eq!(save.inventory.selected_hotbar, 8);
        assert_eq!(save.game_mode, None);
    }

    #[test]
    fn unknown_items_and_slots_are_skipped() {
        let mut nbt = sample().to_nbt();
        nbt.insert(
            "Inventory",
            Tag::List(vec![
                Tag::Compound(
                    Compound::new()
                        .with("Slot", 3i8)
                        .with("id", "minecraft:not_an_item")
                        .with("count", 1),
                ),
                Tag::Compound(
                    Compound::new()
                        .with("Slot", 90i8)
                        .with("id", "minecraft:diamond")
                        .with("count", 1),
                ),
            ]),
        );
        let save = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(save.inventory.get(HOTBAR_START + 3), None);
        assert!(save.inventory.get(HOTBAR_START + 2).is_none());
    }

    #[test]
    fn a_dead_save_is_reported_dead() {
        let mut save = sample();
        save.health = 0.0;
        let decoded = PlayerSave::from_nbt(&save.to_nbt()).expect("decodes");
        assert!(decoded.is_dead());
    }

    #[test]
    fn the_score_is_saved_as_an_int_and_reloaded() {
        let nbt = sample().to_nbt();
        assert_eq!(nbt.get("Score"), Some(&Tag::Int(42)));
        assert_eq!(PlayerSave::from_nbt(&nbt).expect("decodes").score, 42);
    }

    #[test]
    fn a_save_without_a_score_has_a_zero_score() {
        let mut nbt = sample().to_nbt();
        nbt.remove("Score");
        assert_eq!(PlayerSave::from_nbt(&nbt).expect("decodes").score, 0);
    }

    #[test]
    fn attributes_are_saved_as_a_lowercase_list_with_modifiers() {
        let nbt = sample().to_nbt();
        let list = nbt.get_list("attributes").expect("attributes");
        let entry = list[0].as_compound().expect("compound");
        assert_eq!(entry.get_str("id"), Some("minecraft:max_health"));
        assert_eq!(entry.get_f64("base"), Some(30.0));
        let modifier = entry.get_list("modifiers").expect("modifiers")[0]
            .as_compound()
            .expect("compound");
        assert_eq!(modifier.get_str("id"), Some("rspigot:test"));
        assert_eq!(modifier.get_f64("amount"), Some(4.0));
        assert_eq!(modifier.get_str("operation"), Some("add_value"));
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.attributes, sample().attributes);
    }

    fn edit(attribute: &'static str, base: f64, ids: &[&'static str]) -> AttributeInstance {
        AttributeInstance {
            attribute,
            base,
            modifiers: ids
                .iter()
                .map(|id| AttributeModifier {
                    id: std::borrow::Cow::Borrowed(*id),
                    amount: 1.0,
                    operation: AttributeOperation::AddValue,
                })
                .collect(),
        }
    }

    fn default_of(name: &str) -> f64 {
        EntityKind::Player
            .default_attributes()
            .iter()
            .find(|(candidate, _)| *candidate == name)
            .map(|(_, base)| *base)
            .expect("a player attribute")
    }

    #[test]
    fn creative_range_and_enchantment_modifiers_are_never_saved() {
        let edits = vec![
            edit(
                "minecraft:block_interaction_range",
                4.5,
                &["minecraft:creative_mode_block_range"],
            ),
            edit(
                "minecraft:entity_interaction_range",
                3.0,
                &["minecraft:creative_mode_entity_range"],
            ),
            edit(
                "minecraft:movement_speed",
                default_of("minecraft:movement_speed"),
                &["minecraft:enchantment.soul_speed"],
            ),
            edit(
                "minecraft:max_health",
                30.0,
                &["minecraft:enchantment.soul_speed", "rspigot:kept"],
            ),
            edit("minecraft:armor", 5.0, &[]),
        ];
        let saved = saved_attributes(&edits);
        assert_eq!(
            saved,
            vec![
                edit("minecraft:max_health", 30.0, &["rspigot:kept"]),
                edit("minecraft:armor", 5.0, &[]),
            ]
        );
    }

    #[test]
    fn the_last_death_location_is_saved_as_a_global_pos() {
        let nbt = sample().to_nbt();
        let death = nbt.get_compound("LastDeathLocation").expect("location");
        assert_eq!(death.get_str("dimension"), Some("minecraft:the_nether"));
        assert_eq!(death.get_int_array("pos"), Some(&[1, 64, -3][..]));
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.last_death, sample().last_death);
        let mut bare = nbt.clone();
        bare.remove("LastDeathLocation");
        assert_eq!(
            PlayerSave::from_nbt(&bare).expect("decodes").last_death,
            None
        );
    }

    #[test]
    fn abilities_write_the_seven_vanilla_keys() {
        let nbt = sample().to_nbt();
        let abilities = nbt.get_compound("abilities").expect("abilities");
        assert_eq!(abilities.get_bool("invulnerable"), Some(true));
        assert_eq!(abilities.get_bool("flying"), Some(true));
        assert_eq!(abilities.get_bool("mayfly"), Some(true));
        assert_eq!(abilities.get_bool("instabuild"), Some(true));
        assert_eq!(abilities.get_bool("mayBuild"), Some(true));
        assert_eq!(abilities.get("flySpeed"), Some(&Tag::Float(0.1)));
        assert_eq!(abilities.get("walkSpeed"), Some(&Tag::Float(0.2)));
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.fly_speed, 0.1);
        assert_eq!(decoded.walk_speed, 0.2);
    }

    #[test]
    fn may_build_is_off_in_adventure_and_spectator() {
        for (mode, expected) in [
            (GameMode::Adventure, false),
            (GameMode::Spectator, false),
            (GameMode::Survival, true),
        ] {
            let mut save = sample();
            save.game_mode = Some(mode);
            let nbt = save.to_nbt();
            let abilities = nbt.get_compound("abilities").expect("abilities");
            assert_eq!(abilities.get_bool("mayBuild"), Some(expected));
        }
    }

    #[test]
    fn a_save_without_ability_speeds_uses_the_vanilla_defaults() {
        let mut nbt = sample().to_nbt();
        nbt.insert("abilities", Compound::new().with("flying", true));
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.fly_speed, 0.05);
        assert_eq!(decoded.walk_speed, 0.1);
        assert!(decoded.flying);
    }

    #[test]
    fn the_bukkit_compound_keeps_first_played_last_played_and_the_name() {
        let nbt = sample().to_nbt();
        let bukkit = nbt.get_compound("bukkit").expect("bukkit");
        assert_eq!(
            bukkit.get("firstPlayed"),
            Some(&Tag::Long(1_700_000_000_000))
        );
        assert_eq!(
            bukkit.get("lastPlayed"),
            Some(&Tag::Long(1_700_000_500_000))
        );
        assert_eq!(bukkit.get_str("lastKnownName"), Some("Alice"));
    }

    #[test]
    fn a_save_without_bukkit_has_no_first_played() {
        let mut nbt = sample().to_nbt();
        nbt.remove("bukkit");
        let decoded = PlayerSave::from_nbt(&nbt).expect("decodes");
        assert_eq!(decoded.first_played_ms, None);
        assert_eq!(decoded.last_played_ms, 0);
        assert_eq!(decoded.last_known_name, "");
    }
}
