use std::net::IpAddr;

use rspigot_domain::effect::ActiveEffects;
use rspigot_domain::item::Inventory;
use rspigot_domain::menu::InventoryMenu;
use rspigot_domain::player::{ClientSettings, GameMode, GameProfile, PlayerId};
use rspigot_domain::{EntityId, Rotation, Vec3};
use rustc_hash::FxHashSet;

use crate::bow::UsingItem;
use crate::containers::OpenMenu;
use crate::drops::DropLimits;
use crate::events::Abilities;
use crate::health::Vitals;
use crate::plugins::PluginMenu;
use crate::streaming::ChunkStreamer;

pub struct Player<L> {
    pub id: PlayerId,
    pub profile: GameProfile,
    pub link: L,
    pub address: IpAddr,
    pub session: u64,
    pub entity_id: EntityId,
    pub position: Vec3,
    pub rotation: Rotation,
    pub on_ground: bool,
    pub dim: crate::world_state::DimensionKey,
    pub game_mode: GameMode,
    pub previous_game_mode: Option<GameMode>,
    pub inventory: Inventory,
    pub inventory_state: i32,
    pub menu: InventoryMenu,
    pub(crate) drops: DropLimits,
    pub settings: ClientSettings,
    pub streamer: ChunkStreamer,
    pub pending_teleport: Option<i32>,
    pub teleport_counter: i32,
    pub sneaking: bool,
    pub sprinting: bool,
    pub flying: bool,
    pub allow_flight: Option<bool>,
    pub fly_speed: f32,
    pub walk_speed: f32,
    pub latency: i32,
    pub chat_session: Option<crate::events::ChatSessionKey>,
    pub chat: rspigot_domain::chat_chain::ChatState,
    pub(crate) chat_index: i32,
    pub client_brand: Option<String>,
    pub channels: std::collections::BTreeSet<String>,
    pub tracked: FxHashSet<EntityId>,
    pub view: crate::player_view::PlayerView,
    pub loaded: bool,
    pub operator: bool,
    pub last_action: u64,
    pub op_level: u8,
    pub tags: Vec<String>,
    pub attribute_edits: Vec<rspigot_domain::entity::living::AttributeInstance>,
    pub effects: ActiveEffects,
    pub vitals: Vitals,
    pub known_movement: Vec3,
    pub portal_cooldown: i32,
    pub(crate) cooldowns: rustc_hash::FxHashMap<String, u64>,
    pub seen_credits: bool,
    pub recipe_book: crate::recipe_book::RecipeBook,
    pub stats: crate::stats::PlayerStats,
    pub advancements: crate::advancements::PlayerAdvancements,
    pub won_game: bool,
    pub moved_this_tick: bool,
    pub using_item: Option<UsingItem>,
    pub(crate) spin: Option<crate::trident::SpinAttack>,
    pub(crate) fall_flying: bool,
    pub(crate) fall_fly_ticks: i32,
    pub(crate) fishing: Option<rspigot_domain::EntityId>,
    pub(crate) open_menu: Option<OpenMenu>,
    pub(crate) plugin_menu: Option<PluginMenu>,
    pub(crate) window_counter: u8,
    pub(crate) inventory_ids: [u64; 2],
    pub ender_items: Vec<rspigot_domain::item::Slot>,
    pub kick_leave_message: Option<String>,
    pub last_input: crate::events::InputState,
    pub(crate) mining: Option<crate::plugins::Mining>,
    pub(crate) delayed_destroy: Option<crate::plugins::Mining>,
    pub(crate) use_memo: Option<crate::plugins::UseMemo>,
    pub sleeping: Option<rspigot_domain::BlockPos>,
    pub display_name: Option<String>,
    pub tab_name: Option<rspigot_domain::text::Component>,
    pub sleep_counter: i32,
    pub first_played_ms: i64,
    pub(crate) waking: bool,
    pub respawn: Option<rspigot_domain::bed::RespawnConfig>,
    pub meta: rspigot_domain::meta::Metadata,
    pub volatile_meta: rspigot_domain::meta::Metadata,
    pub(crate) motion: crate::player_movement::MoveState,
    pub(crate) shoulders: crate::shoulder::Shoulders,
    pub(crate) rights: crate::permissions::RightsCache,
}

impl<L> Player<L> {
    pub fn permission_level(&self) -> u8 {
        if self.operator { self.op_level } else { 0 }
    }

    pub fn name(&self) -> &str {
        &self.profile.name
    }

    pub fn abilities(&self) -> Abilities {
        Abilities {
            invulnerable: matches!(self.game_mode, GameMode::Creative | GameMode::Spectator),
            flying: self.flying || self.game_mode == GameMode::Spectator,
            may_fly: self.allow_flight.unwrap_or(self.game_mode.can_fly()),
            instant_build: self.game_mode == GameMode::Creative,
            fly_speed: self.fly_speed,
            walk_speed: self.walk_speed,
        }
    }

    pub fn next_teleport_id(&mut self) -> i32 {
        self.motion.first_good = None;
        self.motion.rate.reset();
        self.teleport_counter = self.teleport_counter.wrapping_add(1);
        self.pending_teleport = Some(self.teleport_counter);
        self.teleport_counter
    }

    pub fn next_inventory_state(&mut self) -> i32 {
        self.inventory_state = self.inventory_state.wrapping_add(1) & 0x7FFF;
        self.inventory_state
    }

    pub fn shared_flags(&self) -> i8 {
        let mut flags = 0i8;
        if self.vitals.fire_ticks > 0
            && self.game_mode != rspigot_domain::player::GameMode::Spectator
        {
            flags |= 0x01;
        }
        if self.sneaking {
            flags |= 0x02;
        }
        if self.sprinting {
            flags |= 0x08;
        }
        if self.motion.swimming {
            flags |= 0x10;
        }
        if self.effects.has("minecraft:invisibility") {
            flags |= 0x20;
        }
        if self.effects.has("minecraft:glowing") {
            flags |= 0x40;
        }
        if self.fall_flying {
            flags |= 0x80u8 as i8;
        }
        flags
    }

    pub fn eye_position(&self) -> Vec3 {
        Vec3::new(
            self.position.x,
            self.position.y + self.eye_height(),
            self.position.z,
        )
    }

    pub fn pose_input(&self, passenger: bool) -> rspigot_domain::movement::PoseInput {
        rspigot_domain::movement::PoseInput {
            fall_flying: self.fall_flying,
            sleeping: self.sleeping.is_some(),
            swimming: self.motion.swimming,
            spin_attack: self.spin.is_some(),
            sneaking: self.sneaking,
            flying: self.flying || self.game_mode == GameMode::Spectator,
            spectator: self.game_mode == GameMode::Spectator,
            passenger,
        }
    }

    pub fn pose(&self) -> rspigot_domain::entity::Pose {
        self.motion
            .squeeze
            .unwrap_or_else(|| rspigot_domain::movement::wanted_pose(&self.pose_input(false)))
    }

    pub fn eye_height(&self) -> f64 {
        rspigot_domain::movement::dimensions(self.pose()).1
    }

    pub fn height(&self) -> f64 {
        rspigot_domain::movement::dimensions(self.pose()).0
    }
}
