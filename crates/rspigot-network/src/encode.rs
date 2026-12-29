use std::borrow::Cow;
use std::time::Instant;

use crate::absence::{Absence, absence};
use crate::book;
use bytes::Bytes;
use rspigot_core::commands::{
    ArgumentParser as CoreParser, CommandNodeKind as CoreNodeKind, CommandTree,
};
use rspigot_core::events::{
    Abilities, Animation, ClientEvent, EntityKind, EntityStatus, EquipmentSlot as CoreSlot,
    GameEvent as CoreGameEvent, Hand, MetadataValue, MoveDelta, Movement, PlayerListEntry,
    Pose as CorePose, PositionPath as CorePath, SoundSource as CoreSoundSource, SpawnInfo,
    StateKind, SwingStyle, VariantKind,
};
use rspigot_data::variants::VariantFamily;
use rspigot_domain::bed::bed_of;
use rspigot_domain::boss_event::{
    BossColor as DomainBossColor, BossOverlay as DomainBossOverlay, BossUpdate,
};
use rspigot_domain::chat_chain::MessageSignature as DomainSignature;
use rspigot_domain::chunk::{
    ChunkColumn, HeightmapKind as DomainHeightmap, LightArray as DomainLight, SECTION_VOLUME,
};
use rspigot_domain::effect::{AttributeOperation, AttributeState, EffectInstance};
use rspigot_domain::entity::ParticleSetting;
use rspigot_domain::entity::decor::INTERACTION_WIDTH;
use rspigot_domain::entity::trading::{ItemCost, MerchantOffer};
use rspigot_domain::item::{ItemStack, Slot};
use rspigot_domain::particle::{ParticleData, VibrationTarget};
use rspigot_domain::player::GameMode as DomainGameMode;
use rspigot_domain::scoreboard::{
    NumberFormat as DomainNumberFormat, ObjectiveView, ScoreboardMessage, TeamOp, TeamView,
};
use rspigot_domain::world::Difficulty as DomainDifficulty;
use rspigot_domain::{BlockPos, ChunkPos, EntityId, Rotation, Vec3};
use rspigot_protocol::codec::{Angle, Position};
use rspigot_protocol::frame::{Compression, build_frame};
use rspigot_protocol::play::boss::{
    BossColor as WireBossColor, BossOperation, BossOverlay as WireBossOverlay,
};
use rspigot_protocol::play::chat::{
    ChatSession as WireChatSession, ChatTypeBound, FilterMask, MessageSignature as WireSignature,
    PackedSignature, SignedMessageBody,
};
use rspigot_protocol::play::chunk::{
    BlockEntityInfo, ChunkSection as WireSection, Heightmap as WireHeightmap,
    HeightmapKind as WireHeightmap2, LevelChunkData, LightData, PaletteStrategy,
    PalettedContainer as WireContainer, write_sections,
};
use rspigot_protocol::play::clientbound as cb;
use rspigot_protocol::play::commands::{
    ArgumentParser as WireParser, CommandNode as WireNode, CommandNodeKind as WireNodeKind,
    SimpleParser, StringKind, Suggestion, parser,
};
use rspigot_protocol::play::effect::{FLAG_AMBIENT, FLAG_BLEND, FLAG_SHOW_ICON, FLAG_VISIBLE};
use rspigot_protocol::play::entity::{
    AddEntityMotion, AttributeModifier as WireModifier, AttributeOperation as WireOperation,
    AttributeSnapshot, DeltaStep, EquipmentSlot as WireSlot, PositionPath, PositionStep,
    SwingAnimationStyle, SwingAnimationType, VecDelta,
};
use rspigot_protocol::play::inventory::{RecipePropertySet, SlotDisplay, StonecutterEntry};
use rspigot_protocol::play::metadata::{
    EntityDataItem, EntityDataValue, EnumState, RegistryVariant,
};
use rspigot_protocol::play::player::{CommonPlayerSpawnInfo, PlayerInfoActions, PlayerInfoEntry};
use rspigot_protocol::play::scoreboard::{
    NumberFormat as WireNumberFormat, OBJECTIVE_ADD, OBJECTIVE_CHANGE, OBJECTIVE_REMOVE,
    ObjectiveDetails, TEAM_ADD, TEAM_CHANGE, TEAM_JOIN, TEAM_LEAVE, TEAM_REMOVE, TeamParameters,
};
use rspigot_protocol::play::slot::{
    ComponentValue, DataComponentPatch, ItemStack as WireStack, ItemStackTemplate,
};
use rspigot_protocol::play::types::HolderSet;
use rspigot_protocol::play::types::{
    ByteBitSet, ChunkPos as WireChunkPos, Difficulty as WireDifficulty, Direction as WireDirection,
    GameMode as WireGameMode, GlobalPos, Hand as WireHand, Holder, LpVec3, Pose as WirePose,
    PositionMoveRotation, Relatives, SoundSource as WireSoundSource, Vec3 as WireVec3,
};
use rspigot_protocol::play::wire::write_var;
use rspigot_protocol::play::world::{ClockState, ClockUpdate, GameEventKind};
use rspigot_protocol::types::{ProfileProperty, Text};
use rspigot_protocol::{AbsentPacket, Encode, Packet, PacketKind, Protocol, write_packet};
use rspigot_versions::{Ids, StaticRegistry};

use crate::registry::{client_id, client_index, client_state, reference_index, reference_name};

use crate::cache::ChunkPacketCache;
use crate::connection::{ConnectionError, PacketWriter};
use crate::signature_cache::SignatureCache;
use crate::text::to_nbt;

pub trait PacketSink {
    fn protocol(&self) -> Protocol;
    fn queue<P: Encode + ?Sized>(
        &mut self,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError>;
    fn queue_prebuilt(&mut self, frame: &[u8]);
}

impl PacketSink for PacketWriter {
    fn protocol(&self) -> Protocol {
        self.protocol
    }

    fn queue<P: Encode + ?Sized>(
        &mut self,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError> {
        PacketWriter::queue(self, kind, packet)
    }

    fn queue_prebuilt(&mut self, frame: &[u8]) {
        PacketWriter::queue_prebuilt(self, frame);
    }
}

pub struct Encoder {
    online_mode: bool,
    signatures: SignatureCache,
    chat_index: i32,
    player: Option<EntityId>,
}

fn position(pos: BlockPos) -> Position {
    Position {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    }
}

fn wire_vec(v: Vec3) -> WireVec3 {
    WireVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

fn dialog_tag(dialog: &rspigot_domain::dialog::Dialog) -> rspigot_nbt::Tag {
    use rspigot_nbt::{Compound, Tag};

    let body: Vec<Tag> = dialog
        .body
        .iter()
        .map(|line| {
            Tag::Compound(
                Compound::new()
                    .with("type", "minecraft:plain_message")
                    .with("contents", text(line).0),
            )
        })
        .collect();
    let inputs: Vec<Tag> = dialog
        .inputs
        .iter()
        .map(|input| {
            let mut control = Compound::new()
                .with("type", "minecraft:text")
                .with("key", input.key.as_str())
                .with("label", text(&input.label).0)
                .with("initial", input.initial.as_str())
                .with(
                    "max_length",
                    i32::try_from(input.max_length).unwrap_or(i32::MAX),
                );
            if input.multiline {
                control.insert("multiline", Compound::new());
            }
            Tag::Compound(control)
        })
        .collect();
    let actions: Vec<Tag> = dialog
        .buttons
        .iter()
        .map(|button| {
            Tag::Compound(
                Compound::new().with("label", text(&button.label).0).with(
                    "action",
                    Compound::new()
                        .with("type", "minecraft:dynamic/custom")
                        .with("id", button.id.to_string()),
                ),
            )
        })
        .collect();
    let mut root = Compound::new()
        .with("type", "minecraft:multi_action")
        .with("title", text(&dialog.title).0)
        .with("can_close_with_escape", dialog.can_close_with_escape)
        .with("actions", Tag::List(actions));
    if !body.is_empty() {
        root.insert("body", Tag::List(body));
    }
    if !inputs.is_empty() {
        root.insert("inputs", Tag::List(inputs));
    }
    Tag::Compound(root)
}

fn text(component: &rspigot_domain::text::Component) -> Text {
    Text(to_nbt(component))
}

fn chat_bound(name: &rspigot_domain::text::Component) -> ChatTypeBound {
    chat_bound_of(rspigot_core::events::ChatKind::Chat, name, None)
}

fn chat_bound_of(
    kind: rspigot_core::events::ChatKind,
    name: &rspigot_domain::text::Component,
    target: Option<&rspigot_domain::text::Component>,
) -> ChatTypeBound {
    let chat = rspigot_data::registries::synced_index("minecraft:chat_type", kind.key())
        .map_or(0, |id| id as i32);
    ChatTypeBound {
        chat_type: Holder::Reference(chat),
        name: text(name),
        target_name: target.map(text),
    }
}

fn waypoint_packet(
    packet: &rspigot_core::waypoints::WaypointPacket,
) -> rspigot_protocol::play::waypoint::TrackedWaypoint {
    use rspigot_core::waypoints::{WaypointData as Core, WaypointOperation as Op};
    use rspigot_protocol::play::waypoint::{
        TrackedWaypoint, WaypointData, WaypointKey, WaypointOperation,
    };
    TrackedWaypoint {
        operation: match packet.operation {
            Op::Track => WaypointOperation::Track,
            Op::Untrack => WaypointOperation::Untrack,
            Op::Update => WaypointOperation::Update,
        },
        key: WaypointKey::Uuid(packet.id),
        style: rspigot_protocol::common::Identifier::parse(&packet.icon.style.to_string())
            .unwrap_or_else(|_| {
                rspigot_protocol::common::Identifier::parse("minecraft:default")
                    .unwrap_or_else(|_| unreachable!())
            }),
        color: packet.icon.color,
        data: match packet.data {
            None => WaypointData::Empty,
            Some(Core::Vec3i(x, y, z)) => WaypointData::Vec3i(x, y, z),
            Some(Core::Chunk(x, z)) => WaypointData::Chunk(x, z),
            Some(Core::Azimuth(angle)) => WaypointData::Azimuth(angle),
        },
    }
}

fn number_format_packet(format: &DomainNumberFormat) -> WireNumberFormat {
    match format {
        DomainNumberFormat::Blank => WireNumberFormat::Blank,
        DomainNumberFormat::Fixed(component) => WireNumberFormat::Fixed(text(component)),
        DomainNumberFormat::Styled(style) => {
            let mut carrier = rspigot_domain::text::Component::text("");
            carrier.style = style.clone();
            WireNumberFormat::Styled(text(&carrier))
        }
    }
}

fn objective_packet(view: &ObjectiveView, method: u8) -> cb::SetObjective {
    cb::SetObjective {
        name: view.name.clone(),
        method,
        details: Some(ObjectiveDetails {
            display_name: text(&view.display_name),
            render_type: view.render_type.id(),
            number_format: view.number_format.as_ref().map(number_format_packet),
        }),
    }
}

fn team_packet(name: &str, op: &TeamOp) -> cb::SetPlayerTeam {
    let parameters = |view: &TeamView| TeamParameters {
        display_name: text(&view.display_name),
        prefix: text(&view.prefix),
        suffix: text(&view.suffix),
        nametag_visibility: view.nametag_visibility.id(),
        collision_rule: view.collision_rule.id(),
        color: view.color.map(|color| color as i32),
        options: view.options,
    };
    let (method, parameters, players) = match op {
        TeamOp::Add { view, members } => (TEAM_ADD, Some(parameters(view)), members.clone()),
        TeamOp::Modify(view) => (TEAM_CHANGE, Some(parameters(view)), Vec::new()),
        TeamOp::Remove => (TEAM_REMOVE, None, Vec::new()),
        TeamOp::Join(players) => (TEAM_JOIN, None, players.clone()),
        TeamOp::Leave(players) => (TEAM_LEAVE, None, players.clone()),
    };
    cb::SetPlayerTeam {
        name: name.to_owned(),
        method,
        parameters,
        players,
    }
}

fn boss_color(color: DomainBossColor) -> WireBossColor {
    match color {
        DomainBossColor::Pink => WireBossColor::Pink,
        DomainBossColor::Blue => WireBossColor::Blue,
        DomainBossColor::Red => WireBossColor::Red,
        DomainBossColor::Green => WireBossColor::Green,
        DomainBossColor::Yellow => WireBossColor::Yellow,
        DomainBossColor::Purple => WireBossColor::Purple,
        DomainBossColor::White => WireBossColor::White,
    }
}

fn boss_overlay(overlay: DomainBossOverlay) -> WireBossOverlay {
    match overlay {
        DomainBossOverlay::Progress => WireBossOverlay::Progress,
        DomainBossOverlay::Notched6 => WireBossOverlay::Notched6,
        DomainBossOverlay::Notched10 => WireBossOverlay::Notched10,
        DomainBossOverlay::Notched12 => WireBossOverlay::Notched12,
        DomainBossOverlay::Notched20 => WireBossOverlay::Notched20,
    }
}

fn boss_operation(update: &BossUpdate) -> BossOperation {
    match update {
        BossUpdate::Add {
            name,
            progress,
            color,
            overlay,
            flags,
        } => BossOperation::Add {
            name: text(name),
            progress: *progress,
            color: boss_color(*color),
            overlay: boss_overlay(*overlay),
            flags: flags.bits(),
        },
        BossUpdate::Remove => BossOperation::Remove,
        BossUpdate::Progress(progress) => BossOperation::UpdateProgress(*progress),
        BossUpdate::Name(name) => BossOperation::UpdateName(text(name)),
        BossUpdate::Style { color, overlay } => BossOperation::UpdateStyle {
            color: boss_color(*color),
            overlay: boss_overlay(*overlay),
        },
        BossUpdate::Properties(flags) => BossOperation::UpdateProperties(flags.bits()),
    }
}

fn game_mode(mode: DomainGameMode) -> WireGameMode {
    match mode {
        DomainGameMode::Survival => WireGameMode::Survival,
        DomainGameMode::Creative => WireGameMode::Creative,
        DomainGameMode::Adventure => WireGameMode::Adventure,
        DomainGameMode::Spectator => WireGameMode::Spectator,
    }
}

fn difficulty(d: DomainDifficulty) -> WireDifficulty {
    match d {
        DomainDifficulty::Peaceful => WireDifficulty::Peaceful,
        DomainDifficulty::Easy => WireDifficulty::Easy,
        DomainDifficulty::Normal => WireDifficulty::Normal,
        DomainDifficulty::Hard => WireDifficulty::Hard,
    }
}

pub fn update_recipes(ids: Ids) -> cb::UpdateRecipes {
    let plugin = rspigot_domain::plugin_recipes::published().unwrap_or_default();
    update_recipes_with(ids, &plugin)
}

fn stonecutter_entry(
    ids: Ids,
    ingredient: rspigot_items::ItemSet,
    result: rspigot_items::ItemId,
    count: u8,
) -> StonecutterEntry {
    StonecutterEntry {
        input: HolderSet::Ids(
            ingredient
                .items()
                .iter()
                .map(|item| client_id(ids, StaticRegistry::Item, i32::from(item.0)))
                .collect(),
        ),
        display: SlotDisplay::ItemStack(ItemStackTemplate {
            item: client_id(ids, StaticRegistry::Item, i32::from(result.0)),
            count: i32::from(count),
            components: DataComponentPatch::EMPTY,
        }),
    }
}

pub fn update_recipes_with(
    ids: Ids,
    plugin: &rspigot_domain::plugin_recipes::PluginRecipes,
) -> cb::UpdateRecipes {
    cb::UpdateRecipes {
        property_sets: rspigot_domain::recipes::merged_property_sets(plugin)
            .into_iter()
            .map(|(key, items)| RecipePropertySet {
                key: key.to_owned(),
                items: items
                    .into_iter()
                    .map(|item| client_id(ids, StaticRegistry::Item, i32::from(item)))
                    .collect(),
            })
            .collect(),
        stonecutter: rspigot_domain::stonecutting::recipes()
            .iter()
            .map(|cut| stonecutter_entry(ids, cut.ingredient, cut.result.id(), cut.count))
            .chain(plugin.iter().filter_map(|recipe| match &recipe.body {
                rspigot_domain::plugin_recipes::Body::Stonecutting { ingredient } => {
                    Some(stonecutter_entry(
                        ids,
                        *ingredient,
                        recipe.result.item,
                        recipe.result.count.get(),
                    ))
                }
                _ => None,
            }))
            .collect(),
    }
}

fn component_value(ids: Ids, name: &str, value: &rspigot_nbt::Tag) -> Option<ComponentValue> {
    crate::components::encode_value(ids, name, value)
}

fn trade_cost(ids: Ids, cost: &ItemCost) -> cb::TradeCost {
    cb::TradeCost {
        item: client_id(ids, StaticRegistry::Item, i32::from(cost.item.0)),
        count: cost.count,
        components: cost
            .components
            .iter()
            .filter_map(|(name, value)| component_value(ids, name, value))
            .collect(),
    }
}

fn trade_offer(ids: Ids, offer: &MerchantOffer) -> cb::TradeOffer {
    cb::TradeOffer {
        cost_a: trade_cost(ids, &offer.cost_a),
        result: stack(ids, &Some(offer.result.clone())),
        cost_b: offer.cost_b.as_ref().map(|cost| trade_cost(ids, cost)),
        out_of_stock: offer.is_out_of_stock(),
        uses: offer.uses,
        max_uses: offer.max_uses,
        xp: offer.xp,
        special_price: offer.special_price_diff,
        price_multiplier: offer.price_multiplier,
        demand: offer.demand,
    }
}

pub fn stack(ids: Ids, slot: &Slot) -> WireStack {
    match slot {
        Some(ItemStack {
            item,
            count,
            components,
        }) => {
            let mut wire = WireStack::new(
                client_id(ids, StaticRegistry::Item, i32::from(item.0)),
                i32::from(count.get()),
            );
            wire.components =
                crate::components::encode_item_components(ids, i32::from(item.0), components);
            wire
        }
        None => WireStack::EMPTY,
    }
}

const DIMENSION_TYPE_REGISTRY: &str = "minecraft:dimension_type";

fn dimension_type_index(name: &str) -> i32 {
    if let Some(id) = rspigot_data::registries::dimension_type_id(name) {
        return id as i32;
    }
    let vanilla = rspigot_data::registries::SYNCED
        .iter()
        .find(|registry| registry.id == DIMENSION_TYPE_REGISTRY)
        .map_or(&[][..], |registry| registry.entries);
    let Some(overlay) = rspigot_core::pack_data::registry_overlay::published() else {
        return 0;
    };
    overlay
        .entries(DIMENSION_TYPE_REGISTRY)
        .iter()
        .filter(|entry| !vanilla.contains(&entry.id.as_str()))
        .position(|entry| entry.id == name)
        .map_or(0, |position| (vanilla.len() + position) as i32)
}

fn spawn_info(spawn: &SpawnInfo) -> CommonPlayerSpawnInfo {
    CommonPlayerSpawnInfo {
        dimension_type: dimension_type_index(spawn.dimension.dimension_type.as_str()),
        dimension: spawn.dimension.key.to_string(),
        seed: spawn.hashed_seed,
        game_mode: game_mode(spawn.game_mode),
        previous_game_mode: spawn.previous_game_mode.map(game_mode),
        is_debug: spawn.is_debug,
        is_flat: spawn.is_flat,
        last_death_location: spawn
            .death_location
            .as_ref()
            .map(|(dimension, pos)| GlobalPos {
                dimension: dimension.to_string(),
                pos: position(*pos),
            }),
        portal_cooldown: spawn.portal_cooldown,
        sea_level: spawn.dimension.sea_level,
    }
}

fn info_entry(entry: &PlayerListEntry) -> PlayerInfoEntry {
    PlayerInfoEntry {
        profile_id: entry.profile.id.0,
        name: entry.profile.name.clone(),
        properties: entry
            .profile
            .properties
            .iter()
            .map(|p| ProfileProperty {
                name: p.name.clone(),
                value: p.value.clone(),
                signature: p.signature.clone(),
            })
            .collect(),
        chat_session: None,
        game_mode: game_mode(entry.game_mode),
        listed: entry.listed,
        latency: entry.latency_ms,
        display_name: entry.display_name.as_ref().map(text),
        list_order: entry.list_order,
        show_hat: entry.show_hat,
    }
}

fn abilities(a: &Abilities) -> cb::PlayerAbilities {
    cb::PlayerAbilities {
        invulnerable: a.invulnerable,
        flying: a.flying,
        can_fly: a.may_fly,
        instabuild: a.instant_build,
        flying_speed: a.fly_speed,
        walking_speed: a.walk_speed,
    }
}

fn entity_type_reference(kind: EntityKind) -> Option<i32> {
    let name = match kind {
        EntityKind::Player => "minecraft:player",
        EntityKind::Item => "minecraft:item",
        EntityKind::FallingBlock => "minecraft:falling_block",
        EntityKind::Other(id) => return Some(i32::from(id)),
    };
    reference_index(StaticRegistry::EntityType, name)
}

fn entity_type(ids: Ids, kind: EntityKind) -> i32 {
    let name = match kind {
        EntityKind::Player => "minecraft:player",
        EntityKind::Item => "minecraft:item",
        EntityKind::FallingBlock => "minecraft:falling_block",
        EntityKind::Other(id) => {
            return client_id(ids, StaticRegistry::EntityType, i32::from(id));
        }
    };
    client_index(ids, StaticRegistry::EntityType, name).unwrap_or(0)
}

fn look_anchor(
    anchor: rspigot_core::events::LookAnchor,
) -> rspigot_protocol::play::gaps::EntityAnchor {
    match anchor {
        rspigot_core::events::LookAnchor::Feet => rspigot_protocol::play::gaps::EntityAnchor::Feet,
        rspigot_core::events::LookAnchor::Eyes => rspigot_protocol::play::gaps::EntityAnchor::Eyes,
    }
}

fn sound_source(source: CoreSoundSource) -> WireSoundSource {
    match source {
        CoreSoundSource::Master => WireSoundSource::Master,
        CoreSoundSource::Music => WireSoundSource::Music,
        CoreSoundSource::Records => WireSoundSource::Records,
        CoreSoundSource::Weather => WireSoundSource::Weather,
        CoreSoundSource::Blocks => WireSoundSource::Blocks,
        CoreSoundSource::Hostile => WireSoundSource::Hostile,
        CoreSoundSource::Neutral => WireSoundSource::Neutral,
        CoreSoundSource::Players => WireSoundSource::Players,
        CoreSoundSource::Ambient => WireSoundSource::Ambient,
        CoreSoundSource::Voice => WireSoundSource::Voice,
        CoreSoundSource::Ui => WireSoundSource::Ui,
    }
}

fn equipment_break_event(slot: CoreSlot) -> i8 {
    match slot {
        CoreSlot::MainHand => 47,
        CoreSlot::OffHand => 48,
        CoreSlot::Head => 49,
        CoreSlot::Chest => 50,
        CoreSlot::Legs => 51,
        CoreSlot::Feet => 52,
        CoreSlot::Body => 65,
        CoreSlot::Saddle => 68,
    }
}

fn direction_of(index: u8) -> WireDirection {
    match index {
        0 => WireDirection::Down,
        1 => WireDirection::Up,
        2 => WireDirection::North,
        3 => WireDirection::South,
        4 => WireDirection::West,
        _ => WireDirection::East,
    }
}

fn pose(p: CorePose) -> WirePose {
    match p {
        CorePose::Standing => WirePose::Standing,
        CorePose::FallFlying => WirePose::FallFlying,
        CorePose::Sleeping => WirePose::Sleeping,
        CorePose::Swimming => WirePose::Swimming,
        CorePose::SpinAttack => WirePose::SpinAttack,
        CorePose::Crouching => WirePose::Crouching,
        CorePose::LongJumping => WirePose::LongJumping,
        CorePose::Dying => WirePose::Dying,
        CorePose::Croaking => WirePose::Croaking,
        CorePose::UsingTongue => WirePose::UsingTongue,
        CorePose::Sitting => WirePose::Sitting,
        CorePose::Roaring => WirePose::Roaring,
        CorePose::Sniffing => WirePose::Sniffing,
        CorePose::Emerging => WirePose::Emerging,
        CorePose::Digging => WirePose::Digging,
        CorePose::Sliding => WirePose::Sliding,
        CorePose::Shooting => WirePose::Shooting,
        CorePose::Inhaling => WirePose::Inhaling,
    }
}

fn equipment_slot(slot: CoreSlot) -> WireSlot {
    match slot {
        CoreSlot::MainHand => WireSlot::MainHand,
        CoreSlot::OffHand => WireSlot::OffHand,
        CoreSlot::Feet => WireSlot::Feet,
        CoreSlot::Legs => WireSlot::Legs,
        CoreSlot::Chest => WireSlot::Chest,
        CoreSlot::Head => WireSlot::Head,
        CoreSlot::Body => WireSlot::Body,
        CoreSlot::Saddle => WireSlot::Saddle,
    }
}

fn simple(id: i32) -> WireParser {
    SimpleParser::new(id).map_or(
        WireParser::String(StringKind::SingleWord),
        WireParser::Simple,
    )
}

fn parser(p: &CoreParser) -> WireParser {
    match p {
        CoreParser::Bool => simple(parser::BOOL),
        CoreParser::Integer { min, max } => WireParser::Integer {
            min: *min,
            max: *max,
        },
        CoreParser::Float { min, max } => WireParser::Float {
            min: *min,
            max: *max,
        },
        CoreParser::Double { min, max } => WireParser::Double {
            min: *min,
            max: *max,
        },
        CoreParser::Word => WireParser::String(StringKind::SingleWord),
        CoreParser::QuotedString => WireParser::String(StringKind::QuotablePhrase),
        CoreParser::GreedyString => WireParser::String(StringKind::GreedyPhrase),
        CoreParser::Entity {
            single,
            players_only,
        } => WireParser::Entity {
            single: *single,
            players_only: *players_only,
        },
        CoreParser::GameProfile => simple(parser::GAME_PROFILE),
        CoreParser::BlockPos => simple(parser::BLOCK_POS),
        CoreParser::Vec3 => simple(parser::VEC3),
        CoreParser::BlockState => simple(parser::BLOCK_STATE),
        CoreParser::ItemStack => simple(parser::ITEM_STACK),
        CoreParser::Message => simple(parser::MESSAGE),
        CoreParser::Time { min } => WireParser::Time { min: *min },
        CoreParser::GameMode => simple(parser::GAMEMODE),
        CoreParser::Dimension => simple(parser::DIMENSION),
        CoreParser::ResourceLocation => simple(parser::RESOURCE_LOCATION),
        CoreParser::Resource { registry } => WireParser::Resource {
            registry: registry.clone(),
        },
        CoreParser::NbtCompoundTag => simple(parser::NBT_COMPOUND_TAG),
        CoreParser::ScoreHolder { multiple } => WireParser::ScoreHolder {
            multiple: *multiple,
        },
        CoreParser::ResourceOrTag { registry } => WireParser::ResourceOrTag {
            registry: registry.clone(),
        },
        CoreParser::ResourceKey { registry } => WireParser::ResourceKey {
            registry: registry.clone(),
        },
        CoreParser::ResourceOrTagKey { registry } => WireParser::ResourceOrTagKey {
            registry: registry.clone(),
        },
        CoreParser::ResourceSelector { registry } => WireParser::ResourceSelector {
            registry: registry.clone(),
        },
        CoreParser::Named(name) => named_parser(name),
    }
}

const NAMED_PARSERS: [(&str, i32); 48] = [
    ("minecraft:column_pos", parser::COLUMN_POS),
    ("minecraft:vec2", parser::VEC2),
    ("minecraft:block_predicate", parser::BLOCK_PREDICATE),
    ("minecraft:item_predicate", parser::ITEM_PREDICATE),
    ("minecraft:team_color", parser::TEAM_COLOR),
    ("minecraft:hex_color", parser::HEX_COLOR),
    ("minecraft:component", parser::COMPONENT),
    ("minecraft:style", parser::STYLE),
    ("minecraft:nbt_tag", parser::NBT_TAG),
    ("minecraft:nbt_path", parser::NBT_PATH),
    ("minecraft:objective", parser::OBJECTIVE),
    ("minecraft:objective_criteria", parser::OBJECTIVE_CRITERIA),
    ("minecraft:operation", parser::OPERATION),
    ("minecraft:particle", parser::PARTICLE),
    ("minecraft:angle", parser::ANGLE),
    ("minecraft:rotation", parser::ROTATION),
    ("minecraft:scoreboard_slot", parser::SCOREBOARD_SLOT),
    ("minecraft:swizzle", parser::SWIZZLE),
    ("minecraft:team", parser::TEAM),
    ("minecraft:item_slot", parser::ITEM_SLOT),
    ("minecraft:item_slots", parser::ITEM_SLOTS),
    ("minecraft:function", parser::FUNCTION),
    ("minecraft:entity_anchor", parser::ENTITY_ANCHOR),
    ("minecraft:int_range", parser::INT_RANGE),
    ("minecraft:float_range", parser::FLOAT_RANGE),
    ("minecraft:template_mirror", parser::TEMPLATE_MIRROR),
    ("minecraft:template_rotation", parser::TEMPLATE_ROTATION),
    ("minecraft:heightmap", parser::HEIGHTMAP),
    ("minecraft:loot_table", parser::LOOT_TABLE),
    ("minecraft:loot_predicate", parser::LOOT_PREDICATE),
    ("minecraft:loot_modifier", parser::LOOT_MODIFIER),
    (
        "minecraft:context_float_provider",
        parser::CONTEXT_FLOAT_PROVIDER,
    ),
    (
        "minecraft:context_int_provider",
        parser::CONTEXT_INT_PROVIDER,
    ),
    ("minecraft:slot_source", parser::SLOT_SOURCE),
    ("minecraft:dialog", parser::DIALOG),
    ("minecraft:feature", parser::FEATURE),
    ("minecraft:swing_animation", parser::SWING_ANIMATION),
    ("minecraft:uuid", parser::UUID),
    ("minecraft:game_profile", parser::GAME_PROFILE),
    ("minecraft:block_pos", parser::BLOCK_POS),
    ("minecraft:vec3", parser::VEC3),
    ("minecraft:block_state", parser::BLOCK_STATE),
    ("minecraft:item_stack", parser::ITEM_STACK),
    ("minecraft:message", parser::MESSAGE),
    ("minecraft:nbt_compound_tag", parser::NBT_COMPOUND_TAG),
    ("minecraft:dimension", parser::DIMENSION),
    ("minecraft:gamemode", parser::GAMEMODE),
    ("minecraft:resource_location", parser::RESOURCE_LOCATION),
];

fn named_parser(name: &str) -> WireParser {
    NAMED_PARSERS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(WireParser::String(StringKind::SingleWord), |(_, id)| {
            simple(*id)
        })
}

const FEATURE_REGISTRY_26_2: &str = "minecraft:worldgen/configured_feature";

fn client_parser(protocol: Protocol, p: &CoreParser) -> WireParser {
    let wire = parser(p);
    if wire.exists_in(protocol) {
        return wire;
    }
    match p {
        CoreParser::Named(name) => match *name {
            "minecraft:context_float_provider" | "minecraft:context_int_provider" => {
                simple(parser::LOOT_PREDICATE)
            }
            "minecraft:slot_source" => simple(parser::ITEM_SLOTS),
            "minecraft:feature" => WireParser::ResourceKey {
                registry: FEATURE_REGISTRY_26_2.to_owned(),
            },
            _ => WireParser::String(StringKind::SingleWord),
        },
        _ => WireParser::String(StringKind::SingleWord),
    }
}

fn commands(protocol: Protocol, tree: &CommandTree) -> cb::Commands {
    cb::Commands {
        nodes: tree
            .nodes
            .iter()
            .map(|node| WireNode {
                kind: match &node.kind {
                    CoreNodeKind::Root => WireNodeKind::Root,
                    CoreNodeKind::Literal(name) => WireNodeKind::Literal { name: name.clone() },
                    CoreNodeKind::Argument {
                        name,
                        parser: p,
                        suggests,
                    } => WireNodeKind::Argument {
                        name: name.clone(),
                        parser: client_parser(protocol, p),
                        suggestions: suggests.clone(),
                    },
                },
                executable: node.executable,
                restricted: false,
                children: node.children.iter().map(|c| *c as i32).collect(),
                redirect: node.redirect.map(|r| r as i32),
            })
            .collect(),
        root_index: tree.root as i32,
    }
}

fn enum_state(kind: StateKind) -> EnumState {
    match kind {
        StateKind::Sniffer => EnumState::Sniffer,
        StateKind::Armadillo => EnumState::Armadillo,
        StateKind::CopperGolem => EnumState::CopperGolem,
        StateKind::WeatheringCopper => EnumState::WeatheringCopper,
        StateKind::HumanoidArm => EnumState::HumanoidArm,
        StateKind::DyeColor => EnumState::DyeColor,
    }
}

fn registry_variant(kind: VariantKind) -> RegistryVariant {
    match kind {
        VariantKind::Mob(VariantFamily::Cow) => RegistryVariant::Cow,
        VariantKind::Sound(VariantFamily::Cow) => RegistryVariant::CowSound,
        VariantKind::Mob(VariantFamily::Pig) => RegistryVariant::Pig,
        VariantKind::Sound(VariantFamily::Pig) => RegistryVariant::PigSound,
        VariantKind::Mob(VariantFamily::Chicken) => RegistryVariant::Chicken,
        VariantKind::Sound(VariantFamily::Chicken) => RegistryVariant::ChickenSound,
        VariantKind::Mob(VariantFamily::Wolf) => RegistryVariant::Wolf,
        VariantKind::Sound(VariantFamily::Wolf) => RegistryVariant::WolfSound,
        VariantKind::Mob(VariantFamily::Cat) => RegistryVariant::Cat,
        VariantKind::Sound(VariantFamily::Cat) => RegistryVariant::CatSound,
        VariantKind::Mob(VariantFamily::Frog) | VariantKind::Sound(VariantFamily::Frog) => {
            RegistryVariant::Frog
        }
        VariantKind::ZombieNautilus => RegistryVariant::ZombieNautilus,
    }
}

fn encode_particle_setting(ids: Ids, setting: &ParticleSetting, bytes: &mut Vec<u8>) {
    let (name, mut data) = match setting {
        ParticleSetting::Named(name) => (name.as_str(), Vec::new()),
        ParticleSetting::Power { name, power } => (name.as_str(), power.to_be_bytes().to_vec()),
        ParticleSetting::Color { name, argb } => (name.as_str(), argb.to_be_bytes().to_vec()),
    };
    if let Some(substitute) = snowball_substitute(ids, name) {
        substitute.encode(ids.protocol(), bytes);
        return;
    }
    let kind = client_index(ids, StaticRegistry::ParticleType, name).unwrap_or(0);
    if drops_particle_payload(ids, name) {
        data.clear();
    }
    append_particle_extra(ids, name, &mut data);
    cb::ParticleOptions { kind, data }.encode(ids.protocol(), bytes);
}

const ITEM_PARTICLE: &str = "minecraft:item";
const SNOWBALL_PARTICLE: &str = "minecraft:item_snowball";
const SNOWBALL_ITEM: &str = "minecraft:snowball";
const COLUMN_PARTICLE_EXTRA: f32 = 0.5;

fn append_particle_extra(ids: Ids, name: &str, data: &mut Vec<u8>) {
    if ids.protocol() >= Protocol::V26_4
        && matches!(
            name,
            "minecraft:bubble_column_up" | "minecraft:current_down"
        )
    {
        data.extend_from_slice(&COLUMN_PARTICLE_EXTRA.to_be_bytes());
    }
}

fn drops_particle_payload(ids: Ids, name: &str) -> bool {
    ids.protocol() < Protocol::V26_2
        && reference_index(StaticRegistry::ParticleType, name).is_some_and(|reference| {
            ids.native_image(StaticRegistry::ParticleType, reference)
                .is_none()
        })
}

fn item_particle_data(ids: Ids, item: i32, data: &mut Vec<u8>) {
    ItemStackTemplate {
        item,
        count: 1,
        components: DataComponentPatch::EMPTY,
    }
    .encode(ids.protocol(), data);
}

fn snowball_substitute(ids: Ids, name: &str) -> Option<cb::ParticleOptions> {
    if ids.protocol() < Protocol::V26_4 || name != SNOWBALL_PARTICLE {
        return None;
    }
    let kind = client_index(ids, StaticRegistry::ParticleType, ITEM_PARTICLE)?;
    let item = client_index(ids, StaticRegistry::Item, SNOWBALL_ITEM)?;
    let mut data = Vec::new();
    item_particle_data(ids, item, &mut data);
    Some(cb::ParticleOptions { kind, data })
}

fn particle_metadata(ids: Ids, setting: &ParticleSetting) -> EntityDataValue {
    let mut bytes = Vec::new();
    encode_particle_setting(ids, setting, &mut bytes);
    EntityDataValue::Raw {
        serializer: rspigot_protocol::play::metadata::serializer::PARTICLE,
        data: bytes,
    }
}

fn particles_metadata(ids: Ids, settings: &[ParticleSetting]) -> EntityDataValue {
    let mut bytes = Vec::new();
    write_var(i32::try_from(settings.len()).unwrap_or(0), &mut bytes);
    for setting in settings {
        encode_particle_setting(ids, setting, &mut bytes);
    }
    EntityDataValue::Raw {
        serializer: rspigot_protocol::play::metadata::serializer::PARTICLES,
        data: bytes,
    }
}

fn particle_options(ids: Ids, name: &str, options: &ParticleData) -> Option<cb::ParticleOptions> {
    if let Some(substitute) = snowball_substitute(ids, name) {
        return Some(substitute);
    }
    let kind = client_index(ids, StaticRegistry::ParticleType, name)?;
    let mut data = Vec::new();
    match options {
        ParticleData::None => {}
        ParticleData::Item(item) => item_particle_data(
            ids,
            client_id(ids, StaticRegistry::Item, i32::from(item.0)),
            &mut data,
        ),
        ParticleData::Block(state) => {
            write_var(ids.block_state(u32::from(state.0)) as i32, &mut data)
        }
        ParticleData::Dust { color, scale } => {
            data.extend_from_slice(&color.to_be_bytes());
            data.extend_from_slice(&scale.to_be_bytes());
        }
        ParticleData::DustTransition { from, to, scale } => {
            data.extend_from_slice(&from.to_be_bytes());
            data.extend_from_slice(&to.to_be_bytes());
            data.extend_from_slice(&scale.to_be_bytes());
        }
        ParticleData::Color(color) => data.extend_from_slice(&color.to_be_bytes()),
        ParticleData::Spell { color, power } => {
            data.extend_from_slice(&color.to_be_bytes());
            data.extend_from_slice(&power.to_be_bytes());
        }
        ParticleData::Power(value) | ParticleData::SculkCharge(value) => {
            data.extend_from_slice(&value.to_be_bytes());
        }
        ParticleData::Shriek(delay) => write_var(*delay, &mut data),
        ParticleData::Vibration {
            destination,
            arrival,
        } => {
            match destination {
                VibrationTarget::Block(pos) => {
                    let source =
                        client_index(ids, StaticRegistry::PositionSourceType, "minecraft:block")?;
                    write_var(source, &mut data);
                    position(*pos).encode(ids.protocol(), &mut data);
                }
                VibrationTarget::Entity { id, y_offset } => {
                    let source =
                        client_index(ids, StaticRegistry::PositionSourceType, "minecraft:entity")?;
                    write_var(source, &mut data);
                    write_var(id.0, &mut data);
                    data.extend_from_slice(&y_offset.to_be_bytes());
                }
            }
            write_var(*arrival, &mut data);
        }
        ParticleData::Trail {
            target,
            color,
            duration,
        } => {
            data.extend_from_slice(&target.x.to_be_bytes());
            data.extend_from_slice(&target.y.to_be_bytes());
            data.extend_from_slice(&target.z.to_be_bytes());
            data.extend_from_slice(&color.to_be_bytes());
            write_var(*duration, &mut data);
        }
        ParticleData::Geyser { water_blocks } => {
            data.extend_from_slice(&water_blocks.to_be_bytes());
        }
        ParticleData::GeyserBase {
            water_blocks,
            burst_impulse_base,
        } => {
            data.extend_from_slice(&water_blocks.to_be_bytes());
            data.extend_from_slice(&burst_impulse_base.to_be_bytes());
        }
    }
    if drops_particle_payload(ids, name) {
        data.clear();
    }
    append_particle_extra(ids, name, &mut data);
    Some(cb::ParticleOptions { kind, data })
}

fn game_event(event: CoreGameEvent) -> cb::GameEvent {
    let (kind, param) = match event {
        CoreGameEvent::NoRespawnBlockAvailable => (GameEventKind::NoRespawnBlockAvailable, 0.0),
        CoreGameEvent::StartRaining => (GameEventKind::StartRaining, 0.0),
        CoreGameEvent::StopRaining => (GameEventKind::StopRaining, 0.0),
        CoreGameEvent::ChangeGameMode(mode) => {
            (GameEventKind::ChangeGameMode, f32::from(mode.id()))
        }
        CoreGameEvent::WinGame => (GameEventKind::WinGame, 0.0),
        CoreGameEvent::DemoEvent => (GameEventKind::DemoEvent, 0.0),
        CoreGameEvent::ArrowHitPlayer => (GameEventKind::PlayArrowHitSound, 0.0),
        CoreGameEvent::RainLevelChange(v) => (GameEventKind::RainLevelChange, v),
        CoreGameEvent::ThunderLevelChange(v) => (GameEventKind::ThunderLevelChange, v),
        CoreGameEvent::PufferFishSting => (GameEventKind::PufferFishSting, 0.0),
        CoreGameEvent::GuardianElderEffect(value) => (GameEventKind::GuardianElderEffect, value),
        CoreGameEvent::ImmediateRespawn(on) => {
            (GameEventKind::ImmediateRespawn, if on { 1.0 } else { 0.0 })
        }
        CoreGameEvent::LimitedCrafting(on) => {
            (GameEventKind::LimitedCrafting, if on { 1.0 } else { 0.0 })
        }
        CoreGameEvent::LevelChunksLoadStart => (GameEventKind::LevelChunksLoadStart, 0.0),
    };
    cb::GameEvent { event: kind, param }
}

fn fluid_count(section: &rspigot_domain::chunk::ChunkSection) -> i16 {
    let blocks = section.blocks();
    let fluid_slots: Vec<bool> = blocks
        .palette()
        .iter()
        .map(|state| state.flags().has_fluid())
        .collect();
    if !fluid_slots.iter().any(|f| *f) {
        return 0;
    }
    if blocks.single_value().is_some() {
        return 4096;
    }
    (0..4096)
        .filter(|i| fluid_slots[blocks.palette_index(*i)])
        .count() as i16
}

const BLOCK_BREAK_EVENT: i32 = 2001;

const BLOCK_CENTRE: f64 = 0.5;
const DISPENSER_LAUNCH_EVENT: i32 = 1002;
const DISPENSER_FIREWORK_EVENT: i32 = 1004;
const DISPENSER_WIND_CHARGE_EVENT: i32 = 1051;
const DISPENSER_SOUND_SEED: i64 = 0;

struct DispenserSound {
    name: &'static str,
    volume: f32,
    pitch: f32,
}

fn dispenser_sound(event: i32) -> Option<DispenserSound> {
    let (name, volume, pitch) = match event {
        DISPENSER_LAUNCH_EVENT => ("minecraft:block.dispenser.launch", 1.0, 1.2),
        DISPENSER_FIREWORK_EVENT => ("minecraft:entity.firework_rocket.shoot", 1.0, 1.2),
        DISPENSER_WIND_CHARGE_EVENT => ("minecraft:entity.wind_charge.throw", 0.5, 0.4),
        _ => return None,
    };
    Some(DispenserSound {
        name,
        volume,
        pitch,
    })
}

const CUSHION_TYPE: &str = "minecraft:cushion";
const CUSHION_WIDTH: f32 = 1.0;
const CUSHION_HEIGHT: f32 = 0.25;
const INTERACTION_HEIGHT: u8 = 9;

const LEVEL_EVENTS_SINCE_26_3: [i32; 9] = [1053, 1054, 2014, 2015, 2016, 2017, 2018, 2019, 2020];
const ENTITY_EVENTS_SINCE_26_3: [i8; 2] = [71, 72];
const LEVEL_EVENTS_SINCE_26_2: [i32; 1] = [1052];
const TNT_PRIME_EVENT: i8 = 70;
const TNT_PRIME_EVENT_26_1: i8 = 10;
const WAX_ON_SOUND: &str = "minecraft:item.honeycomb.wax_on";

fn lacks_level_event(protocol: Protocol, event: i32) -> bool {
    protocol < Protocol::V26_3 && LEVEL_EVENTS_SINCE_26_3.contains(&event)
        || protocol < Protocol::V26_2 && LEVEL_EVENTS_SINCE_26_2.contains(&event)
}

fn client_entity_event(protocol: Protocol, event: i8) -> i8 {
    if protocol < Protocol::V26_2 && event == TNT_PRIME_EVENT {
        TNT_PRIME_EVENT_26_1
    } else {
        event
    }
}

fn plays_with_a_level_event(protocol: Protocol, sound: &str) -> bool {
    protocol < Protocol::V26_3 && sound == WAX_ON_SOUND
}

const POT_KIND: &str = "decorated_pot";
const SHERDS: &str = "sherds";
const POT_SIDES: [&str; 4] = ["back", "left", "right", "front"];
const PLAIN_SHERD: &str = "minecraft:brick";

fn client_item_name(ids: Ids, name: &str) -> String {
    client_index(ids, StaticRegistry::Item, name)
        .and_then(|id| reference_name(ids, StaticRegistry::Item, id))
        .unwrap_or(name)
        .to_owned()
}

fn client_block_entity_tag(
    ids: Ids,
    kind: &str,
    mut tag: rspigot_nbt::Compound,
) -> rspigot_nbt::Compound {
    use rspigot_nbt::Tag;

    if ids.protocol() >= Protocol::V26_3 || kind.trim_start_matches("minecraft:") != POT_KIND {
        return tag;
    }
    let names: Vec<String> = if let Some(sides) = tag.get_compound(SHERDS) {
        POT_SIDES
            .iter()
            .map(|side| {
                sides
                    .get_compound(side)
                    .and_then(|stack| stack.get_str("id"))
                    .unwrap_or(PLAIN_SHERD)
                    .to_owned()
            })
            .collect()
    } else if let Some(list) = tag.get_list(SHERDS) {
        list.iter()
            .map(|entry| match entry {
                Tag::String(name) => name.clone(),
                _ => PLAIN_SHERD.to_owned(),
            })
            .collect()
    } else {
        return tag;
    };
    let list = names
        .iter()
        .map(|name| Tag::String(client_item_name(ids, name)))
        .collect();
    tag.insert(SHERDS, Tag::List(list));
    tag
}

fn level_event_data(ids: Ids, event: i32, data: i32) -> i32 {
    match event {
        BLOCK_BREAK_EVENT | rspigot_domain::brushing::COMPLETED_EVENT => client_state(ids, data),
        _ => data,
    }
}

fn stat_value_registry(stat_type: i32) -> Option<StaticRegistry> {
    let kinds = rspigot_data::registries::static_entries(StaticRegistry::StatType.name())?;
    Some(match *kinds.get(usize::try_from(stat_type).ok()?)? {
        "minecraft:mined" => StaticRegistry::Block,
        "minecraft:killed" | "minecraft:killed_by" => StaticRegistry::EntityType,
        "minecraft:custom" => StaticRegistry::CustomStat,
        _ => StaticRegistry::Item,
    })
}

fn container_for<T: Copy + Eq, S: rspigot_domain::chunk::PaletteStrategy>(
    container: &rspigot_domain::chunk::PalettedContainer<T, S>,
    strategy: &PaletteStrategy,
    id: impl Fn(T) -> u32,
    palette: &mut Vec<u32>,
) -> WireContainer<'static> {
    if let Some(value) = container.single_value() {
        return WireContainer::single(id(value));
    }
    let bits = container.bits();
    if bits <= strategy.max_indirect_bits && bits >= strategy.min_indirect_bits {
        palette.clear();
        palette.extend(container.palette().iter().map(|v| id(*v)));
        return WireContainer::Indirect {
            bits,
            palette: Cow::Owned(std::mem::take(palette)),
            packed: Cow::Owned(container.packed().to_vec()),
        };
    }
    let entries: Vec<u32> = container.values().map(id).collect();
    WireContainer::from_entries(strategy, &entries)
}

fn light_data<'a>(
    layers: impl Iterator<Item = (usize, &'a Option<DomainLight>)>,
) -> (ByteBitSet, ByteBitSet, Vec<Cow<'a, [u8; 2048]>>) {
    let mut present = Vec::new();
    let mut empty = Vec::new();
    let mut arrays = Vec::new();
    for (index, layer) in layers {
        match layer {
            Some(array) if !array.is_uniform(0) => {
                present.push(index);
                arrays.push(Cow::Borrowed(array.as_bytes()));
            }
            _ => empty.push(index),
        }
    }
    (
        ByteBitSet::from_bits(present),
        ByteBitSet::from_bits(empty),
        arrays,
    )
}

fn heightmap_kind(kind: DomainHeightmap) -> WireHeightmap2 {
    match kind {
        DomainHeightmap::WorldSurfaceWg => WireHeightmap2::WorldSurfaceWorldgen,
        DomainHeightmap::WorldSurface => WireHeightmap2::WorldSurface,
        DomainHeightmap::OceanFloorWg => WireHeightmap2::OceanFloorWorldgen,
        DomainHeightmap::OceanFloor => WireHeightmap2::OceanFloor,
        DomainHeightmap::MotionBlocking => WireHeightmap2::MotionBlocking,
        DomainHeightmap::MotionBlockingNoLeaves => WireHeightmap2::MotionBlockingNoLeaves,
    }
}

fn wire_sections(ids: Ids, chunk: &ChunkColumn) -> Vec<WireSection<'static>> {
    let blocks = PaletteStrategy::blocks(ids.block_state_count());
    let biome_count = rspigot_data::registries::synced_entries("minecraft:worldgen/biome")
        .map_or(1, <[&str]>::len) as u32;
    let biomes = PaletteStrategy::biomes(biome_count);
    let mut scratch = Vec::new();
    chunk
        .sections()
        .iter()
        .map(|section| WireSection {
            non_empty_block_count: section.non_air_count() as i16,
            fluid_count: fluid_count(section),
            blocks: container_for(
                section.blocks(),
                &blocks,
                |s| ids.block_state(u32::from(s.0)),
                &mut scratch,
            ),
            biomes: container_for(section.biomes(), &biomes, |b| u32::from(b.0), &mut scratch),
        })
        .collect()
}

pub fn chunk_biome_buffer(ids: Ids, chunk: &ChunkColumn) -> Vec<u8> {
    let mut out = Vec::new();
    for section in wire_sections(ids, chunk) {
        section.biomes.encode_biomes(ids.protocol(), &mut out);
    }
    out
}

pub fn chunk_packet(ids: Ids, chunk: &ChunkColumn, out: &mut Vec<u8>) -> Result<(), AbsentPacket> {
    let sections = wire_sections(ids, chunk);
    let mut data = Vec::with_capacity(16 * 1024);
    write_sections(&sections, ids.protocol(), &mut data);
    let height = chunk.height().height;
    let heightmaps = chunk
        .heightmaps
        .maps
        .iter()
        .filter(|(kind, _)| DomainHeightmap::CLIENT.contains(kind))
        .map(|(kind, map)| WireHeightmap {
            kind: heightmap_kind(*kind),
            data: Cow::Owned(map.pack(height).into_iter().map(|w| w as i64).collect()),
        })
        .collect();
    let mut block_entities: Vec<BlockEntityInfo> = chunk
        .block_entities
        .iter()
        .filter_map(|entity| {
            let kind = client_index(ids, StaticRegistry::BlockEntityType, entity.kind.as_str())?;
            Some(BlockEntityInfo {
                packed_xz: (((entity.pos.x & 15) << 4) | (entity.pos.z & 15)) as u8,
                y: entity.pos.y as i16,
                kind,
                data: Some(rspigot_nbt::Tag::Compound(client_block_entity_tag(
                    ids,
                    entity.kind.as_str(),
                    entity.client_tag(),
                ))),
            })
        })
        .collect();
    if let Some(kind) = ids.bed_block_entity_type() {
        push_bed_block_entities(chunk, kind, &mut block_entities);
    }
    let (sky_y_mask, empty_sky_y_mask, sky_updates) =
        light_data(chunk.light.sky.iter().enumerate());
    let (block_y_mask, empty_block_y_mask, block_updates) =
        light_data(chunk.light.block.iter().enumerate());
    let packet = cb::LevelChunkWithLight {
        x: chunk.pos().x,
        z: chunk.pos().z,
        chunk: LevelChunkData {
            heightmaps,
            data: Cow::Owned(data),
            block_entities: Cow::Owned(block_entities),
        },
        light: LightData {
            sky_y_mask,
            block_y_mask,
            empty_sky_y_mask,
            empty_block_y_mask,
            sky_updates,
            block_updates,
        },
    };
    write_packet(ids.protocol(), &packet, out)
}

const SECTION_SIDE: usize = 16;

fn push_bed_block_entities(chunk: &ChunkColumn, kind: i32, out: &mut Vec<BlockEntityInfo>) {
    let min_y = chunk.height().min_y;
    for (section_y, section) in (0..).zip(chunk.sections()) {
        let blocks = section.blocks();
        let beds: Vec<bool> = blocks
            .palette()
            .iter()
            .map(|state| bed_of(*state).is_some())
            .collect();
        if !beds.contains(&true) {
            continue;
        }
        let base = min_y + section_y * SECTION_SIDE as i32;
        out.extend(
            (0..SECTION_VOLUME)
                .filter(|index| beds[blocks.palette_index(*index)])
                .map(|index| BlockEntityInfo {
                    packed_xz: BlockEntityInfo::pack_xz(
                        (index % SECTION_SIDE) as u8,
                        (index / SECTION_SIDE % SECTION_SIDE) as u8,
                    ),
                    y: (base + (index / (SECTION_SIDE * SECTION_SIDE)) as i32) as i16,
                    kind,
                    data: None,
                }),
        );
    }
}

fn effect_flags(effect: &EffectInstance, blend: bool) -> u8 {
    let mut flags = 0;
    if effect.ambient {
        flags |= FLAG_AMBIENT;
    }
    if effect.visible {
        flags |= FLAG_VISIBLE;
    }
    if effect.show_icon {
        flags |= FLAG_SHOW_ICON;
    }
    if blend {
        flags |= FLAG_BLEND;
    }
    flags
}

fn attribute_snapshot(ids: Ids, state: &AttributeState) -> Option<AttributeSnapshot> {
    let attribute = client_index(ids, StaticRegistry::Attribute, state.attribute)?;
    Some(AttributeSnapshot {
        attribute,
        base: state.base,
        modifiers: state
            .modifiers
            .iter()
            .map(|m| WireModifier {
                id: m.id.to_string(),
                amount: m.amount,
                operation: match m.operation {
                    AttributeOperation::AddValue => WireOperation::AddValue,
                    AttributeOperation::AddMultipliedBase => WireOperation::AddMultipliedBase,
                    AttributeOperation::AddMultipliedTotal => WireOperation::AddMultipliedTotal,
                },
            })
            .collect(),
    })
}

fn wire_delta(delta: &MoveDelta) -> VecDelta {
    match delta {
        MoveDelta::Linear { xa, ya, za } => VecDelta::Linear {
            xa: *xa,
            ya: *ya,
            za: *za,
        },
        MoveDelta::Stepped(steps) => VecDelta::Stepped(
            steps
                .iter()
                .map(|step| DeltaStep {
                    ticks: step.ticks,
                    xa: step.xa,
                    ya: step.ya,
                    za: step.za,
                })
                .collect(),
        ),
    }
}

fn client_deltas(protocol: Protocol, delta: &MoveDelta) -> (Vec<VecDelta>, VecDelta) {
    let MoveDelta::Stepped(steps) = delta else {
        return (Vec::new(), wire_delta(delta));
    };
    if protocol >= Protocol::V26_3 {
        return (Vec::new(), wire_delta(delta));
    }
    let mut earlier = Vec::new();
    let mut run = Vec::new();
    let mut sum = (0i16, 0i16, 0i16);
    for step in steps {
        let step = DeltaStep {
            ticks: step.ticks,
            xa: step.xa,
            ya: step.ya,
            za: step.za,
        };
        let next = sum
            .0
            .checked_add(step.xa)
            .zip(sum.1.checked_add(step.ya))
            .zip(sum.2.checked_add(step.za));
        sum = match next {
            Some(((x, y), z)) => (x, y, z),
            None => {
                earlier.push(VecDelta::Stepped(std::mem::take(&mut run)));
                (step.xa, step.ya, step.za)
            }
        };
        run.push(step);
    }
    (earlier, VecDelta::Stepped(run))
}

fn fixed(value: f64) -> i64 {
    (value * 4096.0).round() as i64
}

fn delta(from: Vec3, to: Vec3) -> Option<VecDelta> {
    let dx = i16::try_from(fixed(to.x) - fixed(from.x)).ok()?;
    let dy = i16::try_from(fixed(to.y) - fixed(from.y)).ok()?;
    let dz = i16::try_from(fixed(to.z) - fixed(from.z)).ok()?;
    Some(VecDelta::Linear {
        xa: dx,
        ya: dy,
        za: dz,
    })
}

impl Encoder {
    pub fn new(online_mode: bool) -> Self {
        Self {
            online_mode,
            signatures: SignatureCache::default(),
            chat_index: 0,
            player: None,
        }
    }

    fn packed(&self, signature: &DomainSignature) -> PackedSignature {
        match self.signatures.pack(signature) {
            Some(index) => PackedSignature::Id(index as i32),
            None => PackedSignature::Full(Box::new(WireSignature(signature.0))),
        }
    }

    fn queue<P: Packet, W: PacketSink>(writer: &mut W, packet: &P) -> Result<(), ConnectionError> {
        Self::queue_kind(writer, P::KIND, packet)
    }

    fn queue_kind<P: Encode + ?Sized, W: PacketSink>(
        writer: &mut W,
        kind: PacketKind,
        packet: &P,
    ) -> Result<(), ConnectionError> {
        if kind.id(writer.protocol()).is_none() && absence(kind) == Some(Absence::NotSent) {
            return Ok(());
        }
        writer.queue(kind, packet)
    }

    fn swing<W: PacketSink>(
        writer: &mut W,
        entity: i32,
        hand: WireHand,
        animation: SwingAnimationStyle,
    ) -> Result<(), ConnectionError> {
        let kind = cb::SwingAnimation::KIND;
        let replaced = kind.id(writer.protocol()).is_none()
            && absence(kind) == Some(Absence::Equivalent(cb::Animate::KIND));
        if !replaced {
            return Self::queue(
                writer,
                &cb::SwingAnimation {
                    entity_id: entity,
                    hand,
                    animation,
                },
            );
        }
        if animation.kind == SwingAnimationType::None {
            return Ok(());
        }
        let action = match hand {
            WireHand::MainHand => cb::Animate::SWING_MAIN_HAND,
            WireHand::OffHand => cb::Animate::SWING_OFF_HAND,
        };
        Self::queue(
            writer,
            &cb::Animate {
                entity_id: entity,
                action,
            },
        )
    }

    fn scoreboard<W: PacketSink>(
        writer: &mut W,
        message: &ScoreboardMessage,
    ) -> Result<(), ConnectionError> {
        match message {
            ScoreboardMessage::ObjectiveAdd(view) => {
                Self::queue(writer, &objective_packet(view, OBJECTIVE_ADD))
            }
            ScoreboardMessage::ObjectiveChange(view) => {
                Self::queue(writer, &objective_packet(view, OBJECTIVE_CHANGE))
            }
            ScoreboardMessage::ObjectiveRemove(name) => Self::queue(
                writer,
                &cb::SetObjective {
                    name: name.clone(),
                    method: OBJECTIVE_REMOVE,
                    details: None,
                },
            ),
            ScoreboardMessage::DisplayObjective { slot, objective } => Self::queue(
                writer,
                &cb::SetDisplayObjective {
                    slot: i32::try_from(slot.index()).unwrap_or_default(),
                    objective: objective.clone().unwrap_or_default(),
                },
            ),
            ScoreboardMessage::Score {
                holder,
                objective,
                value,
                display,
                number_format,
            } => Self::queue(
                writer,
                &cb::SetScore {
                    owner: holder.clone(),
                    objective: objective.clone(),
                    value: *value,
                    display: display.as_ref().map(text),
                    number_format: number_format.as_ref().map(number_format_packet),
                },
            ),
            ScoreboardMessage::ResetScore { holder, objective } => Self::queue(
                writer,
                &cb::ResetScore {
                    owner: holder.clone(),
                    objective: objective.clone(),
                },
            ),
            ScoreboardMessage::Team { name, op } => Self::queue(writer, &team_packet(name, op)),
        }
    }

    fn substitute_size<W: PacketSink>(
        writer: &mut W,
        ids: Ids,
        entity: i32,
        kind: EntityKind,
    ) -> Result<(), ConnectionError> {
        let cushion = reference_index(StaticRegistry::EntityType, CUSHION_TYPE);
        let replaced = entity_type_reference(kind) == cushion
            && cushion.is_some_and(|reference| {
                ids.native_image(StaticRegistry::EntityType, reference)
                    .is_none()
            });
        if !replaced {
            return Ok(());
        }
        let size = |index, value| EntityDataItem {
            index,
            value: EntityDataValue::Float(value),
        };
        Self::queue(
            writer,
            &cb::SetEntityData {
                entity_id: entity,
                items: vec![
                    size(INTERACTION_WIDTH, CUSHION_WIDTH),
                    size(INTERACTION_HEIGHT, CUSHION_HEIGHT),
                ],
            },
        )
    }

    fn chunk<W: PacketSink>(
        writer: &mut W,
        dimension: &rspigot_domain::Identifier,
        chunk: &ChunkColumn,
        cache: &ChunkPacketCache,
        compression: Option<Compression>,
    ) -> Result<(), ConnectionError> {
        let ids = Ids::of(writer.protocol());
        let key = (dimension.clone(), chunk.pos(), ids.protocol());
        let frame = cache.get_or_build(key, chunk.revision(), Instant::now(), || {
            let mut body = Vec::with_capacity(32 * 1024);
            chunk_packet(ids, chunk, &mut body)?;
            let mut frame = Vec::with_capacity(body.len() / 2 + 8);
            build_frame(&body, compression, &mut frame)?;
            Ok::<_, ConnectionError>(Bytes::from(frame))
        })?;
        writer.queue_prebuilt(&frame);
        Ok(())
    }

    fn block_sound<W: PacketSink>(
        writer: &mut W,
        ids: Ids,
        sound: &DispenserSound,
        pos: BlockPos,
    ) -> Result<(), ConnectionError> {
        let holder = match client_index(ids, StaticRegistry::SoundEvent, sound.name) {
            Some(id) => Holder::Reference(id),
            None => Holder::Direct(rspigot_protocol::play::types::SoundEvent {
                location: sound.name.to_owned(),
                fixed_range: None,
            }),
        };
        Self::queue(
            writer,
            &cb::Sound::at(
                holder,
                sound_source(CoreSoundSource::Blocks),
                (
                    f64::from(pos.x) + BLOCK_CENTRE,
                    f64::from(pos.y) + BLOCK_CENTRE,
                    f64::from(pos.z) + BLOCK_CENTRE,
                ),
                sound.volume,
                sound.pitch,
                DISPENSER_SOUND_SEED,
            ),
        )
    }

    pub fn shareable(event: &ClientEvent) -> bool {
        !matches!(
            event,
            ClientEvent::Chunk { .. }
                | ClientEvent::Join(_)
                | ClientEvent::Explode {
                    knockback: Some(_),
                    ..
                }
                | ClientEvent::ChatMessage { .. }
                | ClientEvent::PlayerChat { .. }
                | ClientEvent::SignedChat(_)
                | ClientEvent::DeleteChat { .. }
                | ClientEvent::Reconfigure
                | ClientEvent::Disconnect(_)
        )
    }

    pub fn encode<W: PacketSink>(
        &mut self,
        event: &ClientEvent,
        writer: &mut W,
        cache: &ChunkPacketCache,
        threshold: Option<usize>,
        level: u32,
    ) -> Result<(), ConnectionError> {
        let ids = Ids::of(writer.protocol());
        match event {
            ClientEvent::Chunk { dimension, chunk } => {
                let compression = threshold.map(|threshold| Compression { threshold, level });
                Self::chunk(writer, dimension, chunk, cache, compression)
            }
            ClientEvent::Join(info) => {
                self.player = Some(info.entity_id);
                Self::queue(
                    writer,
                    &cb::Login {
                        player_id: info.entity_id.0,
                        hardcore: info.hardcore,
                        levels: info
                            .dimension_names
                            .iter()
                            .map(ToString::to_string)
                            .collect(),
                        max_players: info.max_players as i32,
                        chunk_radius: i32::from(info.view_distance),
                        simulation_distance: i32::from(info.simulation_distance),
                        reduced_debug_info: info.reduced_debug_info,
                        show_death_screen: info.enable_respawn_screen,
                        do_limited_crafting: info.do_limited_crafting,
                        spawn_info: spawn_info(&info.spawn),
                        online_mode: self.online_mode,
                        enforces_secure_chat: info.enforces_secure_chat,
                    },
                )
            }
            ClientEvent::Respawn { spawn, keep_data } => Self::queue(
                writer,
                &cb::Respawn {
                    spawn_info: spawn_info(spawn),
                    data_to_keep: *keep_data,
                },
            ),
            ClientEvent::Difficulty {
                difficulty: d,
                locked,
            } => Self::queue(
                writer,
                &cb::ChangeDifficulty {
                    difficulty: difficulty(*d),
                    locked: *locked,
                },
            ),
            ClientEvent::Abilities(a) => Self::queue(writer, &abilities(a)),
            ClientEvent::RecipeSync => Self::queue(writer, &update_recipes(ids)),
            ClientEvent::UpdateTags => writer.queue(
                rspigot_protocol::ids::play::clientbound::UPDATE_TAGS,
                &crate::connection::update_tags(ids)?,
            ),
            ClientEvent::Advancements {
                reset,
                added,
                removed,
                progress,
                show,
            } => Self::queue(
                writer,
                &book::advancements_update(ids, *reset, added, removed, progress, *show),
            ),
            ClientEvent::SelectAdvancementsTab(tab) => Self::queue(
                writer,
                &cb::SelectAdvancementsTab {
                    tab: tab.map(str::to_owned),
                },
            ),
            ClientEvent::RecipeBookSettings(settings) => {
                Self::queue(writer, &book::book_settings(settings))
            }
            ClientEvent::RecipeBookAdd { entries, replace } => {
                Self::queue(writer, &book::book_add(ids, entries, *replace))
            }
            ClientEvent::RecipeBookRemove(recipes) => Self::queue(
                writer,
                &cb::RecipeBookRemove {
                    recipes: recipes.clone(),
                },
            ),
            ClientEvent::GhostRecipe { window, display } => Self::queue(
                writer,
                &cb::PlaceGhostRecipe {
                    container_id: *window,
                    display: book::recipe_display(ids, display),
                },
            ),
            ClientEvent::Stats(entries) => Self::queue(
                writer,
                &cb::AwardStats {
                    stats: entries
                        .iter()
                        .map(|(stat_type, value, amount)| cb::StatEntry {
                            stat_type: client_id(ids, StaticRegistry::StatType, *stat_type),
                            value: stat_value_registry(*stat_type)
                                .map_or(*value, |registry| client_id(ids, registry, *value)),
                            amount: *amount,
                        })
                        .collect(),
                },
            ),
            ClientEvent::HeldSlot(slot) => Self::queue(
                writer,
                &cb::SetHeldSlot {
                    slot: i32::from(*slot),
                },
            ),
            ClientEvent::SpawnPosition {
                dimension,
                pos,
                yaw,
                pitch,
            } => Self::queue(
                writer,
                &cb::SetDefaultSpawnPosition {
                    pos: GlobalPos {
                        dimension: dimension.to_string(),
                        pos: position(*pos),
                    },
                    yaw: *yaw,
                    pitch: *pitch,
                },
            ),
            ClientEvent::Teleport {
                id,
                position: target,
                rotation,
            } => Self::queue(
                writer,
                &cb::PlayerPosition {
                    teleport_id: *id,
                    change: PositionMoveRotation {
                        position: wire_vec(*target),
                        delta: WireVec3::ZERO,
                        y_rot: rotation.yaw,
                        x_rot: rotation.pitch,
                    },
                    relatives: Relatives::NONE,
                },
            ),
            ClientEvent::ChunkBatchStart => Self::queue(writer, &cb::ChunkBatchStart),
            ClientEvent::ChunkBatchFinished { count } => Self::queue(
                writer,
                &cb::ChunkBatchFinished {
                    batch_size: *count as i32,
                },
            ),
            ClientEvent::LightUpdate { chunk, light } => {
                let (sky_y_mask, empty_sky_y_mask, sky_updates) =
                    light_data(light.sky.iter().map(|(index, layer)| (*index, layer)));
                let (block_y_mask, empty_block_y_mask, block_updates) =
                    light_data(light.block.iter().map(|(index, layer)| (*index, layer)));
                Self::queue(
                    writer,
                    &cb::LightUpdate {
                        x: chunk.x,
                        z: chunk.z,
                        light: LightData {
                            sky_y_mask,
                            block_y_mask,
                            empty_sky_y_mask,
                            empty_block_y_mask,
                            sky_updates,
                            block_updates,
                        },
                    },
                )
            }
            ClientEvent::ForgetChunk(pos) => Self::queue(
                writer,
                &cb::ForgetLevelChunk {
                    pos: WireChunkPos { x: pos.x, z: pos.z },
                },
            ),
            ClientEvent::CenterChunk(ChunkPos { x, z }) => {
                Self::queue(writer, &cb::SetChunkCacheCenter { x: *x, z: *z })
            }
            ClientEvent::ViewDistance(radius) => Self::queue(
                writer,
                &cb::SetChunkCacheRadius {
                    radius: i32::from(*radius),
                },
            ),
            ClientEvent::SimulationDistance(distance) => Self::queue(
                writer,
                &cb::SetSimulationDistance {
                    simulation_distance: i32::from(*distance),
                },
            ),
            ClientEvent::BlockUpdate { pos, state } => Self::queue(
                writer,
                &cb::BlockUpdate {
                    pos: position(*pos),
                    state: ids.block_state(u32::from(state.0)) as i32,
                },
            ),
            ClientEvent::SectionBlocks {
                chunk,
                section,
                changes,
            } => Self::queue(
                writer,
                &cb::SectionBlocksUpdate {
                    section: rspigot_protocol::play::types::SectionPos {
                        x: chunk.x,
                        y: *section,
                        z: chunk.z,
                    },
                    changes: changes
                        .iter()
                        .map(|(pos, state)| {
                            cb::SectionBlockChange::new(
                                (pos.x & 15) as u8,
                                (pos.y & 15) as u8,
                                (pos.z & 15) as u8,
                                ids.block_state(u32::from(state.0)) as i32,
                            )
                        })
                        .collect(),
                },
            ),
            ClientEvent::BlockEntityUpdate { pos, kind, data } => {
                let id = client_index(
                    ids,
                    StaticRegistry::BlockEntityType,
                    &format!("minecraft:{kind}"),
                );
                if let Some(id) = id {
                    Self::queue(
                        writer,
                        &cb::BlockEntityData {
                            pos: position(*pos),
                            kind: id,
                            data: rspigot_nbt::Tag::Compound(client_block_entity_tag(
                                ids,
                                kind,
                                rspigot_domain::chunk::client_tag(kind, data),
                            )),
                        },
                    )
                } else {
                    Ok(())
                }
            }
            ClientEvent::OpenSignEditor { pos, front } => Self::queue(
                writer,
                &cb::OpenSignEditor {
                    pos: position(*pos),
                    front: *front,
                },
            ),
            ClientEvent::BlockEvent {
                pos,
                action,
                data,
                block,
            } => Self::queue(
                writer,
                &cb::BlockEvent {
                    pos: position(*pos),
                    action: *action,
                    data: *data,
                    block: client_id(ids, StaticRegistry::Block, i32::from(*block)),
                },
            ),
            ClientEvent::BlockChangedAck(sequence) => Self::queue(
                writer,
                &cb::BlockChangedAck {
                    sequence: *sequence,
                },
            ),
            ClientEvent::BlockDestruction { entity, pos, stage } => Self::queue(
                writer,
                &cb::BlockDestruction {
                    id: entity.0,
                    pos: position(*pos),
                    progress: *stage as u8,
                },
            ),
            ClientEvent::GameEvent(event) => Self::queue(writer, &game_event(*event)),
            ClientEvent::Time {
                game_time,
                day_time,
                advance_time,
                clock,
                rate,
                partial_tick,
            } => {
                let clock = rspigot_data::registries::synced_index("minecraft:world_clock", clock)
                    .map_or(0, |id| id as i32);
                Self::queue(
                    writer,
                    &cb::SetTime {
                        game_time: *game_time,
                        clocks: vec![ClockUpdate {
                            clock,
                            state: ClockState {
                                total_ticks: *day_time,
                                partial_tick: *partial_tick,
                                rate: if *advance_time { *rate } else { 0.0 },
                            },
                        }],
                    },
                )
            }
            ClientEvent::SystemChat { message, overlay } => Self::queue(
                writer,
                &cb::SystemChat {
                    content: text(message),
                    overlay: *overlay,
                },
            ),
            ClientEvent::BossEvent { id, update } => Self::queue(
                writer,
                &cb::BossEvent {
                    id: *id,
                    operation: boss_operation(update),
                },
            ),
            ClientEvent::Scoreboard(message) => Self::scoreboard(writer, message.as_ref()),
            ClientEvent::TitleText(message) => Self::queue(
                writer,
                &cb::SetTitleText {
                    text: text(message),
                },
            ),
            ClientEvent::SubtitleText(message) => Self::queue(
                writer,
                &cb::SetSubtitleText {
                    text: text(message),
                },
            ),
            ClientEvent::TitleTimes {
                fade_in,
                stay,
                fade_out,
            } => Self::queue(
                writer,
                &cb::SetTitlesAnimation {
                    fade_in: *fade_in,
                    stay: *stay,
                    fade_out: *fade_out,
                },
            ),
            ClientEvent::ShowDialog(dialog) => writer.queue(
                rspigot_protocol::ids::play::clientbound::SHOW_DIALOG,
                &rspigot_protocol::common::ShowDialogHolder {
                    dialog: rspigot_protocol::common::DialogHolder::Direct(dialog_tag(dialog)),
                },
            ),
            ClientEvent::ShowDialogRegistry(id) => writer.queue(
                rspigot_protocol::ids::play::clientbound::SHOW_DIALOG,
                &rspigot_protocol::common::ShowDialogHolder {
                    dialog: rspigot_protocol::common::DialogHolder::Registry(
                        rspigot_data::registries::synced_index("minecraft:dialog", id)
                            .map_or(0, |index| index as i32),
                    ),
                },
            ),
            ClientEvent::ShowDialogInline(tag) => writer.queue(
                rspigot_protocol::ids::play::clientbound::SHOW_DIALOG,
                &rspigot_protocol::common::ShowDialogHolder {
                    dialog: rspigot_protocol::common::DialogHolder::Direct((**tag).clone()),
                },
            ),
            ClientEvent::ClearDialog => writer.queue(
                rspigot_protocol::ids::play::clientbound::CLEAR_DIALOG,
                &rspigot_protocol::common::ClearDialog,
            ),
            ClientEvent::ClearTitles { reset } => Self::queue(
                writer,
                &cb::ClearTitles {
                    reset_times: *reset,
                },
            ),
            ClientEvent::PlayerChat {
                sender_name,
                message,
                ..
            } => Self::queue(
                writer,
                &cb::DisguisedChat {
                    message: Text(rspigot_nbt::Tag::String(message.clone())),
                    chat_type: chat_bound(sender_name),
                },
            ),
            ClientEvent::SignedChat(chat) => {
                let packet = cb::PlayerChat {
                    global_index: self.chat_index,
                    sender: chat.sender.0,
                    index: chat.index,
                    signature: Some(WireSignature(chat.signature.0)),
                    body: SignedMessageBody {
                        content: chat.content.clone(),
                        timestamp: chat.timestamp_ms,
                        salt: chat.salt,
                        last_seen: chat
                            .last_seen
                            .iter()
                            .map(|seen| self.packed(seen))
                            .collect(),
                    },
                    unsigned_content: chat
                        .unsigned_content
                        .as_ref()
                        .map(|content| Text(rspigot_nbt::Tag::String(content.clone()))),
                    filter_mask: FilterMask::PassThrough,
                    chat_type: chat_bound(&chat.sender_name),
                };
                Self::queue(writer, &packet)?;
                self.chat_index = self.chat_index.wrapping_add(1);
                self.signatures.push(&chat.last_seen, &chat.signature);
                Ok(())
            }
            ClientEvent::ChatMessage {
                chat_type,
                sender_name,
                target_name,
                message,
            } => Self::queue(
                writer,
                &cb::DisguisedChat {
                    message: text(message),
                    chat_type: chat_bound_of(*chat_type, sender_name, target_name.as_ref()),
                },
            ),
            ClientEvent::PostEffects(effects) => Self::queue_kind(
                writer,
                rspigot_protocol::ids::play::clientbound::POST_EFFECTS,
                &rspigot_protocol::common::PostEffects {
                    effects: effects
                        .iter()
                        .filter_map(|id| {
                            rspigot_protocol::common::Identifier::parse(&id.to_string()).ok()
                        })
                        .collect(),
                },
            ),
            ClientEvent::TrackedWaypoint(packet) => writer.queue(
                rspigot_protocol::ids::play::clientbound::WAYPOINT,
                &waypoint_packet(packet),
            ),
            ClientEvent::DeleteChat { signature } => Self::queue(
                writer,
                &cb::DeleteChat {
                    signature: self.packed(signature),
                },
            ),
            ClientEvent::ChatSessions(sessions) => Self::queue(
                writer,
                &cb::PlayerInfoUpdate {
                    actions: PlayerInfoActions::INITIALIZE_CHAT,
                    entries: sessions
                        .iter()
                        .map(|(player, key)| PlayerInfoEntry {
                            profile_id: player.0,
                            chat_session: Some(WireChatSession {
                                session_id: key.session,
                                expires_at: key.expires_at_ms,
                                public_key: key.public_key.clone(),
                                key_signature: key.key_signature.clone(),
                            }),
                            ..PlayerInfoEntry::default()
                        })
                        .collect(),
                },
            ),
            ClientEvent::PlayerInfo(entries) => Self::queue(
                writer,
                &cb::PlayerInfoUpdate {
                    actions: PlayerInfoActions::ADD_PLAYER
                        .union(PlayerInfoActions::UPDATE_GAME_MODE)
                        .union(PlayerInfoActions::UPDATE_LISTED)
                        .union(PlayerInfoActions::UPDATE_LATENCY)
                        .union(PlayerInfoActions::UPDATE_DISPLAY_NAME)
                        .union(PlayerInfoActions::UPDATE_LIST_ORDER)
                        .union(PlayerInfoActions::UPDATE_HAT),
                    entries: entries.iter().map(info_entry).collect(),
                },
            ),
            ClientEvent::PlayerInfoGameMode {
                player,
                game_mode: mode,
            } => Self::queue(
                writer,
                &cb::PlayerInfoUpdate {
                    actions: PlayerInfoActions::UPDATE_GAME_MODE,
                    entries: vec![PlayerInfoEntry {
                        profile_id: player.0,
                        name: String::new(),
                        properties: Vec::new(),
                        chat_session: None,
                        game_mode: game_mode(*mode),
                        listed: true,
                        latency: 0,
                        display_name: None,
                        list_order: 0,
                        show_hat: true,
                    }],
                },
            ),
            ClientEvent::PlayerInfoHat { player, show_hat } => Self::queue(
                writer,
                &cb::PlayerInfoUpdate {
                    actions: PlayerInfoActions::UPDATE_HAT,
                    entries: vec![PlayerInfoEntry {
                        profile_id: player.0,
                        show_hat: *show_hat,
                        ..PlayerInfoEntry::default()
                    }],
                },
            ),
            ClientEvent::PlayerInfoRemove(ids) => Self::queue(
                writer,
                &cb::PlayerInfoRemove {
                    profile_ids: ids.iter().map(|id| id.0).collect(),
                },
            ),
            ClientEvent::PlayerInfoLatency(latencies) => Self::queue(
                writer,
                &cb::PlayerInfoUpdate {
                    actions: PlayerInfoActions::UPDATE_LATENCY,
                    entries: latencies
                        .iter()
                        .map(|(player, latency)| PlayerInfoEntry {
                            profile_id: player.0,
                            name: String::new(),
                            properties: Vec::new(),
                            chat_session: None,
                            game_mode: game_mode(DomainGameMode::Survival),
                            listed: true,
                            latency: *latency,
                            display_name: None,
                            list_order: 0,
                            show_hat: true,
                        })
                        .collect(),
                },
            ),
            ClientEvent::ServerData { motd, icon } => Self::queue(
                writer,
                &cb::ServerData {
                    motd: text(motd),
                    icon: icon.clone(),
                },
            ),
            ClientEvent::TabList { header, footer } => Self::queue(
                writer,
                &cb::TabList {
                    header: text(header),
                    footer: text(footer),
                },
            ),
            ClientEvent::SpawnEntity {
                entity,
                uuid,
                kind,
                position: at,
                rotation,
                head_yaw,
                data,
                velocity,
            } => {
                Self::queue(
                    writer,
                    &cb::AddEntity {
                        entity_id: entity.0,
                        uuid: *uuid,
                        kind: entity_type(ids, *kind),
                        x: at.x,
                        y: at.y,
                        z: at.z,
                        movement: LpVec3(wire_vec(*velocity)),
                        x_rot: Angle::from_degrees(rotation.pitch),
                        y_rot: Angle::from_degrees(rotation.yaw),
                        y_head_rot: Angle::from_degrees(*head_yaw),
                        data: if matches!(kind, EntityKind::FallingBlock) {
                            client_state(ids, *data)
                        } else {
                            *data
                        },
                    },
                )?;
                Self::substitute_size(writer, ids, entity.0, *kind)
            }
            ClientEvent::EntityMoved {
                entity,
                from,
                to,
                rotation,
                on_ground,
            } => Self::entity_moved(writer, entity.0, *from, *to, *rotation, *on_ground),
            ClientEvent::EntityMove { entity, movement } => {
                Self::entity_move(writer, entity.0, movement)
            }
            ClientEvent::BundleDelimiter => Self::queue(writer, &cb::BundleDelimiter),
            ClientEvent::TagQuery { transaction, tag } => Self::queue(
                writer,
                &cb::TagQuery {
                    transaction_id: *transaction,
                    tag: rspigot_protocol::codec::NetworkNbt(
                        tag.clone().map(rspigot_nbt::Tag::Compound),
                    ),
                },
            ),
            ClientEvent::EntityVelocity { entity, velocity } => Self::queue(
                writer,
                &cb::SetEntityMotion {
                    entity_id: entity.0,
                    movement: LpVec3(wire_vec(*velocity)),
                },
            ),
            ClientEvent::EntityHeadRotation { entity, yaw } => Self::queue(
                writer,
                &cb::RotateHead {
                    entity_id: entity.0,
                    y_head_rot: Angle::from_degrees(*yaw),
                },
            ),
            ClientEvent::EntitySwing {
                entity,
                hand,
                style,
                duration,
            } => Self::swing(
                writer,
                entity.0,
                match hand {
                    Hand::Main => WireHand::MainHand,
                    Hand::Off => WireHand::OffHand,
                },
                SwingAnimationStyle {
                    kind: match style {
                        SwingStyle::None => SwingAnimationType::None,
                        SwingStyle::Whack => SwingAnimationType::Whack,
                        SwingStyle::Stab => SwingAnimationType::Stab,
                    },
                    duration: *duration,
                },
            ),
            ClientEvent::TickingState { rate, frozen } => Self::queue(
                writer,
                &cb::TickingState {
                    tick_rate: *rate,
                    is_frozen: *frozen,
                },
            ),
            ClientEvent::TickingStep(steps) => {
                Self::queue(writer, &cb::TickingStep { tick_steps: *steps })
            }
            ClientEvent::BorderCenter { x, z } => Self::queue(
                writer,
                &cb::SetBorderCenter {
                    new_center_x: *x,
                    new_center_z: *z,
                },
            ),
            ClientEvent::BorderSize(size) => {
                Self::queue(writer, &cb::SetBorderSize { size: *size })
            }
            ClientEvent::BorderLerp {
                old_size,
                new_size,
                time,
            } => Self::queue(
                writer,
                &cb::SetBorderLerpSize {
                    old_size: *old_size,
                    new_size: *new_size,
                    lerp_time: *time,
                },
            ),
            ClientEvent::BorderWarningDelay(ticks) => Self::queue(
                writer,
                &cb::SetBorderWarningDelay {
                    warning_delay: *ticks,
                },
            ),
            ClientEvent::BorderWarningDistance(blocks) => Self::queue(
                writer,
                &cb::SetBorderWarningDistance {
                    warning_blocks: *blocks,
                },
            ),
            ClientEvent::ChunksBiomes(chunks) => Self::queue(
                writer,
                &cb::ChunksBiomes {
                    chunks: chunks
                        .iter()
                        .map(|chunk| cb::ChunkBiomeData {
                            x: chunk.pos().x,
                            z: chunk.pos().z,
                            buffer: chunk_biome_buffer(ids, chunk),
                        })
                        .collect(),
                },
            ),
            ClientEvent::OpenBook(hand) => Self::queue(
                writer,
                &cb::OpenBook {
                    hand: match hand {
                        Hand::Main => WireHand::MainHand,
                        Hand::Off => WireHand::OffHand,
                    },
                },
            ),
            ClientEvent::LookAt {
                from,
                target,
                entity,
            } => Self::queue(
                writer,
                &cb::PlayerLookAt {
                    from_anchor: look_anchor(*from),
                    x: target.x,
                    y: target.y,
                    z: target.z,
                    at_entity: entity.map(|(entity, anchor)| cb::LookAtEntity {
                        entity_id: entity.0,
                        to_anchor: look_anchor(anchor),
                    }),
                },
            ),
            ClientEvent::EntitySound { sound, .. }
                if plays_with_a_level_event(ids.protocol(), sound) =>
            {
                Ok(())
            }
            ClientEvent::Sound { sound, .. } if plays_with_a_level_event(ids.protocol(), sound) => {
                Ok(())
            }
            ClientEvent::NamedSound { sound, .. }
                if plays_with_a_level_event(ids.protocol(), sound) =>
            {
                Ok(())
            }
            ClientEvent::EntitySound {
                sound,
                source,
                entity,
                volume,
                pitch,
                seed,
            } => match client_index(ids, StaticRegistry::SoundEvent, sound) {
                Some(id) => Self::queue(
                    writer,
                    &cb::SoundEntity {
                        sound: Holder::Reference(id),
                        source: sound_source(*source),
                        entity_id: entity.0,
                        volume: *volume,
                        pitch: *pitch,
                        seed: *seed,
                    },
                ),
                None => Ok(()),
            },
            ClientEvent::CombatEnter => Self::queue(writer, &cb::PlayerCombatEnter),
            ClientEvent::CombatEnd { duration } => Self::queue(
                writer,
                &cb::PlayerCombatEnd {
                    duration: *duration,
                },
            ),
            ClientEvent::GameRuleValues(values) => Self::queue(
                writer,
                &rspigot_protocol::play::world::GameRuleValues {
                    values: values
                        .iter()
                        .map(
                            |(rule, value)| rspigot_protocol::play::world::GameRuleValue {
                                rule: rule.clone(),
                                value: value.clone(),
                            },
                        )
                        .collect(),
                },
            ),
            ClientEvent::MapData(update) => Self::queue(
                writer,
                &rspigot_protocol::play::map::MapItemData {
                    map_id: update.map_id,
                    scale: update.scale as i8,
                    locked: update.locked,
                    decorations: update.decorations.as_ref().map(|decorations| {
                        decorations
                            .iter()
                            .map(
                                |decoration| rspigot_protocol::play::map::MapDecorationData {
                                    decoration_type: client_id(
                                        ids,
                                        StaticRegistry::MapDecorationType,
                                        i32::from(decoration.kind),
                                    ),
                                    x: decoration.x,
                                    y: decoration.y,
                                    rot: decoration.rot,
                                    name: decoration.name.as_ref().map(text),
                                },
                            )
                            .collect()
                    }),
                    patch: update.patch.as_ref().map(|patch| {
                        rspigot_protocol::play::map::MapPatch {
                            start_x: patch.start_x,
                            start_y: patch.start_y,
                            width: patch.width,
                            height: patch.height,
                            colors: patch.colors.clone(),
                        }
                    }),
                },
            ),
            ClientEvent::Border(view) => Self::queue(
                writer,
                &cb::InitializeBorder {
                    center_x: view.center_x,
                    center_z: view.center_z,
                    old_size: view.old_size,
                    new_size: view.new_size,
                    lerp_time: view.lerp_time,
                    absolute_max_size: view.absolute_max_size,
                    warning_blocks: view.warning_blocks,
                    warning_time: view.warning_time,
                },
            ),
            ClientEvent::Transfer { host, port } => Self::queue(
                writer,
                &cb::Transfer {
                    host: host.clone(),
                    port: *port,
                },
            ),
            ClientEvent::ResourcePackPush(_)
            | ClientEvent::ResourcePackPop(_)
            | ClientEvent::ServerLinks(_)
            | ClientEvent::StoreCookie { .. }
            | ClientEvent::CookieRequest(_)
            | ClientEvent::ReportDetails(_)
            | ClientEvent::CustomPayload { .. }
            | ClientEvent::Reconfigure => crate::extras::encode(event, writer),
            ClientEvent::ProjectilePower { entity, power } => Self::queue(
                writer,
                &cb::ProjectilePower {
                    entity_id: entity.0,
                    acceleration_power: *power,
                },
            ),
            ClientEvent::MinecartMove { entity, steps } => Self::queue(
                writer,
                &cb::MoveMinecartAlongTrack {
                    entity_id: entity.0,
                    steps: steps
                        .iter()
                        .map(|step| cb::MinecartStep {
                            position: wire_vec(step.position),
                            movement: wire_vec(step.movement),
                            y_rot: Angle::from_degrees(step.rotation.yaw),
                            x_rot: Angle::from_degrees(step.rotation.pitch),
                            weight: step.weight,
                        })
                        .collect(),
                },
            ),
            ClientEvent::Ping(value) => writer.queue(
                rspigot_protocol::ids::play::clientbound::PING,
                &rspigot_protocol::common::Ping { id: *value },
            ),
            ClientEvent::EntityTeleport {
                entity,
                position,
                velocity,
                rotation,
                on_ground,
            } => Self::queue(
                writer,
                &cb::TeleportEntity {
                    entity_id: entity.0,
                    change: rspigot_protocol::play::types::PositionMoveRotation {
                        position: wire_vec(*position),
                        delta: wire_vec(*velocity),
                        y_rot: rotation.yaw,
                        x_rot: rotation.pitch,
                    },
                    relatives: rspigot_protocol::play::types::Relatives::NONE,
                    on_ground: *on_ground,
                },
            ),
            ClientEvent::Camera(entity) => Self::queue(
                writer,
                &cb::SetCamera {
                    camera_id: entity.0,
                },
            ),
            ClientEvent::MoveVehicle {
                position,
                velocity,
                rotation,
            } => Self::queue(
                writer,
                &cb::MoveVehicle {
                    change: rspigot_protocol::play::types::PositionMoveRotation {
                        position: wire_vec(*position),
                        delta: wire_vec(*velocity),
                        y_rot: rotation.yaw,
                        x_rot: rotation.pitch,
                    },
                },
            ),
            ClientEvent::PlayerRotation { yaw, pitch } => Self::queue(
                writer,
                &cb::PlayerRotation {
                    y_rot: *yaw,
                    relative_y: false,
                    x_rot: *pitch,
                    relative_x: false,
                },
            ),
            ClientEvent::EntityAnimation { entity, animation } => match animation {
                Animation::SwingMainArm | Animation::SwingOffHand => Self::swing(
                    writer,
                    entity.0,
                    if *animation == Animation::SwingMainArm {
                        WireHand::MainHand
                    } else {
                        WireHand::OffHand
                    },
                    SwingAnimationStyle {
                        kind: SwingAnimationType::Whack,
                        duration: 6,
                    },
                ),
                other => Self::queue(
                    writer,
                    &cb::Animate {
                        entity_id: entity.0,
                        action: match other {
                            Animation::WakeUp => 0,
                            Animation::CriticalHit => 1,
                            _ => 2,
                        },
                    },
                ),
            },
            ClientEvent::EntityMetadata {
                entity,
                kind,
                entries,
            } => {
                let entity_type = entity_type_reference(*kind);
                let items: Vec<_> = entries
                        .iter()
                        .filter_map(|entry| {
                            if ids.protocol() < Protocol::V26_3
                                && matches!(
                                    entry.value,
                                    MetadataValue::State(StateKind::DyeColor, _)
                                )
                            {
                                return None;
                            }
                            let index = match entity_type {
                                Some(entity_type) => {
                                    ids.metadata_index(entity_type, entry.index)?
                                }
                                None => entry.index,
                            };
                            Some(EntityDataItem {
                            index,
                            value: match &entry.value {
                                MetadataValue::Byte(v) => EntityDataValue::Byte(*v),
                                MetadataValue::VarInt(v) => EntityDataValue::Int(*v),
                                MetadataValue::Float(v) => EntityDataValue::Float(*v),
                                MetadataValue::Pose(p) => EntityDataValue::Pose(pose(*p)),
                                MetadataValue::OptionalComponent(c) => {
                                    EntityDataValue::OptionalComponent(c.as_ref().map(text))
                                }
                                MetadataValue::Component(c) => EntityDataValue::Component(text(c)),
                                MetadataValue::Boolean(b) => EntityDataValue::Boolean(*b),
                                MetadataValue::Item(item) => {
                                    EntityDataValue::ItemStack(stack(ids, item))
                                }
                                MetadataValue::BlockPos(pos) => {
                                    EntityDataValue::BlockPos(position(*pos))
                                }
                                MetadataValue::OptionalBlockPos(pos) => {
                                    EntityDataValue::OptionalBlockPos(pos.map(position))
                                }
                                MetadataValue::Particle(setting) => particle_metadata(ids, setting),
                                MetadataValue::Particles(list) => particles_metadata(ids, list),
                                MetadataValue::Variant(kind, id) => EntityDataValue::Variant {
                                    kind: registry_variant(*kind),
                                    id: *id as i32,
                                },
                                MetadataValue::Long(v) => EntityDataValue::Long(*v),
                                MetadataValue::Direction(face) => {
                                    EntityDataValue::Direction(direction_of(*face))
                                }
                                MetadataValue::State(kind, id) => EntityDataValue::State {
                                    kind: enum_state(*kind),
                                    id: *id,
                                },
                                MetadataValue::OptionalUnsignedInt(v) => {
                                    EntityDataValue::OptionalUnsignedInt(*v)
                                }
                                MetadataValue::OptionalEntity(v) => {
                                    EntityDataValue::OptionalLivingEntity(*v)
                                }
                                MetadataValue::OptionalBlockState(v) => {
                                    EntityDataValue::OptionalBlockState(
                                        v.map(|state| client_state(ids, state as i32)),
                                    )
                                }
                                MetadataValue::VillagerData {
                                    kind,
                                    profession,
                                    level,
                                } => EntityDataValue::VillagerData {
                                    kind: client_id(ids, StaticRegistry::VillagerType, *kind as i32),
                                    profession: client_id(
                                        ids,
                                        StaticRegistry::VillagerProfession,
                                        *profession as i32,
                                    ),
                                    level: *level,
                                },
                                MetadataValue::Rotations(x, y, z) => EntityDataValue::Rotations {
                                    x: *x,
                                    y: *y,
                                    z: *z,
                                },
                                MetadataValue::PaintingVariant(id) => {
                                    EntityDataValue::PaintingVariant(*id as i32)
                                }
                                MetadataValue::Vector3(v) => EntityDataValue::Vector3(*v),
                                MetadataValue::Quaternion(v) => EntityDataValue::Quaternion(*v),
                                MetadataValue::BlockState(state) => {
                                    EntityDataValue::BlockState(client_state(ids, *state as i32))
                                }
                                MetadataValue::Profile(tag) => {
                                    let mut data = Vec::new();
                                    if crate::components::encode_resolvable_profile(ids, tag, &mut data)
                                        .is_none()
                                    {
                                        data.clear();
                                        let _ = crate::components::encode_resolvable_profile(
                                            ids,
                                            &rspigot_nbt::Tag::Compound(
                                                rspigot_nbt::Compound::new(),
                                            ),
                                            &mut data,
                                        );
                                    }
                                    EntityDataValue::Raw {
                                        serializer: rspigot_protocol::play::metadata::serializer::RESOLVABLE_PROFILE,
                                        data,
                                    }
                                }
                            },
                        })
                        })
                        .collect();
                if items.is_empty() && !entries.is_empty() {
                    return Ok(());
                }
                Self::queue(
                    writer,
                    &cb::SetEntityData {
                        entity_id: entity.0,
                        items,
                    },
                )
            }
            ClientEvent::EntityEquipment { entity, slots } => Self::queue(
                writer,
                &cb::SetEquipment {
                    entity_id: entity.0,
                    slots: slots
                        .iter()
                        .map(|(slot, item)| (equipment_slot(*slot), stack(ids, item)))
                        .collect(),
                },
            ),
            ClientEvent::RemoveEntities(entities) => Self::queue(
                writer,
                &cb::RemoveEntities {
                    entity_ids: entities.iter().map(|e| e.0).collect(),
                },
            ),
            ClientEvent::Passengers {
                vehicle,
                passengers,
            } => Self::queue(
                writer,
                &cb::SetPassengers {
                    vehicle: vehicle.0,
                    passengers: passengers.iter().map(|e| e.0).collect(),
                },
            ),
            ClientEvent::EntityLink { entity, holder } => Self::queue(
                writer,
                &cb::SetEntityLink {
                    source: entity.0,
                    dest: holder.map_or(0, |holder| holder.0),
                },
            ),
            ClientEvent::InventoryContent {
                state_id,
                slots,
                carried,
            } => Self::queue(
                writer,
                &cb::ContainerSetContent {
                    container_id: 0,
                    state_id: *state_id,
                    items: slots.iter().map(|slot| stack(ids, slot)).collect(),
                    carried: stack(ids, carried),
                },
            ),
            ClientEvent::InventorySlot {
                state_id,
                slot,
                stack: item,
            } => Self::queue(
                writer,
                &cb::ContainerSetSlot {
                    container_id: 0,
                    state_id: *state_id,
                    slot: *slot,
                    item: stack(ids, item),
                },
            ),
            ClientEvent::OpenScreen {
                window,
                menu,
                title,
            } => Self::queue(
                writer,
                &cb::OpenScreen {
                    container_id: *window,
                    menu: client_id(ids, StaticRegistry::Menu, *menu),
                    title: text(title),
                },
            ),
            ClientEvent::OpenMountScreen {
                window,
                columns,
                entity,
            } => Self::queue(
                writer,
                &cb::MountScreenOpen {
                    container_id: *window,
                    inventory_columns: *columns,
                    entity_id: entity.0,
                },
            ),
            ClientEvent::MerchantOffers {
                window,
                offers,
                level,
                xp,
                show_progress,
                can_restock,
            } => Self::queue(
                writer,
                &cb::MerchantOffers {
                    container_id: *window,
                    offers: offers.iter().map(|offer| trade_offer(ids, offer)).collect(),
                    level: *level,
                    xp: *xp,
                    show_progress: *show_progress,
                    can_restock: *can_restock,
                },
            ),
            ClientEvent::ContainerContent {
                window,
                state_id,
                slots,
                carried,
            } => Self::queue(
                writer,
                &cb::ContainerSetContent {
                    container_id: *window,
                    state_id: *state_id,
                    items: slots.iter().map(|slot| stack(ids, slot)).collect(),
                    carried: stack(ids, carried),
                },
            ),
            ClientEvent::ContainerSlot {
                window,
                state_id,
                slot,
                stack: item,
            } => Self::queue(
                writer,
                &cb::ContainerSetSlot {
                    container_id: *window,
                    state_id: *state_id,
                    slot: *slot,
                    item: stack(ids, item),
                },
            ),
            ClientEvent::ContainerData { window, id, value } => Self::queue(
                writer,
                &cb::ContainerSetData {
                    container_id: *window,
                    id: *id,
                    value: *value,
                },
            ),
            ClientEvent::ContainerClose(window) => Self::queue(
                writer,
                &cb::ContainerClose {
                    container_id: *window,
                },
            ),
            ClientEvent::CursorItem(item) => Self::queue(
                writer,
                &cb::SetCursorItem {
                    item: stack(ids, item),
                },
            ),
            ClientEvent::PlayerInventorySlot { slot, stack: item } => Self::queue(
                writer,
                &cb::SetPlayerInventory {
                    slot: *slot,
                    item: stack(ids, item),
                },
            ),
            ClientEvent::Health {
                health,
                food,
                saturation,
            } => Self::queue(
                writer,
                &cb::SetHealth {
                    health: *health,
                    food: *food,
                    saturation: *saturation,
                },
            ),
            ClientEvent::Experience {
                progress,
                level,
                total,
            } => Self::queue(
                writer,
                &cb::SetExperience {
                    progress: *progress,
                    level: *level,
                    total: *total,
                },
            ),
            ClientEvent::Cooldown { group, ticks } => Self::queue(
                writer,
                &cb::Cooldown {
                    group: group.clone(),
                    ticks: *ticks,
                },
            ),
            ClientEvent::Commands(tree) => Self::queue(writer, &commands(ids.protocol(), tree)),
            ClientEvent::CommandSuggestions {
                id,
                start,
                length,
                matches,
            } => Self::queue(
                writer,
                &cb::CommandSuggestions {
                    id: *id,
                    start: *start,
                    length: *length,
                    suggestions: matches
                        .iter()
                        .map(|m| Suggestion {
                            text: m.clone(),
                            tooltip: None,
                        })
                        .collect(),
                },
            ),
            ClientEvent::ItemPickup {
                collected,
                collector,
                amount,
            } => Self::queue(
                writer,
                &cb::TakeItemEntity {
                    item_id: collected.0,
                    player_id: collector.0,
                    amount: *amount,
                },
            ),
            ClientEvent::OperatorLevel { entity, level } => Self::queue(
                writer,
                &cb::EntityEvent {
                    entity_id: entity.0,
                    event: cb::EntityEvent::OPERATOR_LEVEL_BASE + (*level).min(4) as i8,
                },
            ),
            ClientEvent::EntityStatus {
                status: EntityStatus::Event(event),
                ..
            } if ids.protocol() < Protocol::V26_3 && ENTITY_EVENTS_SINCE_26_3.contains(event) => {
                Ok(())
            }
            ClientEvent::EntityStatus { entity, status } => Self::queue(
                writer,
                &cb::EntityEvent {
                    entity_id: entity.0,
                    event: match status {
                        EntityStatus::Death => cb::EntityEvent::DEATH,
                        EntityStatus::Poof => cb::EntityEvent::POOF,
                        EntityStatus::EquipmentBreak(slot) => equipment_break_event(*slot),
                        EntityStatus::Event(event) => client_entity_event(ids.protocol(), *event),
                    },
                },
            ),
            ClientEvent::DamageEvent {
                entity,
                kind,
                cause,
                direct,
                position: at,
            } => match kind.registry_id() {
                Some(source_type) => Self::queue(
                    writer,
                    &cb::DamageEvent {
                        entity_id: entity.0,
                        source_type,
                        source_cause_id: cause.map(|e| e.0),
                        source_direct_id: direct.map(|e| e.0),
                        source_position: at.map(wire_vec),
                    },
                ),
                None => Ok(()),
            },
            ClientEvent::HurtAnimation { entity, yaw } => Self::queue(
                writer,
                &cb::HurtAnimation {
                    entity_id: entity.0,
                    yaw: *yaw,
                },
            ),
            ClientEvent::CombatKill { player, message } => Self::queue(
                writer,
                &cb::PlayerCombatKill {
                    player_id: player.0,
                    message: text(message),
                },
            ),
            ClientEvent::EffectApplied {
                entity,
                effect,
                blend,
            } => Self::queue(
                writer,
                &cb::UpdateMobEffect {
                    entity_id: entity.0,
                    effect: client_id(ids, StaticRegistry::MobEffect, i32::from(effect.effect.0)),
                    amplifier: i32::from(effect.amplifier),
                    duration: effect.duration.wire_ticks(),
                    flags: effect_flags(effect, *blend),
                },
            ),
            ClientEvent::EffectRemoved { entity, effect } => Self::queue(
                writer,
                &cb::RemoveMobEffect {
                    entity_id: entity.0,
                    effect: client_id(ids, StaticRegistry::MobEffect, i32::from(effect.0)),
                },
            ),
            ClientEvent::Attributes { entity, attributes } => Self::queue(
                writer,
                &cb::UpdateAttributes {
                    entity_id: entity.0,
                    attributes: attributes
                        .iter()
                        .filter_map(|state| attribute_snapshot(ids, state))
                        .collect(),
                },
            ),
            ClientEvent::Sound {
                sound,
                source,
                position: at,
                volume,
                pitch,
                seed,
            } => match client_index(ids, StaticRegistry::SoundEvent, sound) {
                Some(id) => Self::queue(
                    writer,
                    &cb::Sound::at(
                        Holder::Reference(id),
                        sound_source(*source),
                        (at.x, at.y, at.z),
                        *volume,
                        *pitch,
                        *seed,
                    ),
                ),
                None => Ok(()),
            },
            ClientEvent::NamedSound {
                sound,
                source,
                position: at,
                volume,
                pitch,
                seed,
            } => {
                let holder = match client_index(ids, StaticRegistry::SoundEvent, sound) {
                    Some(id) => Holder::Reference(id),
                    None => Holder::Direct(rspigot_protocol::play::types::SoundEvent {
                        location: sound.clone(),
                        fixed_range: None,
                    }),
                };
                Self::queue(
                    writer,
                    &cb::Sound::at(
                        holder,
                        sound_source(*source),
                        (at.x, at.y, at.z),
                        *volume,
                        *pitch,
                        *seed,
                    ),
                )
            }
            ClientEvent::StopSound { source, sound } => Self::queue(
                writer,
                &cb::StopSound {
                    source: source.map(sound_source),
                    sound: sound.clone(),
                },
            ),
            ClientEvent::Explode {
                center,
                radius,
                block_count,
                knockback,
                large,
                play_sound,
                gust,
            } => {
                let particle = match (gust, *large) {
                    (Some(_), true) => "minecraft:gust_emitter_large",
                    (Some(_), false) => "minecraft:gust_emitter_small",
                    (None, true) => "minecraft:explosion_emitter",
                    (None, false) => "minecraft:explosion",
                };
                let (Some(particle), Some(sound)) = (
                    particle_options(ids, particle, &ParticleData::None),
                    client_index(
                        ids,
                        StaticRegistry::SoundEvent,
                        gust.unwrap_or("minecraft:entity.generic.explode"),
                    ),
                ) else {
                    return Ok(());
                };
                let block_particles = [("minecraft:poof", 0.5), ("minecraft:smoke", 1.0)]
                    .into_iter()
                    .filter(|_| gust.is_none())
                    .filter_map(|(name, scaling)| {
                        Some(cb::ExplosionParticle {
                            particle: particle_options(ids, name, &ParticleData::None)?,
                            scaling,
                            speed: 1.0,
                            weight: 1,
                        })
                    })
                    .collect();
                Self::queue(
                    writer,
                    &cb::Explode {
                        x: center.x,
                        y: center.y,
                        z: center.z,
                        radius: *radius,
                        block_count: *block_count,
                        knockback: knockback.map(|v| (v.x, v.y, v.z)),
                        particle,
                        sound: Holder::Reference(sound),
                        block_particles,
                        play_sound: *play_sound,
                    },
                )?;
                match (knockback, self.player) {
                    (Some(impulse), Some(player)) if ids.protocol() >= Protocol::V26_4 => {
                        Self::queue(
                            writer,
                            &AddEntityMotion {
                                entity_id: player.0,
                                impulse: LpVec3(wire_vec(*impulse)),
                            },
                        )
                    }
                    _ => Ok(()),
                }
            }
            ClientEvent::LevelEvent { event, .. } | ClientEvent::GlobalLevelEvent { event, .. }
                if lacks_level_event(ids.protocol(), *event) =>
            {
                Ok(())
            }
            ClientEvent::LevelEvent { event, pos, data } => {
                if ids.protocol() >= Protocol::V26_4
                    && let Some(sound) = dispenser_sound(*event)
                {
                    return Self::block_sound(writer, ids, &sound, *pos);
                }
                Self::queue(
                    writer,
                    &cb::LevelEvent {
                        kind: *event,
                        pos: position(*pos),
                        data: level_event_data(ids, *event, *data),
                        global: false,
                    },
                )
            }
            ClientEvent::GlobalLevelEvent { event, pos, data } => Self::queue(
                writer,
                &cb::LevelEvent {
                    kind: *event,
                    pos: position(*pos),
                    data: level_event_data(ids, *event, *data),
                    global: true,
                },
            ),
            ClientEvent::Particle(particle) => {
                let Some(options) = particle_options(ids, particle.kind, &particle.data) else {
                    return Ok(());
                };
                Self::queue(
                    writer,
                    &cb::LevelParticles {
                        particle: options,
                        override_limiter: false,
                        always_show: false,
                        x: particle.position.x,
                        y: particle.position.y,
                        z: particle.position.z,
                        x_dist: particle.spread.x as f32,
                        y_dist: particle.spread.y as f32,
                        z_dist: particle.spread.z as f32,
                        x_max_speed: particle.speed as f32,
                        y_max_speed: particle.speed as f32,
                        z_max_speed: particle.speed as f32,
                        count: particle.count,
                        randomization: cb::ParticleRandomization::Default,
                    },
                )
            }
            ClientEvent::Disconnect(_) => Ok(()),
        }
    }

    fn entity_move<W: PacketSink>(
        writer: &mut W,
        entity: i32,
        movement: &Movement,
    ) -> Result<(), ConnectionError> {
        match movement {
            Movement::Position { delta, on_ground } => {
                let (earlier, delta) = client_deltas(writer.protocol(), delta);
                Self::relative_moves(writer, entity, earlier, *on_ground)?;
                Self::queue(
                    writer,
                    &cb::MoveEntityPos {
                        entity_id: entity,
                        on_ground: *on_ground,
                        delta,
                    },
                )
            }
            Movement::PositionRotation {
                delta,
                yaw,
                pitch,
                on_ground,
            } => {
                let (earlier, delta) = client_deltas(writer.protocol(), delta);
                Self::relative_moves(writer, entity, earlier, *on_ground)?;
                Self::queue(
                    writer,
                    &cb::MoveEntityPosRot {
                        entity_id: entity,
                        on_ground: *on_ground,
                        delta,
                        y_rot: Angle(*yaw),
                        x_rot: Angle(*pitch),
                    },
                )
            }
            Movement::Rotation {
                yaw,
                pitch,
                on_ground,
            } => Self::queue(
                writer,
                &cb::MoveEntityRot {
                    entity_id: entity,
                    on_ground: *on_ground,
                    y_rot: Angle(*yaw),
                    x_rot: Angle(*pitch),
                },
            ),
            Movement::Sync {
                path,
                yaw,
                pitch,
                head_yaw,
                on_ground,
            } => Self::queue(
                writer,
                &cb::EntityPositionSync {
                    entity_id: entity,
                    position: match path {
                        CorePath::Linear(end) => PositionPath::Linear(wire_vec(*end)),
                        CorePath::Stepped(steps) => PositionPath::Stepped(
                            steps
                                .iter()
                                .map(|(position, ticks)| PositionStep {
                                    position: wire_vec(*position),
                                    tick_offset: *ticks,
                                })
                                .collect(),
                        ),
                    },
                    y_rot: *yaw,
                    x_rot: *pitch,
                    y_head_rot: *head_yaw,
                    on_ground: *on_ground,
                },
            ),
        }
    }

    fn relative_moves<W: PacketSink>(
        writer: &mut W,
        entity: i32,
        deltas: Vec<VecDelta>,
        on_ground: bool,
    ) -> Result<(), ConnectionError> {
        deltas.into_iter().try_for_each(|delta| {
            Self::queue(
                writer,
                &cb::MoveEntityPos {
                    entity_id: entity,
                    on_ground,
                    delta,
                },
            )
        })
    }

    fn entity_moved<W: PacketSink>(
        writer: &mut W,
        entity: i32,
        from: Vec3,
        to: Vec3,
        rotation: Option<Rotation>,
        on_ground: bool,
    ) -> Result<(), ConnectionError> {
        let moved = fixed(from.x) != fixed(to.x)
            || fixed(from.y) != fixed(to.y)
            || fixed(from.z) != fixed(to.z);
        match (moved, delta(from, to), rotation) {
            (false, _, Some(rotation)) => Self::queue(
                writer,
                &cb::MoveEntityRot {
                    entity_id: entity,
                    on_ground,
                    y_rot: Angle::from_degrees(rotation.yaw),
                    x_rot: Angle::from_degrees(rotation.pitch),
                },
            ),
            (false, _, None) => Ok(()),
            (true, Some(step), None) => Self::queue(
                writer,
                &cb::MoveEntityPos {
                    entity_id: entity,
                    on_ground,
                    delta: step,
                },
            ),
            (true, Some(step), Some(rotation)) => Self::queue(
                writer,
                &cb::MoveEntityPosRot {
                    entity_id: entity,
                    on_ground,
                    delta: step,
                    y_rot: Angle::from_degrees(rotation.yaw),
                    x_rot: Angle::from_degrees(rotation.pitch),
                },
            ),
            (true, None, rotation) => {
                let rotation = rotation.unwrap_or_default();
                Self::queue(
                    writer,
                    &cb::EntityPositionSync {
                        entity_id: entity,
                        position: PositionPath::Linear(wire_vec(to)),
                        y_rot: rotation.yaw,
                        x_rot: rotation.pitch,
                        y_head_rot: rotation.yaw,
                        on_ground,
                    },
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rspigot_core::events::{DeltaStep as CoreStep, MetadataEntry};
    use rspigot_domain::text::Component;
    use rspigot_domain::{BlockPos, EntityId};
    use rspigot_protocol::ids::play::clientbound as id;

    use super::*;
    use std::time::Duration;

    #[test]
    fn a_dye_color_state_encodes_with_the_dye_color_serializer() {
        assert_eq!(enum_state(StateKind::DyeColor), EnumState::DyeColor);
    }

    #[test]
    fn custom_dimension_types_index_after_the_vanilla_entries() {
        use rspigot_core::pack_data::registry_overlay::{
            OverlayEntry, RegistryOverlay, publish, published,
        };
        let vanilla = rspigot_data::registries::SYNCED
            .iter()
            .find(|registry| registry.id == "minecraft:dimension_type")
            .unwrap()
            .entries
            .len();
        let entry = |id: &str| OverlayEntry {
            id: id.to_owned(),
            json: "{}".to_owned(),
            data: Some(rspigot_nbt::Compound::new()),
        };
        let mut overlay = RegistryOverlay::default();
        overlay.insert("minecraft:dimension_type", entry("minecraft:overworld"));
        overlay.insert("minecraft:dimension_type", entry("demo:first"));
        overlay.insert("minecraft:dimension_type", entry("demo:second"));
        let before = published();
        publish(Some(std::sync::Arc::new(overlay)));
        let indexes = (
            dimension_type_index("minecraft:the_nether"),
            dimension_type_index("demo:first"),
            dimension_type_index("demo:second"),
            dimension_type_index("demo:missing"),
        );
        publish(before);
        assert_eq!(
            indexes.0,
            rspigot_data::registries::dimension_type_id("minecraft:the_nether").unwrap() as i32
        );
        assert_eq!(indexes.1, vanilla as i32);
        assert_eq!(indexes.2, vanilla as i32 + 1);
        assert_eq!(indexes.3, 0);
    }

    #[test]
    fn a_joining_player_tab_entry_carries_name_order_and_hat() {
        let entry = PlayerListEntry {
            profile: rspigot_domain::player::GameProfile {
                id: rspigot_domain::player::PlayerId(uuid::Uuid::from_u128(7)),
                name: "A".to_owned(),
                properties: Vec::new(),
            },
            game_mode: rspigot_domain::player::GameMode::Survival,
            latency_ms: 0,
            listed: true,
            display_name: None,
            list_order: 3,
            show_hat: false,
        };
        let sent = encode_events(ClientEvent::PlayerInfo(vec![entry]));
        assert_eq!(sent[0].0, id::PLAYER_INFO_UPDATE);
        let wire = <cb::PlayerInfoUpdate as rspigot_protocol::Decode>::decode(
            Protocol::V26_3,
            &mut sent[0].1.as_slice(),
        )
        .unwrap();
        for action in [
            PlayerInfoActions::UPDATE_DISPLAY_NAME,
            PlayerInfoActions::UPDATE_LIST_ORDER,
            PlayerInfoActions::UPDATE_HAT,
        ] {
            assert!(wire.actions.contains(action));
        }
        assert_eq!(wire.entries[0].list_order, 3);
        assert!(!wire.entries[0].show_hat);
    }

    #[test]
    fn a_hat_change_is_an_update_hat_only_packet() {
        let sent = encode_events(ClientEvent::PlayerInfoHat {
            player: rspigot_domain::player::PlayerId(uuid::Uuid::from_u128(7)),
            show_hat: false,
        });
        assert_eq!(sent[0].0, id::PLAYER_INFO_UPDATE);
        assert_eq!(sent[0].1[0], PlayerInfoActions::UPDATE_HAT.0);
        assert_eq!(sent[0].1.last(), Some(&0));
    }

    #[test]
    fn a_latency_refresh_is_an_update_latency_only_packet() {
        let sent = encode_events(ClientEvent::PlayerInfoLatency(vec![(
            rspigot_domain::player::PlayerId(uuid::Uuid::from_u128(7)),
            42,
        )]));
        assert_eq!(sent[0].0, id::PLAYER_INFO_UPDATE);
        assert_eq!(sent[0].1[0], PlayerInfoActions::UPDATE_LATENCY.0);
        assert_eq!(sent[0].1.last(), Some(&42));
    }

    #[test]
    fn server_data_carries_the_motd_and_the_icon() {
        let sent = encode_events(ClientEvent::ServerData {
            motd: Component::text("hi"),
            icon: Some(vec![1, 2]),
        });
        assert_eq!(sent[0].0, id::SERVER_DATA);
        assert!(sent[0].1.ends_with(&[1, 2, 1, 2]));
    }

    #[derive(Default)]
    struct Captured(Vec<(PacketKind, Vec<u8>)>);

    impl PacketSink for Captured {
        fn protocol(&self) -> Protocol {
            Protocol::V26_3
        }

        fn queue<P: Encode + ?Sized>(
            &mut self,
            kind: PacketKind,
            packet: &P,
        ) -> Result<(), ConnectionError> {
            let mut body = Vec::new();
            packet.encode(Protocol::V26_3, &mut body);
            self.0.push((kind, body));
            Ok(())
        }

        fn queue_prebuilt(&mut self, _: &[u8]) {}
    }

    #[derive(Default)]
    struct Prebuilt(Vec<Vec<u8>>);

    impl PacketSink for Prebuilt {
        fn protocol(&self) -> Protocol {
            Protocol::V26_3
        }

        fn queue<P: Encode + ?Sized>(
            &mut self,
            _: PacketKind,
            _: &P,
        ) -> Result<(), ConnectionError> {
            Ok(())
        }

        fn queue_prebuilt(&mut self, frame: &[u8]) {
            self.0.push(frame.to_vec());
        }
    }

    #[test]
    fn a_light_only_change_followed_by_touch_light_rebuilds_the_cached_chunk_frame() {
        let dimension = rspigot_domain::Identifier::minecraft("overworld");
        let cache = ChunkPacketCache::new(1 << 20, Duration::from_secs(10));
        let mut chunk = ChunkColumn::empty(
            rspigot_domain::ChunkPos::new(0, 0),
            rspigot_domain::world::WorldHeight::OVERWORLD,
            rspigot_domain::BiomeId(0),
        );
        let mut sink = Prebuilt::default();
        Encoder::chunk(&mut sink, &dimension, &chunk, &cache, None).unwrap();
        Encoder::chunk(&mut sink, &dimension, &chunk, &cache, None).unwrap();
        assert_eq!(sink.0[0], sink.0[1]);
        chunk.light.block[3] = Some(rspigot_domain::chunk::LightArray::filled(7));
        chunk.touch_light();
        Encoder::chunk(&mut sink, &dimension, &chunk, &cache, None).unwrap();
        assert_ne!(sink.0[0], sink.0[2]);
        assert!(sink.0[2].windows(4).any(|w| w == [0x77; 4]));
        assert!(!sink.0[0].windows(4).any(|w| w == [0x77; 4]));
    }

    fn encode_events(event: ClientEvent) -> Vec<(PacketKind, Vec<u8>)> {
        encode(event)
    }

    fn encode(event: ClientEvent) -> Vec<(PacketKind, Vec<u8>)> {
        let mut sink = Captured::default();
        Encoder::new(false)
            .encode(
                &event,
                &mut sink,
                &ChunkPacketCache::new(1024, Duration::from_secs(10)),
                None,
                0,
            )
            .unwrap();
        sink.0
    }

    fn signed(index: i32, signature: u8, seen: &[u8]) -> ClientEvent {
        ClientEvent::SignedChat(std::sync::Arc::new(rspigot_core::events::SignedChat {
            sender: rspigot_domain::player::PlayerId(uuid::Uuid::from_u128(1)),
            sender_name: Component::text("Alex"),
            index,
            signature: DomainSignature([signature; 256]),
            content: "hi".to_owned(),
            timestamp_ms: 7,
            salt: 3,
            last_seen: seen
                .iter()
                .map(|byte| DomainSignature([*byte; 256]))
                .collect(),
            unsigned_content: None,
        }))
    }

    fn encode_all(events: Vec<ClientEvent>) -> Vec<(PacketKind, Vec<u8>)> {
        let mut sink = Captured::default();
        let mut encoder = Encoder::new(false);
        for event in events {
            encoder
                .encode(
                    &event,
                    &mut sink,
                    &ChunkPacketCache::new(1024, Duration::from_secs(10)),
                    None,
                    0,
                )
                .unwrap();
        }
        sink.0
    }

    fn last_seen_of(body: &[u8]) -> Vec<u8> {
        let content_at = 1 + 16 + 1 + 1 + 256;
        let after = content_at + 1 + 2 + 8 + 8;
        let count = body[after] as usize;
        let mut at = after + 1;
        let mut packed = Vec::new();
        for _ in 0..count {
            let value = body[at];
            packed.push(value);
            at += if value == 0 { 1 + 256 } else { 1 };
        }
        packed
    }

    #[test]
    fn a_signed_chat_is_a_player_chat_with_a_running_global_index() {
        let packets = encode_all(vec![signed(0, 0xAA, &[]), signed(1, 0xBB, &[0xAA])]);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].0, id::PLAYER_CHAT);
        let first = &packets[0].1;
        assert_eq!(first[0], 0);
        assert_eq!(&first[1..17], &uuid::Uuid::from_u128(1).into_bytes());
        assert_eq!(&first[17..19], &[0, 1]);
        assert_eq!(&first[19..21], &[0xAA, 0xAA]);
        assert_eq!(&first[19 + 256..19 + 256 + 3], &[2, b'h', b'i']);
        assert_eq!(packets[1].1[0], 1);
    }

    #[test]
    fn the_second_message_references_the_first_by_its_cache_index() {
        let packets = encode_all(vec![
            signed(0, 0xAA, &[]),
            signed(1, 0xBB, &[0xAA]),
            signed(2, 0xCC, &[0xAA, 0xBB]),
        ]);
        assert_eq!(last_seen_of(&packets[0].1), Vec::<u8>::new());
        assert_eq!(last_seen_of(&packets[1].1), vec![1]);
        assert_eq!(last_seen_of(&packets[2].1), vec![2, 1]);
    }

    #[test]
    fn a_message_the_receiver_never_saw_is_sent_in_full() {
        let packets = encode_all(vec![signed(0, 0xBB, &[0xAA])]);
        assert_eq!(last_seen_of(&packets[0].1), vec![0]);
    }

    #[test]
    fn delete_chat_uses_the_cache_index_or_the_full_signature() {
        let known = DomainSignature([0xAA; 256]);
        let packets = encode_all(vec![
            signed(0, 0xAA, &[]),
            ClientEvent::DeleteChat { signature: known },
            ClientEvent::DeleteChat {
                signature: DomainSignature([0xEE; 256]),
            },
        ]);
        assert_eq!(packets[1], (id::DELETE_CHAT, vec![1]));
        assert_eq!(packets[2].0, id::DELETE_CHAT);
        assert_eq!(&packets[2].1[..2], &[0, 0xEE]);
        assert_eq!(packets[2].1.len(), 257);
    }

    #[test]
    fn chat_sessions_are_the_initialize_chat_action() {
        let event = ClientEvent::ChatSessions(vec![(
            rspigot_domain::player::PlayerId(uuid::Uuid::from_u128(1)),
            rspigot_core::events::ChatSessionKey {
                session: uuid::Uuid::from_u128(2),
                expires_at_ms: 3,
                public_key: vec![9, 8],
                key_signature: vec![7],
            },
        )]);
        let mut expected = vec![0x02, 1];
        expected.extend(uuid::Uuid::from_u128(1).into_bytes());
        expected.push(1);
        expected.extend(uuid::Uuid::from_u128(2).into_bytes());
        expected.extend(3i64.to_be_bytes());
        expected.extend([2, 9, 8, 1, 7]);
        assert_eq!(encode(event), vec![(id::PLAYER_INFO_UPDATE, expected)]);
    }

    #[test]
    fn bundle_delimiter_is_an_empty_packet() {
        assert_eq!(
            encode(ClientEvent::BundleDelimiter),
            vec![(id::BUNDLE_DELIMITER, Vec::new())]
        );
    }

    #[test]
    fn a_tag_query_answer_is_a_transaction_and_a_nameless_compound() {
        let found = ClientEvent::TagQuery {
            transaction: 4,
            tag: Some(rspigot_nbt::Compound::new().with("n", 5i32)),
        };
        assert_eq!(
            encode(found),
            vec![(id::TAG_QUERY, vec![4, 10, 3, 0, 1, b'n', 0, 0, 0, 5, 0])]
        );
        let missing = ClientEvent::TagQuery {
            transaction: 4,
            tag: None,
        };
        assert_eq!(encode(missing), vec![(id::TAG_QUERY, vec![4, 0])]);
    }

    #[test]
    fn linear_position_move_golden_bytes() {
        let event = ClientEvent::EntityMove {
            entity: EntityId(5),
            movement: Movement::Position {
                delta: MoveDelta::Linear {
                    xa: 0,
                    ya: -2048,
                    za: 1,
                },
                on_ground: true,
            },
        };
        assert_eq!(
            encode(event),
            vec![(id::MOVE_ENTITY_POS, vec![5, 1, 0, 0, 0xF8, 0x00, 0, 1])]
        );
    }

    #[test]
    fn stepped_position_rotation_move_golden_bytes() {
        let event = ClientEvent::EntityMove {
            entity: EntityId(1),
            movement: Movement::PositionRotation {
                delta: MoveDelta::Stepped(vec![CoreStep {
                    ticks: 3,
                    xa: 0,
                    ya: -2048,
                    za: 0,
                }]),
                yaw: 64,
                pitch: 192,
                on_ground: false,
            },
        };
        assert_eq!(
            encode(event),
            vec![(
                id::MOVE_ENTITY_POS_ROT,
                vec![1, 2, 3, 0, 0, 0xF8, 0x00, 0, 0, 64, 192]
            )]
        );
    }

    #[test]
    fn rotation_move_puts_on_ground_before_the_angles() {
        let event = ClientEvent::EntityMove {
            entity: EntityId(9),
            movement: Movement::Rotation {
                yaw: 1,
                pitch: 2,
                on_ground: true,
            },
        };
        assert_eq!(encode(event), vec![(id::MOVE_ENTITY_ROT, vec![9, 1, 1, 2])]);
    }

    #[test]
    fn position_sync_golden_bytes() {
        let event = ClientEvent::EntityMove {
            entity: EntityId(2),
            movement: Movement::Sync {
                path: CorePath::Linear(Vec3::new(1.0, 64.0, -2.5)),
                yaw: 90.0,
                pitch: 0.0,
                head_yaw: 0.0,
                on_ground: true,
            },
        };
        let mut expected = vec![2, 0];
        expected.extend_from_slice(&1.0f64.to_be_bytes());
        expected.extend_from_slice(&64.0f64.to_be_bytes());
        expected.extend_from_slice(&(-2.5f64).to_be_bytes());
        expected.extend_from_slice(&90.0f32.to_be_bytes());
        expected.extend_from_slice(&0.0f32.to_be_bytes());
        expected.push(1);
        assert_eq!(encode(event), vec![(id::ENTITY_POSITION_SYNC, expected)]);
    }

    #[test]
    fn falling_block_start_pos_metadata_golden_bytes() {
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(3),
            kind: EntityKind::FallingBlock,
            entries: vec![MetadataEntry {
                index: 8,
                value: MetadataValue::BlockPos(BlockPos::new(1, 64, -1)),
            }],
        };
        let packed: i64 = (1i64 << 38) | (0x3FF_FFFF << 12) | 64;
        let mut expected = vec![3, 8, 10];
        expected.extend_from_slice(&packed.to_be_bytes());
        expected.push(0xFF);
        assert_eq!(encode(event), vec![(id::SET_ENTITY_DATA, expected)]);
    }

    #[test]
    fn particle_metadata_golden_bytes_for_breath_and_effect_clouds() {
        let breath = rspigot_data::registries::static_index(
            "minecraft:particle_type",
            "minecraft:dragon_breath",
        )
        .unwrap();
        let effect = rspigot_data::registries::static_index(
            "minecraft:particle_type",
            "minecraft:entity_effect",
        )
        .unwrap();
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(5),
            kind: EntityKind::Other(
                registry_id("minecraft:entity_type", "minecraft:area_effect_cloud").into(),
            ),
            entries: vec![
                MetadataEntry {
                    index: 10,
                    value: MetadataValue::Particle(ParticleSetting::Power {
                        name: "minecraft:dragon_breath".to_owned(),
                        power: 1.0,
                    }),
                },
                MetadataEntry {
                    index: 10,
                    value: MetadataValue::Particle(ParticleSetting::Color {
                        name: "minecraft:entity_effect".to_owned(),
                        argb: -1,
                    }),
                },
            ],
        };
        let mut expected = vec![5, 10, 16, u8::try_from(breath).unwrap()];
        expected.extend_from_slice(&1.0f32.to_be_bytes());
        expected.extend_from_slice(&[10, 16, u8::try_from(effect).unwrap()]);
        expected.extend_from_slice(&(-1i32).to_be_bytes());
        expected.push(0xFF);
        assert_eq!(encode(event), vec![(id::SET_ENTITY_DATA, expected)]);
    }

    #[test]
    fn dragon_phase_and_crystal_beam_metadata_golden_bytes() {
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(9),
            kind: EntityKind::Other(
                registry_id("minecraft:entity_type", "minecraft:ender_dragon").into(),
            ),
            entries: vec![
                MetadataEntry {
                    index: 16,
                    value: MetadataValue::VarInt(4),
                },
                MetadataEntry {
                    index: 8,
                    value: MetadataValue::OptionalBlockPos(None),
                },
            ],
        };
        assert_eq!(
            encode(event),
            vec![(id::SET_ENTITY_DATA, vec![9, 16, 1, 4, 8, 11, 0, 0xFF])]
        );
    }

    fn stone(count: u8) -> rspigot_domain::item::Slot {
        Some(ItemStack::new(
            rspigot_domain::ItemId(1),
            std::num::NonZeroU8::new(count).unwrap(),
        ))
    }

    #[test]
    fn cursor_item_golden_bytes() {
        assert_eq!(
            encode(ClientEvent::CursorItem(stone(3))),
            vec![(id::SET_CURSOR_ITEM, vec![3, 1, 0, 0])]
        );
        assert_eq!(
            encode(ClientEvent::CursorItem(None)),
            vec![(id::SET_CURSOR_ITEM, vec![0])]
        );
    }

    #[test]
    fn player_inventory_slot_golden_bytes() {
        assert_eq!(
            encode(ClientEvent::PlayerInventorySlot {
                slot: 40,
                stack: stone(2),
            }),
            vec![(id::SET_PLAYER_INVENTORY, vec![40, 2, 1, 0, 0])]
        );
    }

    #[test]
    fn inventory_content_carries_the_cursor_golden_bytes() {
        assert_eq!(
            encode(ClientEvent::InventoryContent {
                state_id: 7,
                slots: vec![None, stone(64)],
                carried: stone(5),
            }),
            vec![(
                id::CONTAINER_SET_CONTENT,
                vec![0, 7, 2, 0, 64, 1, 0, 0, 5, 1, 0, 0]
            )]
        );
        assert_eq!(
            encode(ClientEvent::InventorySlot {
                state_id: 8,
                slot: 0,
                stack: None,
            }),
            vec![(id::CONTAINER_SET_SLOT, vec![0, 8, 0, 0, 0])]
        );
    }

    #[test]
    fn block_events_carry_the_action_the_data_and_the_block() {
        let packets = encode(ClientEvent::BlockEvent {
            pos: BlockPos::new(1, 64, 2),
            action: 1,
            data: 2,
            block: 130,
        });
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, id::BLOCK_EVENT);
        assert_eq!(&packets[0].1[8..], &[1, 2, 130, 1]);
    }

    #[test]
    fn merchant_offers_carry_the_base_costs_the_stock_and_the_price_state() {
        use rspigot_domain::ItemId;
        use rspigot_domain::entity::trading::{ItemCost, MerchantOffer};
        let mut water = ItemCost::new(ItemId(5), 1);
        water.components.insert(
            "minecraft:potion_contents",
            rspigot_nbt::Compound::new().with("potion", "minecraft:water"),
        );
        let mut offer = MerchantOffer::new(
            water,
            Some(ItemCost::new(ItemId(6), 2)),
            ItemStack::new(ItemId(7), std::num::NonZeroU8::new(3).unwrap()),
            12,
            5,
            0.5,
        );
        offer.uses = 12;
        offer.special_price_diff = -2;
        offer.demand = 7;
        let packets = encode(ClientEvent::MerchantOffers {
            window: 4,
            offers: vec![offer],
            level: 3,
            xp: 99,
            show_progress: true,
            can_restock: false,
        });
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, id::MERCHANT_OFFERS);
        let body = &packets[0].1;
        let potion_contents = rspigot_data::registries::static_index(
            "minecraft:data_component_type",
            "minecraft:potion_contents",
        )
        .unwrap() as u8;
        assert_eq!(&body[..6], &[4, 1, 5, 1, 1, potion_contents]);
        let tail = &body[body.len() - 31..];
        assert_eq!(
            tail,
            &[
                2, 0, 1, 0, 0, 0, 12, 0, 0, 0, 12, 0, 0, 0, 5, 0xFF, 0xFF, 0xFF, 0xFE, 0x3F, 0, 0,
                0, 0, 0, 0, 7, 3, 99, 1, 0
            ]
        );
    }

    #[test]
    fn container_data_carries_the_window_the_property_and_the_value() {
        assert_eq!(
            encode(ClientEvent::ContainerData {
                window: 2,
                id: 3,
                value: 200
            }),
            vec![(id::CONTAINER_SET_DATA, vec![2, 0, 3, 0, 200])]
        );
    }

    #[test]
    fn container_windows_carry_their_id() {
        assert_eq!(
            encode(ClientEvent::ContainerContent {
                window: 3,
                state_id: 7,
                slots: vec![None, stone(64)],
                carried: None,
            }),
            vec![(id::CONTAINER_SET_CONTENT, vec![3, 7, 2, 0, 64, 1, 0, 0, 0])]
        );
        assert_eq!(
            encode(ClientEvent::ContainerSlot {
                window: 3,
                state_id: 8,
                slot: 26,
                stack: None,
            }),
            vec![(id::CONTAINER_SET_SLOT, vec![3, 8, 0, 26, 0])]
        );
        assert_eq!(
            encode(ClientEvent::ContainerClose(3)),
            vec![(id::CONTAINER_CLOSE, vec![3])]
        );
    }

    #[test]
    fn opening_a_screen_starts_with_the_window_and_the_menu_type() {
        let packets = encode(ClientEvent::OpenScreen {
            window: 5,
            menu: 2,
            title: rspigot_domain::text::Component::translatable("container.chest", Vec::new()),
        });
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, id::OPEN_SCREEN);
        assert_eq!(&packets[0].1[..2], &[5, 2]);
    }

    #[test]
    fn positional_sound_golden_bytes() {
        let event = ClientEvent::Sound {
            sound: "minecraft:entity.cow.hurt",
            source: CoreSoundSource::Neutral,
            position: Vec3::new(0.5, 64.0, -2.56),
            volume: 0.4,
            pitch: 1.0,
            seed: 0x0102_0304_0506_0708,
        };
        let mut expected = vec![0xC4, 0x03, 6];
        expected.extend_from_slice(&4i32.to_be_bytes());
        expected.extend_from_slice(&512i32.to_be_bytes());
        expected.extend_from_slice(&(-20i32).to_be_bytes());
        expected.extend_from_slice(&0.4f32.to_be_bytes());
        expected.extend_from_slice(&1.0f32.to_be_bytes());
        expected.extend_from_slice(&0x0102_0304_0506_0708i64.to_be_bytes());
        assert_eq!(encode(event), vec![(id::SOUND, expected)]);
        let unknown = ClientEvent::Sound {
            sound: "minecraft:nope",
            source: CoreSoundSource::Neutral,
            position: Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            seed: 0,
        };
        assert!(encode(unknown).is_empty());
    }

    #[test]
    fn a_named_sound_is_a_reference_when_registered_and_direct_otherwise() {
        let make = |sound: &str| ClientEvent::NamedSound {
            sound: sound.to_owned(),
            source: rspigot_core::events::SoundSource::Master,
            position: rspigot_domain::Vec3::new(1.0, 2.0, 3.0),
            volume: 1.0,
            pitch: 1.0,
            seed: 0,
        };
        let known = encode(make("minecraft:entity.villager.no"));
        let custom = encode(make("pack:thing"));
        assert_eq!(known.len(), 1);
        assert_eq!(custom.len(), 1);
        assert_eq!(known[0].0, id::SOUND);
        assert_eq!(custom[0].1[0], 0);
        assert_ne!(known[0].1[0], 0);
    }

    #[test]
    fn stop_sound_sends_the_flags_source_and_name() {
        let packets = encode(ClientEvent::StopSound {
            source: Some(rspigot_core::events::SoundSource::Records),
            sound: None,
        });
        assert_eq!(packets, vec![(id::STOP_SOUND, vec![1, 2])]);
    }

    #[test]
    fn ticking_state_and_step_golden_bytes() {
        let state = encode(ClientEvent::TickingState {
            rate: 20.0,
            frozen: true,
        });
        assert_eq!(state.len(), 1);
        assert_eq!(state[0].0, id::TICKING_STATE);
        assert_eq!(state[0].1, vec![0x41, 0xa0, 0, 0, 1]);
        assert_eq!(
            encode(ClientEvent::TickingStep(3)),
            vec![(id::TICKING_STEP, vec![3])]
        );
    }

    #[test]
    fn the_border_is_sent_as_an_initialize_border_packet() {
        let packets = encode(ClientEvent::Border(
            rspigot_domain::world_border::WorldBorder::default().view(0),
        ));
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, id::INITIALIZE_BORDER);
        assert_eq!(&packets[0].1[..8], &0.0f64.to_be_bytes());
        assert_eq!(&packets[0].1[16..24], &59_999_968.0f64.to_be_bytes());
    }

    #[test]
    fn a_transfer_sends_the_host_and_port() {
        let packets = encode(ClientEvent::Transfer {
            host: "x.y".to_owned(),
            port: 1,
        });
        assert_eq!(packets, vec![(id::TRANSFER, vec![3, b'x', b'.', b'y', 1])]);
    }

    #[test]
    fn projectile_power_ping_teleport_and_minecart_moves_encode_from_the_wire_layouts() {
        use rspigot_core::events::MinecartStep;
        let power = encode(ClientEvent::ProjectilePower {
            entity: EntityId(300),
            power: 0.1,
        });
        assert_eq!(power[0].0, id::PROJECTILE_POWER);
        assert_eq!(&power[0].1[..2], &[0xac, 0x02]);
        assert_eq!(power[0].1.len(), 10);
        assert_eq!(
            encode(ClientEvent::Ping(7)),
            vec![(id::PING, vec![0, 0, 0, 7])]
        );
        let teleport = encode(ClientEvent::EntityTeleport {
            entity: EntityId(5),
            position: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::ZERO,
            rotation: Rotation::new(90.0, 0.0),
            on_ground: true,
        });
        assert_eq!(teleport[0].0, id::TELEPORT_ENTITY);
        assert_eq!(teleport[0].1.len(), 1 + 24 + 24 + 4 + 4 + 4 + 1);
        let step = MinecartStep {
            position: Vec3::new(1.0, 2.0, 3.0),
            movement: Vec3::ZERO,
            rotation: Rotation::new(90.0, 0.0),
            weight: 1.0,
        };
        let moved = encode(ClientEvent::MinecartMove {
            entity: EntityId(9),
            steps: vec![step, step],
        });
        assert_eq!(moved[0].0, id::MOVE_MINECART_ALONG_TRACK);
        assert_eq!(&moved[0].1[..2], &[9, 2]);
        assert_eq!(moved[0].1.len(), 2 + 2 * 54);
    }

    #[test]
    fn a_light_update_carries_only_the_sections_of_its_patch() {
        use rspigot_protocol::codec::decode_exact;
        let lit = DomainLight::filled(15);
        let packets = encode(ClientEvent::LightUpdate {
            chunk: ChunkPos::new(0, 0),
            light: Box::new(rspigot_core::lighting::LightPatch {
                sky: vec![(3, Some(lit.clone())), (5, None)],
                block: vec![(7, Some(DomainLight::filled(0)))],
            }),
        });
        assert_eq!(packets[0].0, id::LIGHT_UPDATE);
        let packet: cb::LightUpdate =
            decode_exact(Protocol::V26_3, &packets[0].1).expect("decodes");
        assert_eq!(packet.light.sky_y_mask, ByteBitSet::from_bits([3]));
        assert_eq!(packet.light.empty_sky_y_mask, ByteBitSet::from_bits([5]));
        assert_eq!(packet.light.block_y_mask, ByteBitSet::from_bits([]));
        assert_eq!(packet.light.empty_block_y_mask, ByteBitSet::from_bits([7]));
        assert_eq!(packet.light.sky_updates.len(), 1);
        assert_eq!(packet.light.sky_updates[0].as_ref(), lit.as_bytes());
        assert!(packet.light.block_updates.is_empty());
    }

    #[test]
    fn light_updates_and_section_block_batches_encode() {
        let packets = encode(ClientEvent::LightUpdate {
            chunk: ChunkPos::new(1, -2),
            light: Box::new(rspigot_core::lighting::LightPatch {
                sky: Vec::new(),
                block: Vec::new(),
            }),
        });
        assert_eq!(packets[0].0, id::LIGHT_UPDATE);
        assert_eq!(&packets[0].1[..2], &[1, 254]);
        let batch = encode(ClientEvent::SectionBlocks {
            chunk: ChunkPos::new(0, 0),
            section: 4,
            changes: vec![
                (BlockPos::new(1, 64, 2), rspigot_domain::BlockStateId(1)),
                (BlockPos::new(3, 65, 4), rspigot_domain::BlockStateId(2)),
            ],
        });
        assert_eq!(batch[0].0, id::SECTION_BLOCKS_UPDATE);
        assert_eq!(batch[0].1[8], 2);
    }

    #[test]
    fn swing_camera_and_rotation_golden_bytes() {
        let swing = encode(ClientEvent::EntitySwing {
            entity: EntityId(5),
            hand: Hand::Off,
            style: SwingStyle::Stab,
            duration: 10,
        });
        assert_eq!(swing, vec![(id::SWING_ANIMATION, vec![5, 1, 2, 10])]);
        assert_eq!(
            encode(ClientEvent::Camera(EntityId(300))),
            vec![(id::SET_CAMERA, vec![0xac, 0x02])]
        );
        let turned = encode(ClientEvent::PlayerRotation {
            yaw: 90.0,
            pitch: 0.0,
        });
        assert_eq!(turned.len(), 1);
        assert_eq!(turned[0].0, id::PLAYER_ROTATION);
        assert_eq!(turned[0].1[4], 0);
    }

    #[test]
    fn move_vehicle_correction_encodes_position_delta_and_rotation() {
        let packets = encode(ClientEvent::MoveVehicle {
            position: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::ZERO,
            rotation: Rotation::new(90.0, 10.0),
        });
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, id::MOVE_VEHICLE);
        assert_eq!(packets[0].1.len(), 24 + 24 + 8);
        assert_eq!(&packets[0].1[..8], &1.0f64.to_be_bytes());
    }

    #[test]
    fn effect_particle_list_metadata_golden_bytes() {
        let effect = rspigot_data::registries::static_index(
            "minecraft:particle_type",
            "minecraft:entity_effect",
        )
        .unwrap();
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(5),
            kind: EntityKind::Player,
            entries: vec![MetadataEntry {
                index: 10,
                value: MetadataValue::Particles(vec![ParticleSetting::Color {
                    name: "minecraft:entity_effect".to_owned(),
                    argb: -1,
                }]),
            }],
        };
        let mut expected = vec![5, 10, 17, 1, u8::try_from(effect).unwrap()];
        expected.extend_from_slice(&(-1i32).to_be_bytes());
        expected.push(0xFF);
        assert_eq!(encode(event), vec![(id::SET_ENTITY_DATA, expected)]);
    }

    #[test]
    fn entity_events_golden_bytes() {
        let death = ClientEvent::EntityStatus {
            entity: EntityId(0x0102),
            status: EntityStatus::Death,
        };
        assert_eq!(encode(death), vec![(id::ENTITY_EVENT, vec![0, 0, 1, 2, 3])]);
        let poof = ClientEvent::EntityStatus {
            entity: EntityId(7),
            status: EntityStatus::Poof,
        };
        assert_eq!(encode(poof), vec![(id::ENTITY_EVENT, vec![0, 0, 0, 7, 60])]);
        let broke = ClientEvent::EntityStatus {
            entity: EntityId(7),
            status: EntityStatus::EquipmentBreak(CoreSlot::MainHand),
        };
        assert_eq!(
            encode(broke),
            vec![(id::ENTITY_EVENT, vec![0, 0, 0, 7, 47])]
        );
        let body = ClientEvent::EntityStatus {
            entity: EntityId(7),
            status: EntityStatus::EquipmentBreak(CoreSlot::Body),
        };
        assert_eq!(encode(body), vec![(id::ENTITY_EVENT, vec![0, 0, 0, 7, 65])]);
    }

    fn named(name: &str) -> rspigot_domain::ItemId {
        let id = rspigot_data::registries::static_index("minecraft:item", name).unwrap();
        rspigot_domain::ItemId(u16::try_from(id).unwrap())
    }

    #[test]
    fn damaged_sword_slot_carries_the_damage_component() {
        let mut sword = ItemStack::new(named("minecraft:diamond_sword"), std::num::NonZeroU8::MIN);
        sword.components.insert("minecraft:damage", 12);
        let event = ClientEvent::InventorySlot {
            state_id: 3,
            slot: 36,
            stack: Some(sword),
        };
        assert_eq!(
            encode(event),
            vec![(
                id::CONTAINER_SET_SLOT,
                vec![0, 3, 0, 36, 1, 0x9A, 0x08, 1, 0, 3, 12]
            )]
        );
    }

    #[test]
    fn potion_and_ominous_components_golden_bytes() {
        let mut arrow = ItemStack::new(named("minecraft:tipped_arrow"), std::num::NonZeroU8::MIN);
        arrow.components.insert(
            "minecraft:potion_contents",
            rspigot_nbt::Compound::new().with("potion", "minecraft:poison"),
        );
        let wire = stack(Ids::of(Protocol::V26_3), &Some(arrow));
        let mut body = Vec::new();
        wire.encode(Protocol::V26_3, &mut body);
        assert_eq!(body, vec![1, 0xA4, 0x0B, 1, 0, 53, 1, 28, 0, 0, 0]);
        let mut bottle =
            ItemStack::new(named("minecraft:ominous_bottle"), std::num::NonZeroU8::MIN);
        bottle
            .components
            .insert("minecraft:ominous_bottle_amplifier", 4);
        let mut body = Vec::new();
        stack(Ids::of(Protocol::V26_3), &Some(bottle)).encode(Protocol::V26_3, &mut body);
        assert_eq!(body, vec![1, 0xF9, 0x0C, 1, 0, 65, 4]);
        let mut stew = ItemStack::new(named("minecraft:suspicious_stew"), std::num::NonZeroU8::MIN);
        stew.components.insert(
            "minecraft:suspicious_stew_effects",
            rspigot_nbt::Tag::List(vec![rspigot_nbt::Tag::Compound(
                rspigot_nbt::Compound::new()
                    .with("id", "minecraft:fire_resistance")
                    .with("duration", 60),
            )]),
        );
        let mut body = Vec::new();
        stack(Ids::of(Protocol::V26_3), &Some(stew)).encode(Protocol::V26_3, &mut body);
        let effect = rspigot_data::registries::static_index(
            "minecraft:mob_effect",
            "minecraft:fire_resistance",
        )
        .unwrap();
        let component = crate::components::component_type(
            Ids::of(Protocol::V26_3),
            "minecraft:suspicious_stew_effects",
        )
        .unwrap();
        assert_eq!(
            body[body.len() - 6..],
            [
                1,
                0,
                u8::try_from(component).unwrap(),
                1,
                u8::try_from(effect).unwrap(),
                60
            ]
        );
        let mut unknown = ItemStack::new(named("minecraft:stick"), std::num::NonZeroU8::MIN);
        unknown.components.insert("minecraft:custom_data", 1);
        let mut body = Vec::new();
        stack(Ids::of(Protocol::V26_3), &Some(unknown)).encode(Protocol::V26_3, &mut body);
        assert_eq!(body[body.len() - 2..], [0, 0]);
    }

    fn component_bytes(name: &str, value: impl Into<rspigot_nbt::Tag>) -> Vec<u8> {
        component_value(Ids::of(Protocol::V26_3), name, &value.into())
            .expect(name)
            .data
    }

    #[test]
    fn the_fish_bucket_components_encode_their_ids() {
        assert_eq!(component_bytes("minecraft:salmon/size", "large"), vec![2]);
        assert_eq!(
            component_bytes("minecraft:tropical_fish/pattern", "betty"),
            vec![0x81, 0x08]
        );
        assert_eq!(
            component_bytes("minecraft:tropical_fish/base_color", "red"),
            vec![14]
        );
        assert_eq!(
            component_bytes("minecraft:tropical_fish/pattern_color", "white"),
            vec![0]
        );
    }

    fn explosion_tag() -> rspigot_nbt::Compound {
        rspigot_nbt::Compound::new()
            .with("shape", "star")
            .with(
                "colors",
                rspigot_nbt::Tag::List(vec![
                    rspigot_nbt::Tag::Int(0xB3312C),
                    rspigot_nbt::Tag::Int(0x253192),
                ]),
            )
            .with("has_trail", true)
    }

    fn explosion_bytes() -> Vec<u8> {
        let mut bytes = vec![2, 2];
        bytes.extend_from_slice(&0xB3312Ci32.to_be_bytes());
        bytes.extend_from_slice(&0x253192i32.to_be_bytes());
        bytes.extend_from_slice(&[0, 1, 0]);
        bytes
    }

    #[test]
    fn dye_and_firework_components_golden_bytes() {
        assert_eq!(
            component_bytes("minecraft:dyed_color", 0xB02E26),
            0xB02E26i32.to_be_bytes()
        );
        assert_eq!(component_bytes("minecraft:base_color", "red"), vec![14]);
        assert_eq!(
            component_bytes("minecraft:firework_explosion", explosion_tag()),
            explosion_bytes()
        );
        let fireworks = rspigot_nbt::Compound::new()
            .with("flight_duration", rspigot_nbt::Tag::Byte(2))
            .with(
                "explosions",
                rspigot_nbt::Tag::List(vec![rspigot_nbt::Tag::Compound(explosion_tag())]),
            );
        let mut expected = vec![2, 1];
        expected.extend(explosion_bytes());
        assert_eq!(component_bytes("minecraft:fireworks", fireworks), expected);
        let bare = rspigot_nbt::Compound::new().with("flight_duration", rspigot_nbt::Tag::Byte(3));
        assert_eq!(component_bytes("minecraft:fireworks", bare), vec![3, 0]);
    }

    #[test]
    fn name_lore_and_enchantments_golden_bytes() {
        assert_eq!(
            component_bytes("minecraft:custom_name", "A"),
            vec![8, 0, 1, b'A']
        );
        let lore = rspigot_nbt::Tag::List(vec![
            rspigot_nbt::Tag::String("A".to_owned()),
            rspigot_nbt::Tag::String("B".to_owned()),
        ]);
        assert_eq!(
            component_bytes("minecraft:lore", lore),
            vec![2, 8, 0, 1, b'A', 8, 0, 1, b'B']
        );
        let id =
            rspigot_data::registries::synced_index("minecraft:enchantment", "minecraft:sharpness")
                .unwrap();
        let expected = vec![1, u8::try_from(id).unwrap(), 5];
        assert_eq!(
            component_bytes(
                "minecraft:enchantments",
                rspigot_nbt::Compound::new().with("minecraft:sharpness", 5)
            ),
            expected
        );
        let levels = rspigot_nbt::Compound::new().with("minecraft:sharpness", 5);
        assert_eq!(
            component_bytes(
                "minecraft:enchantments",
                rspigot_nbt::Compound::new().with("levels", levels)
            ),
            expected
        );
        let styled = rspigot_nbt::Compound::new()
            .with("text", "A")
            .with("color", "gold");
        let mut gold = Vec::new();
        rspigot_nbt::write_network(&mut gold, &rspigot_nbt::Tag::Compound(styled.clone()));
        assert_eq!(component_bytes("minecraft:custom_name", styled), gold);
        let unknown = rspigot_nbt::Compound::new().with("minecraft:nope", 1);
        assert!(
            component_value(
                Ids::of(Protocol::V26_3),
                "minecraft:enchantments",
                &rspigot_nbt::Tag::Compound(unknown)
            )
            .is_none()
        );
        let too_long = rspigot_nbt::Tag::List(vec![rspigot_nbt::Tag::String("A".to_owned()); 257]);
        assert!(component_value(Ids::of(Protocol::V26_3), "minecraft:lore", &too_long).is_none());
    }

    #[test]
    fn a_reset_name_reaches_the_client_without_italic() {
        let name = rspigot_domain::entity::save::component_to_tag(&Component::from_section_codes(
            "§rPlain",
        ));
        let bytes = component_bytes("minecraft:custom_name", name);
        let Some(rspigot_nbt::Tag::Compound(sent)) =
            rspigot_nbt::read_network(&mut bytes.as_slice()).unwrap()
        else {
            panic!("the name is sent as a compound");
        };
        assert_eq!(sent.get_str("text"), Some("Plain"));
        for flag in [
            "bold",
            "italic",
            "underlined",
            "strikethrough",
            "obfuscated",
        ] {
            assert_eq!(sent.get(flag), Some(&rspigot_nbt::Tag::Byte(0)), "{flag}");
        }
        assert!(sent.get("color").is_none());
    }

    #[test]
    fn the_trim_component_names_its_material_then_its_pattern_by_registry_id() {
        let trim = rspigot_nbt::Compound::new()
            .with("material", "minecraft:copper")
            .with("pattern", "minecraft:bolt");
        let material =
            rspigot_data::registries::synced_index("minecraft:trim_material", "minecraft:copper")
                .unwrap();
        let pattern =
            rspigot_data::registries::synced_index("minecraft:trim_pattern", "minecraft:bolt")
                .unwrap();
        assert_eq!(
            component_bytes("minecraft:trim", trim),
            vec![
                u8::try_from(material + 1).unwrap(),
                u8::try_from(pattern + 1).unwrap()
            ]
        );
        let unknown = rspigot_nbt::Compound::new()
            .with("material", "minecraft:nope")
            .with("pattern", "minecraft:bolt");
        assert!(
            component_value(
                Ids::of(Protocol::V26_3),
                "minecraft:trim",
                &rspigot_nbt::Tag::Compound(unknown)
            )
            .is_none()
        );
    }

    #[test]
    fn banner_and_pot_components_golden_bytes() {
        let stripe = rspigot_data::registries::synced_index(
            "minecraft:banner_pattern",
            "minecraft:stripe_bottom",
        )
        .unwrap();
        let layer = rspigot_nbt::Compound::new()
            .with("pattern", "minecraft:stripe_bottom")
            .with("color", "red");
        assert_eq!(
            component_bytes(
                "minecraft:banner_patterns",
                rspigot_nbt::Tag::List(vec![rspigot_nbt::Tag::Compound(layer)])
            ),
            vec![1, u8::try_from(stripe + 1).unwrap(), 14]
        );
        let brick =
            rspigot_data::registries::static_index("minecraft:item", "minecraft:brick").unwrap();
        let sides = rspigot_nbt::Compound::new().with(
            "back",
            rspigot_nbt::Compound::new().with("id", "minecraft:brick"),
        );
        let mut expected = vec![1];
        write_var(i32::try_from(brick).unwrap(), &mut expected);
        expected.extend([1, 0, 0, 0, 0, 0]);
        assert_eq!(
            component_bytes("minecraft:pot_decorations", sides),
            expected
        );
    }

    #[test]
    fn experience_and_pickup_golden_bytes() {
        let xp = ClientEvent::Experience {
            progress: 0.5,
            level: 3,
            total: 300,
        };
        let mut expected = 0.5f32.to_be_bytes().to_vec();
        expected.extend_from_slice(&[3, 0xAC, 0x02]);
        assert_eq!(encode(xp), vec![(id::SET_EXPERIENCE, expected)]);
        let pickup = ClientEvent::ItemPickup {
            collected: EntityId(300),
            collector: EntityId(2),
            amount: 1,
        };
        assert_eq!(
            encode(pickup),
            vec![(id::TAKE_ITEM_ENTITY, vec![0xAC, 0x02, 2, 1])]
        );
    }

    #[test]
    fn cooldown_golden_bytes() {
        let event = ClientEvent::Cooldown {
            group: "a:b".into(),
            ticks: 20,
        };
        assert_eq!(
            encode(event),
            vec![(id::COOLDOWN, vec![3, b'a', b':', b'b', 20])]
        );
    }

    #[test]
    fn open_sign_editor_golden_bytes() {
        let event = ClientEvent::OpenSignEditor {
            pos: BlockPos::new(1, 64, 2),
            front: false,
        };
        let mut expected = Vec::new();
        position(BlockPos::new(1, 64, 2)).encode(Protocol::V26_3, &mut expected);
        expected.push(0);
        assert_eq!(encode(event), vec![(id::OPEN_SIGN_EDITOR, expected)]);
    }

    #[test]
    fn block_entity_update_golden_bytes() {
        let tag = rspigot_nbt::Compound::new().with("Items", rspigot_nbt::Tag::List(Vec::new()));
        let event = ClientEvent::BlockEntityUpdate {
            pos: BlockPos::new(1, 64, 2),
            kind: "campfire",
            data: tag.clone(),
        };
        let campfire = rspigot_data::registries::static_index(
            "minecraft:block_entity_type",
            "minecraft:campfire",
        )
        .unwrap();
        let mut expected = Vec::new();
        position(BlockPos::new(1, 64, 2)).encode(Protocol::V26_3, &mut expected);
        write_var(i32::try_from(campfire).unwrap(), &mut expected);
        rspigot_nbt::write_network(&mut expected, &rspigot_nbt::Tag::Compound(tag));
        assert_eq!(encode(event), vec![(id::BLOCK_ENTITY_DATA, expected)]);
        let unknown = ClientEvent::BlockEntityUpdate {
            pos: BlockPos::new(0, 0, 0),
            kind: "nope",
            data: rspigot_nbt::Compound::new(),
        };
        assert_eq!(encode(unknown), Vec::new());
    }

    #[test]
    fn the_recipe_sync_appends_the_plugin_cuts_and_inputs() {
        use rspigot_domain::plugin_recipes::{self, Body, Category, PluginRecipe, PluginRecipes};
        let (id, display_id) = plugin_recipes::intern_id("t:sync");
        let mut plugin = PluginRecipes::default();
        let template = || plugin_recipes::intern_items(&[named("minecraft:stick")]);
        plugin.add(PluginRecipe {
            exact: Vec::new(),
            id,
            display_id,
            owner: "t".to_owned(),
            body: Body::Stonecutting {
                ingredient: template(),
            },
            result: rspigot_domain::item::ItemStack::new(
                named("minecraft:diamond"),
                std::num::NonZeroU8::new(3).unwrap(),
            ),
            group: String::new(),
            category: Category::Misc,
            override_vanilla: false,
            auto_discover: false,
        });
        plugin.add(PluginRecipe {
            exact: Vec::new(),
            id,
            display_id,
            owner: "t".to_owned(),
            body: Body::Cooking {
                kind: rspigot_items::CookingKind::Smoking,
                ingredient: template(),
                experience: 0.5,
                time: 10,
            },
            result: rspigot_domain::item::ItemStack::new(
                named("minecraft:diamond"),
                std::num::NonZeroU8::MIN,
            ),
            group: String::new(),
            category: Category::Misc,
            override_vanilla: false,
            auto_discover: false,
        });
        let packet = update_recipes_with(Ids::of(Protocol::V26_3), &plugin);
        assert_eq!(packet.stonecutter.len(), 352);
        assert_eq!(
            packet.stonecutter[351].display,
            SlotDisplay::ItemStack(ItemStackTemplate {
                item: i32::from(named("minecraft:diamond").0),
                count: 3,
                components: DataComponentPatch::EMPTY,
            })
        );
        let stick = i32::from(named("minecraft:stick").0);
        let smoker = packet
            .property_sets
            .iter()
            .find(|set| set.key == "minecraft:smoker_input")
            .unwrap();
        assert!(smoker.items.contains(&stick));
        assert_eq!(
            update_recipes_with(Ids::of(Protocol::V26_3), &PluginRecipes::default())
                .stonecutter
                .len(),
            351
        );
    }

    #[test]
    fn the_recipe_sync_lists_the_sets_and_every_stonecutter_recipe() {
        let packet = update_recipes(Ids::of(Protocol::V26_3));
        assert_eq!(packet.property_sets.len(), 9);
        assert_eq!(packet.stonecutter.len(), 351);
        let first = &packet.stonecutter[0];
        let stone = i32::from(named("minecraft:stone").0);
        let chiseled = packet
            .stonecutter
            .iter()
            .find(|entry| {
                entry.display
                    == SlotDisplay::ItemStack(ItemStackTemplate {
                        item: i32::from(named("minecraft:chiseled_stone_bricks").0),
                        count: 1,
                        components: DataComponentPatch::EMPTY,
                    })
                    && entry.input == HolderSet::Ids(vec![stone])
            })
            .expect("chiseled stone bricks from stone");
        let mut bytes = Vec::new();
        chiseled.encode(Protocol::V26_3, &mut bytes);
        let mut expected = vec![2];
        write_var(stone, &mut expected);
        expected.push(5);
        write_var(
            i32::from(named("minecraft:chiseled_stone_bricks").0),
            &mut expected,
        );
        expected.extend([1, 0, 0]);
        assert_eq!(bytes, expected);
        assert!(matches!(&first.input, HolderSet::Ids(ids) if ids.len() == 1));
        let tags = encode(ClientEvent::UpdateTags);
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].0, id::UPDATE_TAGS);
        let event = encode(ClientEvent::RecipeSync);
        assert_eq!(event.len(), 1);
        assert_eq!(event[0].0, id::UPDATE_RECIPES);
        assert_eq!(event[0].1[0], 9);
    }

    #[test]
    fn recipe_book_events_become_their_packets() {
        let removed = encode(ClientEvent::RecipeBookRemove(vec![5, 6]));
        assert_eq!(removed[0].0, id::RECIPE_BOOK_REMOVE);
        assert_eq!(removed[0].1, vec![2, 5, 6]);
        let entry = rspigot_core::events::BookEntry {
            display_id: 7,
            display: rspigot_core::events::BookDisplay::Shapeless {
                ingredients: vec![rspigot_items::ItemSet::Direct(&[rspigot_items::ItemId(3)])],
                result: rspigot_core::events::BookStack {
                    item: rspigot_items::ItemId(4),
                    count: 2,
                },
                station: rspigot_items::ItemId(9),
            },
            group: 0,
            category: 3,
            requirements: vec![rspigot_items::ItemSet::Direct(&[rspigot_items::ItemId(3)])],
            notify: true,
            highlight: false,
        };
        let added = encode(ClientEvent::RecipeBookAdd {
            entries: vec![entry],
            replace: true,
        });
        assert_eq!(added[0].0, id::RECIPE_BOOK_ADD);
        assert_eq!(&added[0].1[..4], &[1, 7, 0, 1]);
        assert_eq!(added[0].1.last(), Some(&1));
        let settings = encode(ClientEvent::RecipeBookSettings(
            rspigot_core::recipe_book::RecipeBookSettings::default(),
        ));
        assert_eq!(settings[0].0, id::RECIPE_BOOK_SETTINGS);
    }

    #[test]
    fn every_recipe_display_and_slot_display_type_survives_the_book_packet() {
        use rspigot_core::events::{BookDisplay, BookEntry, BookSlot, BookStack};
        use rspigot_items::{ItemId, ItemSet};
        use rspigot_protocol::codec::decode_exact;
        use rspigot_protocol::play::clientbound as cb;
        use rspigot_protocol::play::inventory::SlotDisplay;

        const SET: &[ItemId] = &[ItemId(3)];
        let item = |raw| Box::new(BookSlot::Item(ItemId(raw)));
        let stack = BookStack {
            item: ItemId(4),
            count: 2,
        };
        let slots = vec![
            BookSlot::Empty,
            BookSlot::AnyFuel,
            BookSlot::WithAnyPotion(item(1)),
            BookSlot::OnlyWithComponent {
                source: item(1),
                component: "minecraft:dye",
            },
            BookSlot::Item(ItemId(2)),
            BookSlot::Stack(stack),
            BookSlot::Set(ItemSet::Direct(SET)),
            BookSlot::Dyed {
                dye: item(1),
                target: item(2),
            },
            BookSlot::SmithingTrim {
                base: item(1),
                material: item(2),
                pattern: "minecraft:bolt",
            },
            BookSlot::WithRemainder {
                input: item(1),
                remainder: item(2),
            },
            BookSlot::Composite(vec![BookSlot::Empty, BookSlot::Item(ItemId(5))]),
        ];
        let station = ItemId(9);
        let displays = vec![
            BookDisplay::ShapelessSlots {
                ingredients: slots.clone(),
                result: BookSlot::Stack(stack),
                station,
            },
            BookDisplay::ShapedSlots {
                width: 1,
                height: 1,
                ingredients: vec![BookSlot::Empty],
                result: BookSlot::Stack(stack),
                station,
            },
            BookDisplay::Furnace {
                ingredient: ItemSet::Direct(SET),
                result: stack,
                station,
                duration: 100,
                experience: 0.5,
            },
            BookDisplay::Stonecutter {
                input: BookSlot::Set(ItemSet::Direct(SET)),
                result: BookSlot::Stack(stack),
                station,
            },
            BookDisplay::Smithing {
                template: BookSlot::Empty,
                base: BookSlot::Item(ItemId(1)),
                addition: BookSlot::Item(ItemId(2)),
                result: BookSlot::Stack(stack),
                station,
            },
        ];
        let entries = displays
            .into_iter()
            .enumerate()
            .map(|(index, display)| BookEntry {
                display_id: index as i32,
                display,
                group: 0,
                category: 3,
                requirements: Vec::new(),
                notify: false,
                highlight: false,
            })
            .collect();
        let sent = encode(ClientEvent::RecipeBookAdd {
            entries,
            replace: true,
        });
        let packet =
            decode_exact::<cb::RecipeBookAdd>(Protocol::V26_3, &sent[0].1).expect("a book packet");
        let shown: Vec<&cb::RecipeDisplay> =
            packet.entries.iter().map(|e| &e.entry.display).collect();
        assert!(matches!(shown[0], cb::RecipeDisplay::Shapeless { .. }));
        assert!(matches!(shown[1], cb::RecipeDisplay::Shaped { .. }));
        assert!(matches!(shown[2], cb::RecipeDisplay::Furnace { .. }));
        assert!(matches!(shown[3], cb::RecipeDisplay::Stonecutter { .. }));
        assert!(matches!(shown[4], cb::RecipeDisplay::Smithing { .. }));
        let cb::RecipeDisplay::Shapeless { ingredients, .. } = shown[0] else {
            panic!("not a shapeless display");
        };
        let dye = rspigot_data::registries::static_index(
            "minecraft:data_component_type",
            "minecraft:dye",
        )
        .expect("a component") as i32;
        let bolt =
            rspigot_data::registries::synced_index("minecraft:trim_pattern", "minecraft:bolt")
                .expect("a pattern") as i32;
        assert_eq!(dye, 46);
        let one = || Box::new(SlotDisplay::Item(1));
        let two = || Box::new(SlotDisplay::Item(2));
        assert_eq!(
            ingredients,
            &vec![
                SlotDisplay::Empty,
                SlotDisplay::AnyFuel,
                SlotDisplay::WithAnyPotion(one()),
                SlotDisplay::OnlyWithComponent {
                    source: one(),
                    component: dye,
                },
                SlotDisplay::Item(2),
                SlotDisplay::ItemStack(rspigot_protocol::play::slot::ItemStackTemplate {
                    item: 4,
                    count: 2,
                    components: rspigot_protocol::play::slot::DataComponentPatch::EMPTY,
                }),
                SlotDisplay::Item(3),
                SlotDisplay::Dyed {
                    dye: one(),
                    target: two(),
                },
                SlotDisplay::SmithingTrim {
                    base: one(),
                    material: two(),
                    pattern: bolt,
                },
                SlotDisplay::WithRemainder {
                    input: one(),
                    remainder: two(),
                },
                SlotDisplay::Composite(vec![SlotDisplay::Empty, SlotDisplay::Item(5)]),
            ]
        );
    }

    #[test]
    fn chunk_packet_carries_every_biome_id_of_the_synced_registry() {
        use rspigot_domain::BiomeId;
        use rspigot_domain::chunk::ChunkSection;
        use rspigot_domain::world::WorldHeight;
        use rspigot_protocol::codec::decode_exact;
        use rspigot_protocol::play::chunk::decode_sections;

        let height = WorldHeight::OVERWORLD;
        let registry = rspigot_data::registries::synced_entries("minecraft:worldgen/biome")
            .expect("biome registry")
            .len();
        assert!(registry >= 67);
        let mut busy = ChunkSection::empty(BiomeId(0));
        let expected: Vec<u32> = (0..64u32).map(|i| registry as u32 - 1 - i).collect();
        for (i, id) in expected.iter().enumerate() {
            busy.set_biome(i & 3, i >> 4, (i >> 2) & 3, BiomeId(*id as u16));
        }
        let mut sections: Vec<ChunkSection> = (0..height.section_count())
            .map(|_| ChunkSection::empty(BiomeId(1)))
            .collect();
        sections[3] = busy;
        let column = ChunkColumn::from_sections(ChunkPos::new(0, 0), height, sections)
            .expect("section count");
        let mut out = Vec::new();
        chunk_packet(Ids::of(Protocol::V26_3), &column, &mut out).unwrap();
        let packet: cb::LevelChunkWithLight =
            decode_exact(Protocol::V26_3, &out[1..]).expect("decodes");
        let decoded = decode_sections(
            Protocol::V26_3,
            &packet.chunk.data,
            height.section_count(),
            &PaletteStrategy::blocks(rspigot_blocks::STATE_COUNT as u32),
            &PaletteStrategy::biomes(registry as u32),
        )
        .expect("sections decode");
        let strategy = PaletteStrategy::biomes(registry as u32);
        assert_eq!(decoded[3].biomes.entries(&strategy), expected);
        assert_eq!(
            decoded[0].biomes.entries(&strategy),
            vec![1; strategy.entries]
        );
    }

    fn noisy_data(keys: &[&str]) -> rspigot_nbt::Compound {
        use rspigot_nbt::{Compound, Tag};
        let mut data = Compound::new()
            .with("id", Tag::String("minecraft:x".to_owned()))
            .with("Items", Tag::List(vec![Tag::Compound(Compound::new())]))
            .with("LootTable", Tag::String("minecraft:chests/x".to_owned()))
            .with("lock", Tag::String("key".to_owned()))
            .with("components", Tag::Compound(Compound::new()));
        for key in keys {
            data.insert(*key, Tag::Int(7));
        }
        data
    }

    fn chunk_block_entities(
        entities: &[(&str, rspigot_nbt::Compound)],
    ) -> Vec<rspigot_protocol::play::chunk::BlockEntityInfo> {
        chunk_block_entities_for(Protocol::V26_3, entities)
    }

    fn chunk_block_entities_for(
        protocol: Protocol,
        entities: &[(&str, rspigot_nbt::Compound)],
    ) -> Vec<rspigot_protocol::play::chunk::BlockEntityInfo> {
        use rspigot_domain::chunk::BlockEntity;
        use rspigot_domain::world::WorldHeight;
        use rspigot_domain::{BiomeId, Identifier};
        use rspigot_protocol::codec::decode_exact;

        let height = WorldHeight::OVERWORLD;
        let sections = (0..height.section_count())
            .map(|_| rspigot_domain::chunk::ChunkSection::empty(BiomeId(1)))
            .collect();
        let mut column = ChunkColumn::from_sections(ChunkPos::new(0, 0), height, sections)
            .expect("section count");
        for (index, (kind, data)) in entities.iter().enumerate() {
            column.set_block_entity(BlockEntity {
                pos: BlockPos::new(index as i32, 64, 0),
                kind: Identifier::minecraft(kind),
                data: data.clone(),
            });
        }
        let mut out = Vec::new();
        chunk_packet(Ids::of(protocol), &column, &mut out).unwrap();
        let packet: cb::LevelChunkWithLight = decode_exact(protocol, &out[1..]).expect("decodes");
        let mut infos = packet.chunk.block_entities.into_owned();
        infos.sort_by_key(|info| info.local_x());
        assert_eq!(infos.len(), entities.len());
        infos
    }

    fn tag_of(info: &rspigot_protocol::play::chunk::BlockEntityInfo) -> rspigot_nbt::Compound {
        match info.data.clone() {
            Some(rspigot_nbt::Tag::Compound(tag)) => tag,
            other => panic!("not a compound: {other:?}"),
        }
    }

    #[test]
    fn chunk_packet_sends_no_container_contents() {
        let kinds = ["chest", "barrel", "hopper", "furnace", "shulker_box"];
        let entities: Vec<(&str, rspigot_nbt::Compound)> =
            kinds.iter().map(|kind| (*kind, noisy_data(&[]))).collect();
        for info in chunk_block_entities(&entities) {
            let tag = tag_of(&info);
            assert!(tag.is_empty(), "{tag:?}");
        }
    }

    #[test]
    fn chunk_packet_sends_what_vanilla_sends_for_each_overriding_type() {
        let expected: [(&str, &[&str]); 7] = [
            (
                "sign",
                &["allow_op_features", "front_text", "back_text", "is_waxed"],
            ),
            ("banner", &["patterns", "CustomName", "components"]),
            ("skull", &["profile", "note_block_sound", "custom_name"]),
            ("mob_spawner", &["Delay", "SpawnData", "SpawnRange"]),
            ("decorated_pot", &["sherds", "item"]),
            ("campfire", &["Items"]),
            ("shelf", &["Items", "align_items_to_bottom"]),
        ];
        let entities: Vec<(&str, rspigot_nbt::Compound)> = expected
            .iter()
            .map(|(kind, keys)| (*kind, noisy_data(keys)))
            .collect();
        let infos = chunk_block_entities(&entities);
        for ((kind, keys), info) in expected.iter().zip(&infos) {
            let tag = tag_of(info);
            let mut found: Vec<&str> = tag.iter().map(|(key, _)| key).collect();
            let mut wanted: Vec<&str> = keys.to_vec();
            found.sort_unstable();
            wanted.sort_unstable();
            assert_eq!(found, wanted, "{kind}");
        }
    }

    #[test]
    fn a_block_entity_update_carries_the_tag_of_the_chunk_packet() {
        for (kind, keys) in [
            ("sign", &["front_text", "is_waxed"][..]),
            ("chest", &[][..]),
            ("beacon", &["Levels", "primary_effect"][..]),
        ] {
            let data = noisy_data(keys);
            let infos = chunk_block_entities(&[(kind, data.clone())]);
            let tag = tag_of(&infos[0]);
            assert!(tag.len() <= data.len());
            assert_eq!(tag.is_empty(), kind == "chest");
            let registry_id = rspigot_data::registries::static_index(
                "minecraft:block_entity_type",
                &format!("minecraft:{kind}"),
            )
            .unwrap();
            let mut expected = Vec::new();
            position(BlockPos::new(0, 64, 0)).encode(Protocol::V26_3, &mut expected);
            write_var(i32::try_from(registry_id).unwrap(), &mut expected);
            rspigot_nbt::write_network(&mut expected, &rspigot_nbt::Tag::Compound(tag));
            let sent = encode(ClientEvent::BlockEntityUpdate {
                pos: BlockPos::new(0, 64, 0),
                kind: match kind {
                    "sign" => "sign",
                    "chest" => "chest",
                    _ => "beacon",
                },
                data,
            });
            assert_eq!(sent, vec![(id::BLOCK_ENTITY_DATA, expected)], "{kind}");
        }
    }

    #[test]
    fn border_updates_golden_bytes() {
        let mut expected = 1.5f64.to_be_bytes().to_vec();
        expected.extend_from_slice(&(-2.0f64).to_be_bytes());
        assert_eq!(
            encode(ClientEvent::BorderCenter { x: 1.5, z: -2.0 }),
            vec![(id::SET_BORDER_CENTER, expected)]
        );
        assert_eq!(
            encode(ClientEvent::BorderSize(100.0)),
            vec![(id::SET_BORDER_SIZE, 100.0f64.to_be_bytes().to_vec())]
        );
        let mut lerp = 100.0f64.to_be_bytes().to_vec();
        lerp.extend_from_slice(&50.0f64.to_be_bytes());
        lerp.extend_from_slice(&[0xC8, 0x01]);
        assert_eq!(
            encode(ClientEvent::BorderLerp {
                old_size: 100.0,
                new_size: 50.0,
                time: 200
            }),
            vec![(id::SET_BORDER_LERP_SIZE, lerp)]
        );
        assert_eq!(
            encode(ClientEvent::BorderWarningDelay(200)),
            vec![(id::SET_BORDER_WARNING_DELAY, vec![0xC8, 0x01])]
        );
        assert_eq!(
            encode(ClientEvent::BorderWarningDistance(9)),
            vec![(id::SET_BORDER_WARNING_DISTANCE, vec![9])]
        );
    }

    #[test]
    fn open_book_look_at_and_combat_golden_bytes() {
        assert_eq!(
            encode(ClientEvent::OpenBook(Hand::Off)),
            vec![(id::OPEN_BOOK, vec![1])]
        );
        let mut look = vec![1];
        for value in [1.0f64, 2.0, 3.0] {
            look.extend_from_slice(&value.to_be_bytes());
        }
        look.extend_from_slice(&[1, 7, 1]);
        assert_eq!(
            encode(ClientEvent::LookAt {
                from: rspigot_core::events::LookAnchor::Eyes,
                target: Vec3::new(1.0, 2.0, 3.0),
                entity: Some((
                    rspigot_domain::EntityId(7),
                    rspigot_core::events::LookAnchor::Eyes
                )),
            }),
            vec![(id::PLAYER_LOOK_AT, look)]
        );
        assert_eq!(
            encode(ClientEvent::CombatEnter),
            vec![(id::PLAYER_COMBAT_ENTER, Vec::new())]
        );
        assert_eq!(
            encode(ClientEvent::CombatEnd { duration: 301 }),
            vec![(id::PLAYER_COMBAT_END, vec![0xAD, 0x02])]
        );
    }

    #[test]
    fn entity_sound_golden_bytes() {
        let event = ClientEvent::EntitySound {
            sound: "minecraft:entity.sheep.shear",
            source: CoreSoundSource::Players,
            entity: rspigot_domain::EntityId(300),
            volume: 1.0,
            pitch: 0.5,
            seed: 9,
        };
        let sheared = rspigot_data::registries::static_index(
            "minecraft:sound_event",
            "minecraft:entity.sheep.shear",
        )
        .unwrap();
        let mut expected = Vec::new();
        write_var(i32::try_from(sheared).unwrap() + 1, &mut expected);
        expected.extend_from_slice(&[7, 0xAC, 0x02]);
        expected.extend_from_slice(&1.0f32.to_be_bytes());
        expected.extend_from_slice(&0.5f32.to_be_bytes());
        expected.extend_from_slice(&9i64.to_be_bytes());
        assert_eq!(encode(event), vec![(id::SOUND_ENTITY, expected)]);
        let unknown = ClientEvent::EntitySound {
            sound: "minecraft:nope",
            source: CoreSoundSource::Players,
            entity: rspigot_domain::EntityId(1),
            volume: 1.0,
            pitch: 1.0,
            seed: 0,
        };
        assert!(encode(unknown).is_empty());
    }

    #[test]
    fn map_data_golden_bytes() {
        use rspigot_domain::map_data::{MapDecoration, MapPatch, MapUpdate};
        let event = ClientEvent::MapData(MapUpdate {
            map_id: 5,
            scale: 1,
            locked: false,
            decorations: Some(vec![MapDecoration::new(0, 4, -4, 18, None)]),
            patch: Some(MapPatch {
                start_x: 2,
                start_y: 3,
                width: 1,
                height: 2,
                colors: vec![7, 8],
            }),
        });
        assert_eq!(
            encode(event),
            vec![(
                id::MAP_ITEM_DATA,
                vec![5, 1, 0, 1, 1, 0, 4, 252, 2, 0, 1, 2, 2, 3, 2, 7, 8]
            )]
        );
        let bare = ClientEvent::MapData(MapUpdate {
            map_id: 5,
            scale: 0,
            locked: true,
            decorations: None,
            patch: None,
        });
        assert_eq!(encode(bare), vec![(id::MAP_ITEM_DATA, vec![5, 0, 1, 0, 0])]);
    }

    #[test]
    fn game_rule_values_golden_bytes() {
        let event = ClientEvent::GameRuleValues(vec![(
            "minecraft:keep_inventory".to_owned(),
            "false".to_owned(),
        )]);
        let mut expected = vec![1];
        for text in ["minecraft:keep_inventory", "false"] {
            expected.push(text.len() as u8);
            expected.extend_from_slice(text.as_bytes());
        }
        assert_eq!(encode(event), vec![(id::GAME_RULE_VALUES, expected)]);
    }

    #[test]
    fn chunks_biomes_carry_only_the_biome_containers_of_every_section() {
        use rspigot_domain::BiomeId;
        use rspigot_domain::chunk::ChunkSection;
        use rspigot_domain::world::WorldHeight;

        let height = WorldHeight::OVERWORLD;
        let sections: Vec<ChunkSection> = (0..height.section_count())
            .map(|_| ChunkSection::empty(BiomeId(1)))
            .collect();
        let column = std::sync::Arc::new(
            ChunkColumn::from_sections(ChunkPos::new(-3, 4), height, sections)
                .expect("section count"),
        );
        let packets = encode(ClientEvent::ChunksBiomes(vec![column]));
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, id::CHUNKS_BIOMES);
        let mut expected = vec![1];
        expected.extend_from_slice(&(-3i32).to_be_bytes());
        expected.extend_from_slice(&4i32.to_be_bytes());
        let section = [0u8, 1];
        let buffer_len = section.len() * height.section_count();
        write_var(buffer_len as i32, &mut expected);
        for _ in 0..height.section_count() {
            expected.extend_from_slice(&section);
        }
        assert_eq!(packets[0].1, expected);
    }

    #[test]
    fn every_displayed_advancement_encodes_and_decodes_as_one_update() {
        use rspigot_protocol::codec::decode_exact;
        let shown: Vec<_> = rspigot_data::advancements::all()
            .iter()
            .filter(|found| found.display.is_some())
            .collect();
        assert_eq!(shown.len(), 126);
        let event = encode(ClientEvent::Advancements {
            reset: true,
            added: shown.clone(),
            removed: Vec::new(),
            progress: vec![("minecraft:story/root", vec![("crafting_table", Some(7))])],
            show: false,
        });
        assert_eq!(event[0].0, id::UPDATE_ADVANCEMENTS);
        let update: cb::UpdateAdvancements =
            decode_exact(Protocol::V26_3, &event[0].1).expect("decodes");
        assert_eq!(update.added.len(), shown.len());
        assert!(update.reset && !update.show);
        let root = update
            .added
            .iter()
            .find(|added| added.id == "minecraft:story/root")
            .expect("the root");
        assert!(root.advancement.parent.is_none());
        assert!(
            root.advancement
                .display
                .as_ref()
                .is_some_and(|display| display.background.is_some())
        );
        let tab = encode(ClientEvent::SelectAdvancementsTab(Some(
            "minecraft:story/root",
        )));
        assert_eq!(tab[0].0, id::SELECT_ADVANCEMENTS_TAB);
    }

    #[test]
    fn stats_are_one_award_stats_packet() {
        let event = encode(ClientEvent::Stats(vec![(8, 23, 1)]));
        assert_eq!(event.len(), 1);
        assert_eq!(event[0].0, id::AWARD_STATS);
        assert_eq!(event[0].1, vec![1, 8, 23, 1]);
    }

    #[test]
    fn orb_spawn_golden_bytes() {
        let event = ClientEvent::SpawnEntity {
            entity: EntityId(5),
            uuid: uuid::Uuid::from_u128(1),
            kind: EntityKind::Other(50),
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Rotation::new(0.0, 0.0),
            head_yaw: 0.0,
            data: 0,
            velocity: Vec3::ZERO,
        };
        let mut expected = vec![5];
        expected.extend_from_slice(&0u64.to_be_bytes());
        expected.extend_from_slice(&1u64.to_be_bytes());
        expected.push(50);
        expected.extend_from_slice(&1.0f64.to_be_bytes());
        expected.extend_from_slice(&2.0f64.to_be_bytes());
        expected.extend_from_slice(&3.0f64.to_be_bytes());
        expected.extend_from_slice(&[0, 0, 0, 0, 0]);
        assert_eq!(encode(event), vec![(id::ADD_ENTITY, expected)]);
        let value = ClientEvent::EntityMetadata {
            entity: EntityId(5),
            kind: EntityKind::Other(50),
            entries: vec![MetadataEntry {
                index: 8,
                value: MetadataValue::VarInt(17),
            }],
        };
        assert_eq!(
            encode(value),
            vec![(id::SET_ENTITY_DATA, vec![5, 8, 1, 17, 0xFF])]
        );
    }

    #[test]
    fn passengers_golden_bytes() {
        let event = ClientEvent::Passengers {
            vehicle: EntityId(5),
            passengers: vec![EntityId(1), EntityId(300)],
        };
        assert_eq!(
            encode(event),
            vec![(id::SET_PASSENGERS, vec![5, 2, 1, 0xAC, 0x02])]
        );
    }

    #[test]
    fn farm_variant_wool_and_baby_metadata_golden_bytes() {
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(9),
            kind: EntityKind::Other(registry_id("minecraft:entity_type", "minecraft:sheep").into()),
            entries: vec![
                MetadataEntry {
                    index: 16,
                    value: MetadataValue::Boolean(true),
                },
                MetadataEntry {
                    index: 18,
                    value: MetadataValue::Variant(VariantKind::Mob(VariantFamily::Cow), 2),
                },
                MetadataEntry {
                    index: 19,
                    value: MetadataValue::Variant(VariantKind::Sound(VariantFamily::Cow), 1),
                },
                MetadataEntry {
                    index: 20,
                    value: MetadataValue::Variant(VariantKind::Sound(VariantFamily::Pig), 2),
                },
                MetadataEntry {
                    index: 19,
                    value: MetadataValue::Variant(VariantKind::Mob(VariantFamily::Chicken), 0),
                },
                MetadataEntry {
                    index: 18,
                    value: MetadataValue::Byte(0x1E),
                },
            ],
        };
        assert_eq!(
            encode(event),
            vec![(
                id::SET_ENTITY_DATA,
                vec![
                    9, 16, 8, 1, 18, 23, 2, 19, 24, 1, 20, 29, 2, 19, 30, 0, 18, 0, 0x1E, 0xFF
                ]
            )]
        );
    }

    #[test]
    fn wolf_and_cat_variant_metadata_golden_bytes() {
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(9),
            kind: EntityKind::Other(registry_id("minecraft:entity_type", "minecraft:wolf").into()),
            entries: vec![
                MetadataEntry {
                    index: 23,
                    value: MetadataValue::Variant(VariantKind::Mob(VariantFamily::Wolf), 3),
                },
                MetadataEntry {
                    index: 24,
                    value: MetadataValue::Variant(VariantKind::Sound(VariantFamily::Wolf), 2),
                },
                MetadataEntry {
                    index: 20,
                    value: MetadataValue::Variant(VariantKind::Mob(VariantFamily::Cat), 1),
                },
                MetadataEntry {
                    index: 24,
                    value: MetadataValue::Variant(VariantKind::Sound(VariantFamily::Cat), 1),
                },
            ],
        };
        assert_eq!(
            encode(event),
            vec![(
                id::SET_ENTITY_DATA,
                vec![9, 23, 25, 3, 24, 26, 2, 20, 21, 1, 24, 22, 1, 0xFF]
            )]
        );
    }

    #[test]
    fn zombie_villager_data_metadata_golden_bytes() {
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(9),
            kind: EntityKind::Other(
                registry_id("minecraft:entity_type", "minecraft:zombie_villager").into(),
            ),
            entries: vec![
                MetadataEntry {
                    index: 19,
                    value: MetadataValue::Boolean(true),
                },
                MetadataEntry {
                    index: 20,
                    value: MetadataValue::VillagerData {
                        kind: 5,
                        profession: 9,
                        level: 3,
                    },
                },
            ],
        };
        assert_eq!(
            encode(event),
            vec![(
                id::SET_ENTITY_DATA,
                vec![9, 19, 8, 1, 20, 18, 5, 9, 3, 0xFF]
            )]
        );
    }

    #[test]
    fn mv_6_zombie_villager_metadata_bytes_are_unchanged() {
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(9),
            kind: EntityKind::Other(
                registry_id("minecraft:entity_type", "minecraft:zombie_villager").into(),
            ),
            entries: vec![
                MetadataEntry {
                    index: 0,
                    value: MetadataValue::Byte(0x20),
                },
                MetadataEntry {
                    index: rspigot_domain::entity::species::zombie_villager::DATA_CONVERTING,
                    value: MetadataValue::Boolean(true),
                },
                MetadataEntry {
                    index: 20,
                    value: MetadataValue::VillagerData {
                        kind: 5,
                        profession: 9,
                        level: 3,
                    },
                },
            ],
        };
        assert_eq!(
            encode(event),
            vec![(
                id::SET_ENTITY_DATA,
                vec![9, 0, 0, 32, 19, 8, 1, 20, 18, 5, 9, 3, 0xFF]
            )]
        );
    }

    #[test]
    fn shulker_attach_face_metadata_golden_bytes() {
        let faces = [(0u8, 0u8), (1, 1), (2, 2), (3, 3), (4, 4), (5, 5)];
        for (index, wire) in faces {
            let event = ClientEvent::EntityMetadata {
                entity: EntityId(9),
                kind: EntityKind::Other(
                    registry_id("minecraft:entity_type", "minecraft:shulker").into(),
                ),
                entries: vec![MetadataEntry {
                    index: 16,
                    value: MetadataValue::Direction(index),
                }],
            };
            assert_eq!(
                encode(event),
                vec![(id::SET_ENTITY_DATA, vec![9, 16, 12, wire, 0xFF])]
            );
        }
    }

    #[test]
    fn love_and_eat_grass_events_golden_bytes() {
        let love = ClientEvent::EntityStatus {
            entity: EntityId(7),
            status: EntityStatus::Event(18),
        };
        assert_eq!(encode(love), vec![(id::ENTITY_EVENT, vec![0, 0, 0, 7, 18])]);
        let grass = ClientEvent::EntityStatus {
            entity: EntityId(7),
            status: EntityStatus::Event(10),
        };
        assert_eq!(
            encode(grass),
            vec![(id::ENTITY_EVENT, vec![0, 0, 0, 7, 10])]
        );
    }

    #[test]
    fn level_event_golden_bytes() {
        let event = ClientEvent::LevelEvent {
            event: 2001,
            pos: BlockPos::new(1, 64, -1),
            data: 9,
        };
        let packed: i64 = (1i64 << 38) | (0x3FF_FFFF << 12) | 64;
        let mut expected = 2001i32.to_be_bytes().to_vec();
        expected.extend_from_slice(&packed.to_be_bytes());
        expected.extend_from_slice(&9i32.to_be_bytes());
        expected.push(0);
        assert_eq!(encode(event), vec![(id::LEVEL_EVENT, expected)]);
    }

    #[test]
    fn boss_event_golden_bytes() {
        let uuid = uuid::Uuid::from_u128(9);
        let progress = ClientEvent::BossEvent {
            id: uuid,
            update: BossUpdate::Progress(0.5),
        };
        let mut expected = uuid.as_bytes().to_vec();
        expected.push(2);
        expected.extend_from_slice(&0.5f32.to_be_bytes());
        assert_eq!(encode(progress), vec![(id::BOSS_EVENT, expected)]);
        let remove = ClientEvent::BossEvent {
            id: uuid,
            update: BossUpdate::Remove,
        };
        let mut expected = uuid.as_bytes().to_vec();
        expected.push(1);
        assert_eq!(encode(remove), vec![(id::BOSS_EVENT, expected)]);
        let style = ClientEvent::BossEvent {
            id: uuid,
            update: BossUpdate::Style {
                color: DomainBossColor::Purple,
                overlay: DomainBossOverlay::Notched12,
            },
        };
        let mut expected = uuid.as_bytes().to_vec();
        expected.extend_from_slice(&[4, 5, 3]);
        assert_eq!(encode(style), vec![(id::BOSS_EVENT, expected)]);
    }

    fn scoreboard_event(message: ScoreboardMessage) -> ClientEvent {
        ClientEvent::Scoreboard(Box::new(message))
    }

    #[test]
    fn scoreboard_messages_encode_to_their_packets() {
        use rspigot_domain::scoreboard::{DisplaySlot, RenderType};
        let add = scoreboard_event(ScoreboardMessage::ObjectiveAdd(ObjectiveView {
            name: "a".to_owned(),
            display_name: Component::text("A"),
            render_type: RenderType::Hearts,
            number_format: None,
        }));
        let packets = encode(add);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, id::SET_OBJECTIVE);
        assert_eq!(&packets[0].1[..3], &[1, b'a', 0]);
        assert_eq!(packets[0].1.last(), Some(&0));
        let display = scoreboard_event(ScoreboardMessage::DisplayObjective {
            slot: DisplaySlot::BelowName,
            objective: None,
        });
        assert_eq!(
            encode(display),
            vec![(id::SET_DISPLAY_OBJECTIVE, vec![2, 0])]
        );
        let reset = scoreboard_event(ScoreboardMessage::ResetScore {
            holder: "x".to_owned(),
            objective: None,
        });
        assert_eq!(encode(reset), vec![(id::RESET_SCORE, vec![1, b'x', 0])]);
        let join = scoreboard_event(ScoreboardMessage::Team {
            name: "t".to_owned(),
            op: TeamOp::Join(vec!["a".to_owned()]),
        });
        assert_eq!(
            encode(join),
            vec![(id::SET_PLAYER_TEAM, vec![1, b't', 3, 1, 1, b'a'])]
        );
    }

    #[test]
    fn global_level_event_golden_bytes() {
        let event = ClientEvent::GlobalLevelEvent {
            event: 1023,
            pos: BlockPos::new(1, 64, -1),
            data: 0,
        };
        let packed: i64 = (1i64 << 38) | (0x3FF_FFFF << 12) | 64;
        let mut expected = 1023i32.to_be_bytes().to_vec();
        expected.extend_from_slice(&packed.to_be_bytes());
        expected.extend_from_slice(&0i32.to_be_bytes());
        expected.push(1);
        assert_eq!(encode(event), vec![(id::LEVEL_EVENT, expected)]);
    }

    fn registry_id(registry: &str, name: &str) -> u8 {
        u8::try_from(rspigot_data::registries::static_index(registry, name).unwrap()).unwrap()
    }

    #[test]
    fn item_particle_golden_bytes() {
        let wheat = named("minecraft:wheat");
        let event = ClientEvent::Particle(rspigot_domain::particle::Particle {
            kind: "minecraft:item",
            data: ParticleData::Item(wheat),
            position: Vec3::new(0.5, 65.0, -0.5),
            count: 0,
            spread: Vec3::new(0.25, 0.0, 0.0),
            speed: 0.1,
        });
        let mut expected = vec![registry_id("minecraft:particle_type", "minecraft:item")];
        write_var(i32::from(wheat.0), &mut expected);
        expected.push(1);
        expected.extend_from_slice(&[0, 0]);
        expected.extend_from_slice(&[0, 0]);
        expected.extend_from_slice(&0.5f64.to_be_bytes());
        expected.extend_from_slice(&65.0f64.to_be_bytes());
        expected.extend_from_slice(&(-0.5f64).to_be_bytes());
        expected.extend_from_slice(&0.25f32.to_be_bytes());
        expected.extend_from_slice(&0.0f32.to_be_bytes());
        expected.extend_from_slice(&0.0f32.to_be_bytes());
        expected.extend_from_slice(&0.1f32.to_be_bytes());
        expected.extend_from_slice(&0.1f32.to_be_bytes());
        expected.extend_from_slice(&0.1f32.to_be_bytes());
        expected.extend_from_slice(&[0, 0]);
        assert_eq!(encode(event), vec![(id::LEVEL_PARTICLES, expected)]);
    }

    #[test]
    fn a_dialog_is_sent_as_a_multi_action_dialog_with_custom_buttons() {
        use rspigot_domain::Identifier;
        use rspigot_domain::dialog::{Dialog, DialogButton, DialogInput};
        use rspigot_nbt::Tag;
        use rspigot_protocol::codec::Decode;
        use rspigot_protocol::common::{DialogHolder, ShowDialogHolder};

        let dialog = Dialog::new(
            Component::text("Task"),
            vec![Component::text("Describe it")],
            vec![DialogInput {
                key: "task".to_owned(),
                label: Component::text("What"),
                initial: "x".to_owned(),
                max_length: 80,
                multiline: false,
            }],
            vec![DialogButton {
                label: Component::text("Run"),
                id: Identifier::parse("agent:run").unwrap(),
            }],
            false,
        )
        .unwrap();
        let sent = encode(ClientEvent::ShowDialog(Box::new(dialog)));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, id::SHOW_DIALOG);
        let holder = ShowDialogHolder::decode(Protocol::V26_3, &mut sent[0].1.as_slice()).unwrap();
        let DialogHolder::Direct(Tag::Compound(root)) = holder.dialog else {
            panic!("expected a direct dialog");
        };
        assert_eq!(
            root.get("type"),
            Some(&Tag::String("minecraft:multi_action".into()))
        );
        assert_eq!(root.get("can_close_with_escape"), Some(&Tag::Byte(0)));
        let Some(Tag::List(actions)) = root.get("actions") else {
            panic!("expected the actions");
        };
        let Tag::Compound(button) = &actions[0] else {
            panic!("expected a button");
        };
        let Some(Tag::Compound(action)) = button.get("action") else {
            panic!("expected the button action");
        };
        assert_eq!(
            action.get("type"),
            Some(&Tag::String("minecraft:dynamic/custom".into()))
        );
        assert_eq!(action.get("id"), Some(&Tag::String("agent:run".into())));
        let Some(Tag::List(inputs)) = root.get("inputs") else {
            panic!("expected the inputs");
        };
        let Tag::Compound(input) = &inputs[0] else {
            panic!("expected an input");
        };
        assert_eq!(
            input.get("type"),
            Some(&Tag::String("minecraft:text".into()))
        );
        assert_eq!(input.get("key"), Some(&Tag::String("task".into())));
        assert_eq!(input.get("max_length"), Some(&Tag::Int(80)));
        let Some(Tag::List(body)) = root.get("body") else {
            panic!("expected the body");
        };
        let Tag::Compound(line) = &body[0] else {
            panic!("expected a body line");
        };
        assert_eq!(
            line.get("type"),
            Some(&Tag::String("minecraft:plain_message".into()))
        );
    }

    #[test]
    fn a_command_chat_message_uses_its_own_chat_type_reference() {
        use rspigot_core::events::ChatKind;
        use rspigot_protocol::codec::Decode;
        let reference = |kind: ChatKind| {
            let sent = encode(ClientEvent::ChatMessage {
                chat_type: kind,
                sender_name: Component::text("Alex"),
                target_name: Some(Component::text("Bo")),
                message: Component::text("hi"),
            });
            assert_eq!(
                sent[0].0,
                rspigot_protocol::ids::play::clientbound::DISGUISED_CHAT
            );
            let packet = rspigot_protocol::play::clientbound::DisguisedChat::decode(
                Protocol::V26_3,
                &mut sent[0].1.as_slice(),
            )
            .unwrap();
            assert!(packet.chat_type.target_name.is_some());
            packet.chat_type.chat_type
        };
        let expected = |kind: ChatKind| {
            Holder::Reference(
                rspigot_data::registries::synced_index("minecraft:chat_type", kind.key()).unwrap()
                    as i32,
            )
        };
        for kind in [
            ChatKind::SayCommand,
            ChatKind::MsgIncoming,
            ChatKind::MsgOutgoing,
            ChatKind::EmoteCommand,
            ChatKind::TeamIncoming,
            ChatKind::TeamOutgoing,
        ] {
            assert_eq!(reference(kind), expected(kind), "{kind:?}");
        }
        assert_ne!(reference(ChatKind::SayCommand), reference(ChatKind::Chat));
    }

    #[test]
    fn post_effects_and_waypoints_use_their_play_packets() {
        use rspigot_core::waypoints::{
            WaypointData, WaypointIcon, WaypointOperation, WaypointPacket,
        };
        use rspigot_protocol::codec::Decode;
        let sent = encode(ClientEvent::PostEffects(vec![
            rspigot_domain::Identifier::parse("minecraft:transparency").unwrap(),
        ]));
        assert_eq!(sent[0].0, id::POST_EFFECTS);
        let sent = encode(ClientEvent::TrackedWaypoint(Box::new(WaypointPacket {
            operation: WaypointOperation::Track,
            id: uuid::Uuid::from_u128(9),
            icon: WaypointIcon {
                style: rspigot_domain::Identifier::parse("minecraft:bowtie").unwrap(),
                color: Some(0x112233),
            },
            data: Some(WaypointData::Vec3i(1, 2, 3)),
        })));
        assert_eq!(sent[0].0, id::WAYPOINT);
        let decoded = rspigot_protocol::play::waypoint::TrackedWaypoint::decode(
            Protocol::V26_3,
            &mut sent[0].1.as_slice(),
        )
        .unwrap();
        assert_eq!(decoded.color, Some(0x112233));
        assert_eq!(
            decoded.data,
            rspigot_protocol::play::waypoint::WaypointData::Vec3i(1, 2, 3)
        );
    }

    #[test]
    fn a_chunk_waypoint_is_sent_as_type_two_with_two_varints() {
        use rspigot_core::waypoints::{
            WaypointData, WaypointIcon, WaypointOperation, WaypointPacket,
        };
        use rspigot_protocol::codec::Decode;
        let sent = encode(ClientEvent::TrackedWaypoint(Box::new(WaypointPacket {
            operation: WaypointOperation::Update,
            id: uuid::Uuid::from_u128(9),
            icon: WaypointIcon::default(),
            data: Some(WaypointData::Chunk(-3, 300)),
        })));
        assert_eq!(sent[0].0, id::WAYPOINT);
        let bytes = sent[0].1.as_slice();
        let tail = [0x02, 0xFD, 0xFF, 0xFF, 0xFF, 0x0F, 0xAC, 0x02];
        assert_eq!(&bytes[bytes.len() - tail.len()..], &tail);
        let decoded = rspigot_protocol::play::waypoint::TrackedWaypoint::decode(
            Protocol::V26_3,
            &mut sent[0].1.as_slice(),
        )
        .unwrap();
        assert_eq!(
            decoded.data,
            rspigot_protocol::play::waypoint::WaypointData::Chunk(-3, 300)
        );
    }

    #[test]
    fn vanilla_dialogs_are_sent_by_reference_or_inline() {
        use rspigot_protocol::codec::Decode;
        use rspigot_protocol::common::{DialogHolder, ShowDialogHolder};
        let sent = encode(ClientEvent::ShowDialogRegistry(
            "minecraft:quick_actions".to_owned(),
        ));
        let holder = ShowDialogHolder::decode(Protocol::V26_3, &mut sent[0].1.as_slice()).unwrap();
        assert_eq!(holder.dialog, DialogHolder::Registry(1));
        let tag = rspigot_nbt::parse_tag(r#"{type:"minecraft:notice",title:"Hi"}"#).unwrap();
        let sent = encode(ClientEvent::ShowDialogInline(Box::new(tag.clone())));
        let holder = ShowDialogHolder::decode(Protocol::V26_3, &mut sent[0].1.as_slice()).unwrap();
        assert_eq!(holder.dialog, DialogHolder::Direct(tag));
    }

    #[test]
    fn clearing_a_dialog_sends_the_clear_packet() {
        let sent = encode(ClientEvent::ClearDialog);
        assert_eq!(sent, [(id::CLEAR_DIALOG, Vec::new())]);
    }

    #[test]
    fn titles_golden_bytes() {
        let times = ClientEvent::TitleTimes {
            fade_in: 10,
            stay: 70,
            fade_out: 20,
        };
        assert_eq!(
            encode(times),
            vec![(
                id::SET_TITLES_ANIMATION,
                vec![0, 0, 0, 10, 0, 0, 0, 70, 0, 0, 0, 20]
            )]
        );
        assert_eq!(
            encode(ClientEvent::ClearTitles { reset: true }),
            vec![(id::CLEAR_TITLES, vec![1])]
        );
        let hi = vec![8, 0, 2, b'H', b'i'];
        assert_eq!(
            encode(ClientEvent::TitleText(Component::text("Hi"))),
            vec![(id::SET_TITLE_TEXT, hi.clone())]
        );
        assert_eq!(
            encode(ClientEvent::SubtitleText(Component::text("Hi"))),
            vec![(id::SET_SUBTITLE_TEXT, hi)]
        );
    }

    #[test]
    fn particle_data_golden_bytes() {
        let data = |name: &str, data: ParticleData| {
            particle_options(Ids::of(Protocol::V26_3), name, &data)
                .unwrap()
                .data
        };
        let mut dust = vec![0x00, 0xFF, 0x00, 0x00];
        dust.extend_from_slice(&1.0f32.to_be_bytes());
        assert_eq!(
            data(
                "minecraft:dust",
                ParticleData::Dust {
                    color: 0xFF0000,
                    scale: 1.0
                }
            ),
            dust
        );
        assert_eq!(
            data(
                "minecraft:block",
                ParticleData::Block(rspigot_domain::BlockStateId(1))
            ),
            vec![1]
        );
        assert_eq!(
            data("minecraft:happy_villager", ParticleData::None),
            Vec::<u8>::new()
        );
    }

    fn particle_bytes(name: &str, data: ParticleData) -> Vec<u8> {
        particle_options(Ids::of(Protocol::V26_3), name, &data)
            .unwrap()
            .data
    }

    fn joined(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    #[test]
    fn dust_transition_bytes_are_from_to_scale() {
        assert_eq!(
            particle_bytes(
                "minecraft:dust_color_transition",
                ParticleData::DustTransition {
                    from: 0xFF0000,
                    to: 0x0000FF,
                    scale: 2.0,
                }
            ),
            joined(&[
                &0x00FF_0000i32.to_be_bytes(),
                &0x0000_00FFi32.to_be_bytes(),
                &2.0f32.to_be_bytes(),
            ])
        );
    }

    #[test]
    fn color_option_bytes_are_one_int() {
        assert_eq!(
            particle_bytes("minecraft:entity_effect", ParticleData::Color(0x80FF_0000)),
            0x80FF_0000u32.to_be_bytes().to_vec()
        );
    }

    #[test]
    fn spell_option_bytes_are_color_then_power() {
        assert_eq!(
            particle_bytes(
                "minecraft:effect",
                ParticleData::Spell {
                    color: 0x00AB_CDEF,
                    power: 0.5,
                }
            ),
            joined(&[&0x00AB_CDEFu32.to_be_bytes(), &0.5f32.to_be_bytes()])
        );
    }

    #[test]
    fn power_and_sculk_charge_bytes_are_one_float() {
        assert_eq!(
            particle_bytes("minecraft:dragon_breath", ParticleData::Power(1.5)),
            1.5f32.to_be_bytes().to_vec()
        );
        assert_eq!(
            particle_bytes("minecraft:sculk_charge", ParticleData::SculkCharge(-0.25)),
            (-0.25f32).to_be_bytes().to_vec()
        );
    }

    #[test]
    fn shriek_bytes_are_a_var_int_delay() {
        assert_eq!(
            particle_bytes("minecraft:shriek", ParticleData::Shriek(300)),
            vec![0xAC, 0x02]
        );
    }

    #[test]
    fn vibration_block_bytes_are_source_type_position_and_var_int_arrival() {
        let source = rspigot_data::registries::static_index(
            "minecraft:position_source_type",
            "minecraft:block",
        )
        .unwrap();
        let mut expected = vec![u8::try_from(source).unwrap()];
        Position { x: 1, y: 2, z: 3 }.encode(Protocol::V26_3, &mut expected);
        expected.push(20);
        assert_eq!(
            particle_bytes(
                "minecraft:vibration",
                ParticleData::Vibration {
                    destination: rspigot_domain::particle::VibrationTarget::Block(BlockPos::new(
                        1, 2, 3
                    )),
                    arrival: 20,
                }
            ),
            expected
        );
    }

    #[test]
    fn vibration_entity_bytes_are_source_type_var_int_id_float_offset_and_arrival() {
        let source = rspigot_data::registries::static_index(
            "minecraft:position_source_type",
            "minecraft:entity",
        )
        .unwrap();
        let mut expected = vec![u8::try_from(source).unwrap(), 5];
        expected.extend_from_slice(&0.5f32.to_be_bytes());
        expected.push(7);
        assert_eq!(
            particle_bytes(
                "minecraft:vibration",
                ParticleData::Vibration {
                    destination: rspigot_domain::particle::VibrationTarget::Entity {
                        id: rspigot_domain::EntityId(5),
                        y_offset: 0.5,
                    },
                    arrival: 7,
                }
            ),
            expected
        );
    }

    #[test]
    fn trail_bytes_are_three_doubles_color_and_var_int_duration() {
        assert_eq!(
            particle_bytes(
                "minecraft:trail",
                ParticleData::Trail {
                    target: Vec3::new(1.0, 2.0, 3.0),
                    color: 0x00FF_00FF,
                    duration: 200,
                }
            ),
            joined(&[
                &1.0f64.to_be_bytes(),
                &2.0f64.to_be_bytes(),
                &3.0f64.to_be_bytes(),
                &0x00FF_00FFu32.to_be_bytes(),
                &[0xC8, 0x01],
            ])
        );
    }

    #[test]
    fn geyser_bytes_are_an_int_then_optional_float() {
        assert_eq!(
            particle_bytes("minecraft:geyser", ParticleData::Geyser { water_blocks: 4 }),
            4i32.to_be_bytes().to_vec()
        );
        assert_eq!(
            particle_bytes(
                "minecraft:geyser_base",
                ParticleData::GeyserBase {
                    water_blocks: 4,
                    burst_impulse_base: 2.0,
                }
            ),
            joined(&[&4i32.to_be_bytes(), &2.0f32.to_be_bytes()])
        );
    }

    #[test]
    fn creeper_explosion_golden_bytes() {
        let event = ClientEvent::Explode {
            center: Vec3::new(0.5, 64.0, 2.5),
            radius: 3.0,
            block_count: 12,
            knockback: None,
            large: false,
            play_sound: true,
            gust: None,
        };
        let particle = |name: &str| registry_id("minecraft:particle_type", name);
        let sound = rspigot_data::registries::static_index(
            "minecraft:sound_event",
            "minecraft:entity.generic.explode",
        )
        .unwrap();
        let mut expected = Vec::new();
        expected.extend_from_slice(&0.5f64.to_be_bytes());
        expected.extend_from_slice(&64.0f64.to_be_bytes());
        expected.extend_from_slice(&2.5f64.to_be_bytes());
        expected.extend_from_slice(&3.0f32.to_be_bytes());
        expected.extend_from_slice(&12i32.to_be_bytes());
        expected.push(0);
        expected.push(particle("minecraft:explosion"));
        write_var(i32::try_from(sound).unwrap() + 1, &mut expected);
        expected.push(2);
        expected.push(particle("minecraft:poof"));
        expected.extend_from_slice(&0.5f32.to_be_bytes());
        expected.extend_from_slice(&1.0f32.to_be_bytes());
        expected.push(1);
        expected.push(particle("minecraft:smoke"));
        expected.extend_from_slice(&1.0f32.to_be_bytes());
        expected.extend_from_slice(&1.0f32.to_be_bytes());
        expected.push(1);
        expected.push(1);
        assert_eq!(encode(event), vec![(id::EXPLODE, expected)]);
    }

    #[test]
    fn a_wind_burst_carries_the_gust_particle_and_its_own_sound_without_block_particles_golden_bytes()
     {
        let event = ClientEvent::Explode {
            center: Vec3::new(0.5, 64.0, 2.5),
            radius: 3.0,
            block_count: 0,
            knockback: None,
            large: true,
            play_sound: true,
            gust: Some("minecraft:entity.breeze.wind_burst"),
        };
        let particle = |name: &str| registry_id("minecraft:particle_type", name);
        let sound = rspigot_data::registries::static_index(
            "minecraft:sound_event",
            "minecraft:entity.breeze.wind_burst",
        )
        .unwrap();
        let mut expected = Vec::new();
        expected.extend_from_slice(&0.5f64.to_be_bytes());
        expected.extend_from_slice(&64.0f64.to_be_bytes());
        expected.extend_from_slice(&2.5f64.to_be_bytes());
        expected.extend_from_slice(&3.0f32.to_be_bytes());
        expected.extend_from_slice(&0i32.to_be_bytes());
        expected.push(0);
        expected.push(particle("minecraft:gust_emitter_large"));
        write_var(i32::try_from(sound).unwrap() + 1, &mut expected);
        expected.push(0);
        expected.push(1);
        assert_eq!(encode(event), vec![(id::EXPLODE, expected)]);
    }

    #[test]
    fn arrow_spawn_carries_the_owner_id_golden_bytes() {
        let event = ClientEvent::SpawnEntity {
            entity: EntityId(12),
            uuid: uuid::Uuid::from_u128(2),
            kind: EntityKind::Other(registry_id("minecraft:entity_type", "minecraft:arrow").into()),
            position: Vec3::new(0.5, 65.5, 0.5),
            rotation: Rotation::new(0.0, 0.0),
            head_yaw: 0.0,
            data: 0x0102,
            velocity: Vec3::ZERO,
        };
        let mut expected = vec![12];
        expected.extend_from_slice(&0u64.to_be_bytes());
        expected.extend_from_slice(&2u64.to_be_bytes());
        expected.push(registry_id("minecraft:entity_type", "minecraft:arrow"));
        expected.extend_from_slice(&0.5f64.to_be_bytes());
        expected.extend_from_slice(&65.5f64.to_be_bytes());
        expected.extend_from_slice(&0.5f64.to_be_bytes());
        expected.extend_from_slice(&[0, 0, 0, 0, 0x82, 0x02]);
        assert_eq!(encode(event), vec![(id::ADD_ENTITY, expected)]);
    }

    fn parser_bytes(p: &CoreParser) -> Vec<u8> {
        let mut out = Vec::new();
        parser(p).encode(Protocol::V26_3, &mut out);
        out
    }

    #[test]
    fn every_argument_type_of_commands_json_has_an_encoder_entry() {
        let named = [
            ("minecraft:block_pos", 8),
            ("minecraft:block_predicate", 13),
            ("minecraft:block_state", 12),
            ("minecraft:column_pos", 9),
            ("minecraft:component", 18),
            ("minecraft:context_float_provider", 55),
            ("minecraft:context_int_provider", 56),
            ("minecraft:dialog", 58),
            ("minecraft:dimension", 41),
            ("minecraft:entity_anchor", 38),
            ("minecraft:feature", 59),
            ("minecraft:float_range", 40),
            ("minecraft:function", 37),
            ("minecraft:game_profile", 7),
            ("minecraft:gamemode", 42),
            ("minecraft:heightmap", 51),
            ("minecraft:hex_color", 17),
            ("minecraft:int_range", 39),
            ("minecraft:item_predicate", 15),
            ("minecraft:item_slot", 34),
            ("minecraft:item_stack", 14),
            ("minecraft:loot_modifier", 54),
            ("minecraft:loot_predicate", 53),
            ("minecraft:loot_table", 52),
            ("minecraft:message", 20),
            ("minecraft:nbt_compound_tag", 21),
            ("minecraft:nbt_path", 23),
            ("minecraft:nbt_tag", 22),
            ("minecraft:objective", 24),
            ("minecraft:objective_criteria", 25),
            ("minecraft:operation", 26),
            ("minecraft:particle", 27),
            ("minecraft:resource_location", 36),
            ("minecraft:rotation", 29),
            ("minecraft:scoreboard_slot", 30),
            ("minecraft:slot_source", 57),
            ("minecraft:style", 19),
            ("minecraft:swing_animation", 60),
            ("minecraft:swizzle", 32),
            ("minecraft:team", 33),
            ("minecraft:team_color", 16),
            ("minecraft:template_mirror", 49),
            ("minecraft:template_rotation", 50),
            ("minecraft:uuid", 61),
            ("minecraft:vec2", 11),
            ("minecraft:vec3", 10),
        ];
        for (name, expected) in named {
            let mut out = Vec::new();
            named_parser(name).encode(Protocol::V26_3, &mut out);
            assert_eq!(out, vec![expected], "{name}");
        }
    }

    fn with_registry(id: u8, registry: &str) -> Vec<u8> {
        let mut out = vec![id, u8::try_from(registry.len()).unwrap()];
        out.extend_from_slice(registry.as_bytes());
        out
    }

    #[test]
    fn registry_parsers_carry_their_registry_golden_bytes() {
        let registry = |r: &str| r.to_owned();
        assert_eq!(
            parser_bytes(&CoreParser::ResourceOrTagKey {
                registry: registry("minecraft:worldgen/structure")
            }),
            with_registry(45, "minecraft:worldgen/structure")
        );
        assert_eq!(
            parser_bytes(&CoreParser::ResourceKey {
                registry: registry("minecraft:worldgen/template_pool")
            }),
            with_registry(47, "minecraft:worldgen/template_pool")
        );
        assert_eq!(
            parser_bytes(&CoreParser::ResourceSelector {
                registry: registry("minecraft:test_instance")
            }),
            with_registry(48, "minecraft:test_instance")
        );
    }

    #[test]
    fn new_named_parsers_golden_bytes() {
        for (name, id) in [
            ("minecraft:slot_source", 57),
            ("minecraft:item_slot", 34),
            ("minecraft:loot_modifier", 54),
            ("minecraft:loot_table", 52),
            ("minecraft:hex_color", 17),
            ("minecraft:template_rotation", 50),
            ("minecraft:template_mirror", 49),
            ("minecraft:feature", 59),
        ] {
            assert_eq!(parser_bytes(&CoreParser::Named(name)), vec![id]);
        }
    }

    #[test]
    fn no_argument_of_the_tree_falls_back_to_a_string() {
        let tree = rspigot_core::commands::build_tree(4);
        for node in &tree.nodes {
            if let CoreNodeKind::Argument {
                name,
                parser: CoreParser::Named(known),
                ..
            } = &node.kind
            {
                assert!(
                    NAMED_PARSERS.iter().any(|(n, _)| n == known),
                    "{name}: {known}"
                );
            }
        }
    }

    #[test]
    fn a_stat_value_uses_the_registry_of_its_type() {
        let kind = |name| {
            rspigot_data::registries::static_index("minecraft:stat_type", name).unwrap() as i32
        };
        for (name, registry) in [
            ("minecraft:mined", StaticRegistry::Block),
            ("minecraft:killed_by", StaticRegistry::EntityType),
            ("minecraft:custom", StaticRegistry::CustomStat),
            ("minecraft:used", StaticRegistry::Item),
        ] {
            assert_eq!(stat_value_registry(kind(name)), Some(registry), "{name}");
        }
        assert_eq!(stat_value_registry(-1), None);
        assert_eq!(stat_value_registry(9), None);
    }

    struct Versioned(Protocol, Vec<(PacketKind, Vec<u8>)>);

    impl PacketSink for Versioned {
        fn protocol(&self) -> Protocol {
            self.0
        }

        fn queue<P: Encode + ?Sized>(
            &mut self,
            kind: PacketKind,
            packet: &P,
        ) -> Result<(), ConnectionError> {
            let mut body = Vec::new();
            packet.encode(self.0, &mut body);
            self.1.push((kind, body));
            Ok(())
        }

        fn queue_prebuilt(&mut self, _: &[u8]) {}
    }

    const NEW: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

    fn encode_for(protocol: Protocol, events: &[ClientEvent]) -> Vec<(PacketKind, Vec<u8>)> {
        let mut sink = Versioned(protocol, Vec::new());
        let mut encoder = Encoder::new(false);
        for event in events {
            encoder
                .encode(
                    event,
                    &mut sink,
                    &ChunkPacketCache::new(1024, Duration::from_secs(10)),
                    None,
                    0,
                )
                .unwrap();
        }
        sink.1
    }

    #[test]
    fn a_block_event_names_the_block_by_the_client_id() {
        for protocol in NEW {
            let packets = encode_for(
                protocol,
                &[ClientEvent::BlockEvent {
                    pos: BlockPos::new(1, 64, 2),
                    action: 1,
                    data: 2,
                    block: 938,
                }],
            );
            assert_eq!(packets.len(), 1, "{protocol:?}");
            assert_eq!(&packets[0].1[8..], &[1, 2, 180, 7], "{protocol:?}");
        }
    }

    fn join(entity: i32) -> ClientEvent {
        ClientEvent::Join(Box::new(rspigot_core::events::JoinInfo {
            entity_id: EntityId(entity),
            hardcore: false,
            dimension_names: Vec::new(),
            max_players: 1,
            view_distance: 2,
            simulation_distance: 2,
            reduced_debug_info: false,
            enable_respawn_screen: true,
            do_limited_crafting: false,
            spawn: SpawnInfo {
                dimension: rspigot_domain::world::Dimension::overworld(),
                hashed_seed: 0,
                game_mode: DomainGameMode::Survival,
                previous_game_mode: None,
                is_debug: false,
                is_flat: false,
                death_location: None,
                portal_cooldown: 0,
            },
            enforces_secure_chat: false,
        }))
    }

    const PUSH: Vec3 = Vec3::new(1.0, 0.5, -1.0);

    fn explosion(knockback: Option<Vec3>) -> ClientEvent {
        ClientEvent::Explode {
            center: Vec3::new(1.0, 2.0, 3.0),
            radius: 4.0,
            block_count: 5,
            knockback,
            large: false,
            play_sound: true,
            gust: None,
        }
    }

    #[test]
    fn mv_27_an_explosion_with_knockback_names_the_pushed_player() {
        let pushed = [join(42), explosion(Some(PUSH))];
        let still = [join(42), explosion(None)];
        for protocol in NEW {
            let mut motion = vec![42];
            LpVec3(wire_vec(PUSH)).encode(protocol, &mut motion);
            let packets = encode_for(protocol, &pushed);
            assert_eq!(packets.len(), 3);
            assert_eq!(packets[1], encode_for(protocol, &still)[1]);
            assert_eq!(packets[2], (id::ADD_ENTITY_MOTION, motion));
        }
        let packets = encode_for(Protocol::V26_3, &pushed);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[1], encode(explosion(Some(PUSH)))[0]);
        assert_eq!(packets[1].0, id::EXPLODE);
    }

    #[test]
    fn mv_27_an_explosion_without_knockback_is_one_packet() {
        let packets = encode_for(Protocol::V26_4, &[join(42), explosion(None)]);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[1].0, id::EXPLODE);
    }

    #[test]
    fn an_explosion_with_knockback_is_not_shared() {
        assert!(!Encoder::shareable(&explosion(Some(PUSH))));
        assert!(Encoder::shareable(&explosion(None)));
    }

    #[test]
    fn mv_40_a_position_sync_carries_the_head_rotation() {
        let event = ClientEvent::EntityMove {
            entity: EntityId(2),
            movement: Movement::Sync {
                path: CorePath::Linear(Vec3::ZERO),
                yaw: 90.0,
                pitch: 10.0,
                head_yaw: 33.0,
                on_ground: true,
            },
        };
        let old = encode_for(Protocol::V26_3, std::slice::from_ref(&event));
        assert_eq!(old, encode(event.clone()));
        let (front, ground) = old[0].1.split_at(old[0].1.len() - 1);
        for protocol in NEW {
            let expected = [front, &33.0f32.to_be_bytes(), ground].concat();
            assert_eq!(
                encode_for(protocol, std::slice::from_ref(&event)),
                vec![(id::ENTITY_POSITION_SYNC, expected)]
            );
        }
    }

    #[test]
    fn a_long_move_with_a_rotation_syncs_the_yaw_as_head_rotation() {
        let event = ClientEvent::EntityMoved {
            entity: EntityId(2),
            from: Vec3::ZERO,
            to: Vec3::new(9.0, 0.0, 0.0),
            rotation: Some(Rotation::new(90.0, 10.0)),
            on_ground: true,
        };
        let old = encode_for(Protocol::V26_3, std::slice::from_ref(&event));
        assert_eq!(old[0].0, id::ENTITY_POSITION_SYNC);
        let (front, ground) = old[0].1.split_at(old[0].1.len() - 1);
        let expected = [front, &90.0f32.to_be_bytes(), ground].concat();
        assert_eq!(
            encode_for(Protocol::V26_4, std::slice::from_ref(&event)),
            vec![(id::ENTITY_POSITION_SYNC, expected)]
        );
    }

    fn assert_dispenser_sound(event: i32, sound: &str, volume: f32, pitch: f32) {
        let level_event = ClientEvent::LevelEvent {
            event,
            pos: BlockPos::new(1, -2, 3),
            data: 0,
        };
        for protocol in NEW {
            let ids = Ids::of(protocol);
            let mut expected = Vec::new();
            cb::Sound::at(
                Holder::Reference(client_index(ids, StaticRegistry::SoundEvent, sound).unwrap()),
                sound_source(CoreSoundSource::Blocks),
                (1.5, -1.5, 3.5),
                volume,
                pitch,
                0,
            )
            .encode(protocol, &mut expected);
            assert_eq!(
                encode_for(protocol, std::slice::from_ref(&level_event)),
                vec![(id::SOUND, expected)]
            );
        }
        let old = encode_for(Protocol::V26_3, &[level_event]);
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].0, id::LEVEL_EVENT);
    }

    #[test]
    fn mv_29_a_dispenser_launch_is_a_sound_for_26_4() {
        assert_dispenser_sound(1002, "minecraft:block.dispenser.launch", 1.0, 1.2);
    }

    #[test]
    fn mv_29_a_dispenser_firework_is_a_sound_for_26_4() {
        assert_dispenser_sound(1004, "minecraft:entity.firework_rocket.shoot", 1.0, 1.2);
    }

    #[test]
    fn mv_29_a_dispenser_wind_charge_is_a_sound_for_26_4() {
        assert_dispenser_sound(1051, "minecraft:entity.wind_charge.throw", 0.5, 0.4);
    }

    #[test]
    fn mv_45_two_particles_carry_one_more_float() {
        for name in ["minecraft:bubble_column_up", "minecraft:current_down"] {
            for protocol in NEW {
                let ids = Ids::of(protocol);
                let options = particle_options(ids, name, &ParticleData::None).unwrap();
                assert_eq!(options.data, 0.5f32.to_be_bytes());
                let mut bytes = Vec::new();
                encode_particle_setting(ids, &ParticleSetting::Named(name.into()), &mut bytes);
                assert!(bytes.ends_with(&0.5f32.to_be_bytes()));
            }
            let ids = Ids::of(Protocol::V26_3);
            let options = particle_options(ids, name, &ParticleData::None).unwrap();
            assert!(options.data.is_empty());
        }
    }

    #[test]
    fn mv_45_the_snowball_particle_becomes_an_item_particle() {
        const SNOWBALL: &str = "minecraft:item_snowball";
        for protocol in NEW {
            let ids = Ids::of(protocol);
            let snowball = client_index(ids, StaticRegistry::Item, "minecraft:snowball").unwrap();
            let kind = client_index(ids, StaticRegistry::ParticleType, "minecraft:item").unwrap();
            let mut data = Vec::new();
            ItemStackTemplate {
                item: snowball,
                count: 1,
                components: DataComponentPatch::EMPTY,
            }
            .encode(protocol, &mut data);
            let options = particle_options(ids, SNOWBALL, &ParticleData::None).unwrap();
            assert_eq!((options.kind, &options.data), (kind, &data));
            let mut expected = Vec::new();
            options.encode(protocol, &mut expected);
            let mut bytes = Vec::new();
            encode_particle_setting(ids, &ParticleSetting::Named(SNOWBALL.into()), &mut bytes);
            assert_eq!(bytes, expected);
        }
        let ids = Ids::of(Protocol::V26_3);
        let options = particle_options(ids, SNOWBALL, &ParticleData::None).unwrap();
        assert_eq!(
            Some(options.kind),
            client_index(ids, StaticRegistry::ParticleType, SNOWBALL)
        );
        assert!(options.data.is_empty());
    }

    #[test]
    fn mv_28_biomes_resent_alone_have_4096_entries() {
        const SINGLE_SECTION_BYTES: usize = 2;
        const PALETTE_BYTES: usize = 4;
        let mut chunk = ChunkColumn::empty(
            rspigot_domain::ChunkPos::new(0, 0),
            rspigot_domain::world::WorldHeight::OVERWORLD,
            rspigot_domain::BiomeId(0),
        );
        chunk.sections_mut()[0].set_biome(0, 0, 0, rspigot_domain::BiomeId(1));
        let others = (chunk.sections().len() - 1) * SINGLE_SECTION_BYTES;
        for (protocol, longs) in [
            (Protocol::V26_3, 1),
            (Protocol::V26_4, 64),
            (Protocol::V26_4_1, 64),
        ] {
            let buffer = chunk_biome_buffer(Ids::of(protocol), &chunk);
            assert_eq!(buffer.len(), PALETTE_BYTES + longs * 8 + others);
        }
    }

    #[test]
    fn mv_18_a_zombie_villager_field_moves_by_one() {
        let zombie_villager = EntityKind::Other(
            u16::try_from(
                crate::registry::reference_index(
                    StaticRegistry::EntityType,
                    "minecraft:zombie_villager",
                )
                .unwrap(),
            )
            .unwrap(),
        );
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(2),
            kind: zombie_villager,
            entries: vec![MetadataEntry {
                index: 19,
                value: MetadataValue::Boolean(true),
            }],
        };
        for (protocol, index) in [
            (Protocol::V26_3, 19),
            (Protocol::V26_4, 20),
            (Protocol::V26_4_1, 20),
        ] {
            let packets = encode_for(protocol, std::slice::from_ref(&event));
            assert_eq!(packets.len(), 1);
            assert_eq!(packets[0].1[..2], [2, index]);
        }
    }

    const OLD: Protocol = Protocol::V26_2;

    fn reference(registry: StaticRegistry, name: &str) -> i32 {
        crate::registry::reference_index(registry, name).unwrap()
    }

    fn sink_for(protocol: Protocol, event: &ClientEvent) -> Vec<(PacketKind, Vec<u8>)> {
        encode_for(protocol, std::slice::from_ref(event))
    }

    fn entity(name: &str) -> EntityKind {
        EntityKind::Other(u16::try_from(reference(StaticRegistry::EntityType, name)).unwrap())
    }

    #[test]
    fn mv_2_a_cushion_is_an_interaction_of_its_own_size() {
        let event = ClientEvent::SpawnEntity {
            entity: EntityId(7),
            uuid: uuid::Uuid::nil(),
            kind: entity("minecraft:cushion"),
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Rotation::default(),
            head_yaw: 0.0,
            data: 0,
            velocity: Vec3::ZERO,
        };
        let sent = sink_for(OLD, &event);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].0, id::ADD_ENTITY);
        assert_eq!(sent[1].0, id::SET_ENTITY_DATA);
        let mut size = vec![7, 8, 3];
        size.extend_from_slice(&1.0f32.to_be_bytes());
        size.extend_from_slice(&[9, 3]);
        size.extend_from_slice(&0.25f32.to_be_bytes());
        size.push(0xFF);
        assert_eq!(sent[1].1, size);
        assert_eq!(sink_for(Protocol::V26_3, &event).len(), 1);
    }

    #[test]
    fn mv_2_a_dye_color_value_is_dropped() {
        let event = ClientEvent::EntityMetadata {
            entity: EntityId(2),
            kind: entity("minecraft:pig"),
            entries: vec![MetadataEntry {
                index: 8,
                value: MetadataValue::State(StateKind::DyeColor, 3),
            }],
        };
        for (_, body) in sink_for(OLD, &event) {
            assert_eq!(body, vec![2, 0xFF]);
        }
    }

    fn stepped(steps: &[(i16, i16, i16)]) -> MoveDelta {
        MoveDelta::Stepped(
            steps
                .iter()
                .map(|&(xa, ya, za)| CoreStep {
                    ticks: 1,
                    xa,
                    ya,
                    za,
                })
                .collect(),
        )
    }

    #[test]
    fn mv_2_a_stepped_path_beyond_a_short_is_several_relative_moves() {
        let event = ClientEvent::EntityMove {
            entity: EntityId(5),
            movement: Movement::PositionRotation {
                delta: stepped(&[(20000, 1, 0), (10000, 1, 0), (20000, 1, 0)]),
                yaw: 64,
                pitch: 192,
                on_ground: true,
            },
        };
        let mut first = vec![5];
        first.extend_from_slice(&30000i16.to_be_bytes());
        first.extend_from_slice(&[0, 2, 0, 0, 1]);
        let mut last = vec![5];
        last.extend_from_slice(&20000i16.to_be_bytes());
        last.extend_from_slice(&[0, 1, 0, 0, 64, 192, 1]);
        assert_eq!(
            sink_for(OLD, &event),
            vec![
                (id::MOVE_ENTITY_POS, first),
                (id::MOVE_ENTITY_POS_ROT, last)
            ]
        );
        assert_eq!(sink_for(Protocol::V26_3, &event).len(), 1);
    }

    #[test]
    fn mv_2_level_events_26_2_lacks_are_not_sent() {
        for event in [1053, 1054, 2014, 2015, 2016, 2017, 2018, 2019, 2020] {
            let local = ClientEvent::LevelEvent {
                event,
                pos: BlockPos::new(0, 0, 0),
                data: 0,
            };
            let global = ClientEvent::GlobalLevelEvent {
                event,
                pos: BlockPos::new(0, 0, 0),
                data: 0,
            };
            assert_eq!(sink_for(OLD, &local), Vec::new(), "{event}");
            assert_eq!(sink_for(OLD, &global), Vec::new(), "{event}");
            assert_eq!(sink_for(Protocol::V26_3, &local).len(), 1, "{event}");
        }
    }

    #[test]
    fn mv_2_boat_entity_events_are_not_sent() {
        for (status, kept) in [(71, false), (72, false), (3, true)] {
            let event = ClientEvent::EntityStatus {
                entity: EntityId(1),
                status: EntityStatus::Event(status),
            };
            assert_eq!(sink_for(OLD, &event).len(), usize::from(kept), "{status}");
            assert_eq!(sink_for(Protocol::V26_3, &event).len(), 1, "{status}");
        }
    }

    #[test]
    fn mv_2_the_wax_on_sound_is_not_sent() {
        let event = ClientEvent::Sound {
            sound: "minecraft:item.honeycomb.wax_on",
            source: CoreSoundSource::Blocks,
            position: Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            seed: 0,
        };
        assert_eq!(sink_for(OLD, &event), Vec::new());
        assert_eq!(sink_for(Protocol::V26_3, &event).len(), 1);
    }

    #[test]
    fn mv_2_a_swing_is_an_animation_of_the_arm() {
        for (hand, action) in [(Hand::Main, 0), (Hand::Off, 3)] {
            let swing = ClientEvent::EntitySwing {
                entity: EntityId(5),
                hand,
                style: SwingStyle::Stab,
                duration: 10,
            };
            assert_eq!(sink_for(OLD, &swing), vec![(id::ANIMATE, vec![5, action])]);
        }
        for (animation, action) in [
            (Animation::SwingMainArm, 0),
            (Animation::SwingOffHand, 3),
            (Animation::WakeUp, 2),
        ] {
            let event = ClientEvent::EntityAnimation {
                entity: EntityId(5),
                animation,
            };
            assert_eq!(sink_for(OLD, &event), vec![(id::ANIMATE, vec![5, action])]);
        }
        let still = ClientEvent::EntitySwing {
            entity: EntityId(5),
            hand: Hand::Main,
            style: SwingStyle::None,
            duration: 10,
        };
        assert_eq!(sink_for(OLD, &still), Vec::new());
    }

    #[test]
    fn mv_2_post_effects_are_not_sent() {
        let event = ClientEvent::PostEffects(Vec::new());
        assert_eq!(sink_for(OLD, &event), Vec::new());
        assert_eq!(sink_for(Protocol::V26_3, &event).len(), 1);
    }

    fn pot_data() -> rspigot_nbt::Compound {
        use rspigot_nbt::{Compound, Tag};
        let side =
            |name: &str| Tag::Compound(Compound::new().with("id", Tag::String(name.to_owned())));
        Compound::new().with(
            "sherds",
            Tag::Compound(
                Compound::new()
                    .with("back", side("minecraft:angler_pottery_sherd"))
                    .with("front", side("minecraft:poplar_planks")),
            ),
        )
    }

    fn sherd_list() -> rspigot_nbt::Tag {
        rspigot_nbt::Tag::List(
            [
                "minecraft:angler_pottery_sherd",
                "minecraft:brick",
                "minecraft:brick",
                "minecraft:pale_oak_planks",
            ]
            .map(|name| rspigot_nbt::Tag::String(name.to_owned()))
            .to_vec(),
        )
    }

    #[test]
    fn mv_2_pot_sherds_are_a_list_of_four_names() {
        let update = ClientEvent::BlockEntityUpdate {
            pos: BlockPos::new(0, 0, 0),
            kind: "decorated_pot",
            data: pot_data(),
        };
        let pot = client_index(
            Ids::of(OLD),
            StaticRegistry::BlockEntityType,
            "minecraft:decorated_pot",
        )
        .unwrap();
        let mut expected = Vec::new();
        position(BlockPos::new(0, 0, 0)).encode(OLD, &mut expected);
        write_var(pot, &mut expected);
        rspigot_nbt::write_network(
            &mut expected,
            &rspigot_nbt::Tag::Compound(rspigot_nbt::Compound::new().with("sherds", sherd_list())),
        );
        assert_eq!(
            sink_for(OLD, &update),
            vec![(id::BLOCK_ENTITY_DATA, expected)]
        );

        let infos = chunk_block_entities_for(OLD, &[("decorated_pot", pot_data())]);
        assert_eq!(
            tag_of(&infos[0]).get_list("sherds"),
            Some(match &sherd_list() {
                rspigot_nbt::Tag::List(list) => list.as_slice(),
                _ => unreachable!(),
            })
        );
    }

    #[test]
    fn mv_2_command_parsers_26_2_lacks_are_substituted() {
        for name in NAMED_PARSERS.map(|(name, _)| name) {
            let parser = client_parser(OLD, &CoreParser::Named(name));
            assert!(parser.exists_in(OLD), "{name}");
        }
        let bytes = |name| {
            let mut out = Vec::new();
            client_parser(OLD, &CoreParser::Named(name)).encode(OLD, &mut out);
            out
        };
        assert_eq!(bytes("minecraft:context_float_provider"), [53]);
        assert_eq!(bytes("minecraft:context_int_provider"), [53]);
        assert_eq!(bytes("minecraft:slot_source"), [35]);
        assert_eq!(bytes("minecraft:swing_animation"), [5, 0]);
        let mut feature = vec![47, 36];
        feature.extend_from_slice(b"minecraft:worldgen/configured_feature");
        feature[1] = u8::try_from(feature.len() - 2).unwrap();
        assert_eq!(bytes("minecraft:feature"), feature);
        assert_eq!(bytes("minecraft:dialog"), [55]);
    }

    #[test]
    fn mv_2_a_chunk_of_776_has_a_15_bit_palette_and_long_light_masks() {
        use rspigot_protocol::codec::decode_exact;

        let mut chunk = ChunkColumn::empty(
            ChunkPos::new(0, 0),
            rspigot_domain::world::WorldHeight::OVERWORLD,
            rspigot_domain::BiomeId(0),
        );
        for index in 0..4096u16 {
            chunk.sections_mut()[0].set_block(
                usize::from(index % 16),
                usize::from(index / 256),
                usize::from(index / 16 % 16),
                rspigot_domain::BlockStateId(index % 512 + 1),
            );
        }
        chunk.light.sky[0] = Some(DomainLight::filled(15));
        let mut out = Vec::new();
        chunk_packet(Ids::of(OLD), &chunk, &mut out).unwrap();
        let packet: cb::LevelChunkWithLight = decode_exact(OLD, &out[1..]).expect("decodes");
        let mut mask = Vec::new();
        packet.light.sky_y_mask.encode(OLD, &mut mask);
        assert_eq!(mask, [1, 0, 0, 0, 0, 0, 0, 0, 1]);
        let data = packet.chunk.data.as_ref();
        assert_eq!(data[4], 15);
    }

    const V775: Protocol = Protocol::V26_1;

    use rspigot_blocks::BlockKind;

    fn listed_block_entities(
        protocol: Protocol,
        blocks: &[(BlockPos, BlockKind)],
    ) -> Vec<BlockEntityInfo> {
        use rspigot_protocol::codec::decode_exact;

        let mut column = ChunkColumn::empty(
            ChunkPos::new(0, 0),
            rspigot_domain::world::WorldHeight::OVERWORLD,
            rspigot_domain::BiomeId(0),
        );
        for (pos, kind) in blocks {
            column.set_block(*pos, kind.first_state());
        }
        let mut out = Vec::new();
        chunk_packet(Ids::of(protocol), &column, &mut out).unwrap();
        let packet: cb::LevelChunkWithLight = decode_exact(protocol, &out[1..]).expect("decodes");
        packet.chunk.block_entities.into_owned()
    }

    #[test]
    fn mv_3_a_775_chunk_lists_a_bed_block_entity_for_each_bed() {
        let blocks = [
            (BlockPos::new(1, -64, 2), BlockKind::RedBed),
            (BlockPos::new(15, 70, 9), BlockKind::StrawBed),
            (BlockPos::new(3, 70, 3), BlockKind::Stone),
        ];
        let bed = Ids::of(V775).bed_block_entity_type().unwrap();
        let listed = listed_block_entities(V775, &blocks);
        let seen: Vec<(u8, u8, i16, i32, bool)> = listed
            .iter()
            .map(|info| {
                (
                    info.local_x(),
                    info.local_z(),
                    info.y,
                    info.kind,
                    info.data.is_none(),
                )
            })
            .collect();
        assert_eq!(seen, [(1, 2, -64, bed, true), (15, 9, 70, bed, true)]);
        assert!(listed_block_entities(OLD, &blocks).is_empty());
    }

    #[test]
    fn mv_3_the_reference_beds_are_the_blocks_a_775_client_sees_as_beds() {
        let ids = Ids::of(V775);
        for kind in BlockKind::ALL {
            let seen = client_index(ids, StaticRegistry::Block, kind.name())
                .and_then(|client| reference_name(ids, StaticRegistry::Block, client))
                .is_some_and(|name| name.ends_with("_bed"));
            assert_eq!(seen, rspigot_domain::bed::is_bed(kind), "{}", kind.name());
        }
    }

    #[test]
    fn mv_3_the_tnt_prime_event_is_10_for_775() {
        let primed = ClientEvent::EntityStatus {
            entity: EntityId(1),
            status: EntityStatus::Event(70),
        };
        assert_eq!(
            sink_for(V775, &primed),
            vec![(id::ENTITY_EVENT, vec![0, 0, 0, 1, 10])]
        );
        assert_eq!(
            sink_for(OLD, &primed),
            vec![(id::ENTITY_EVENT, vec![0, 0, 0, 1, 70])]
        );
    }

    #[test]
    fn mv_3_the_sulfur_spike_level_event_is_not_sent_to_775() {
        let local = ClientEvent::LevelEvent {
            event: 1052,
            pos: BlockPos::new(0, 0, 0),
            data: 0,
        };
        let global = ClientEvent::GlobalLevelEvent {
            event: 1052,
            pos: BlockPos::new(0, 0, 0),
            data: 0,
        };
        assert_eq!(sink_for(V775, &local), Vec::new());
        assert_eq!(sink_for(V775, &global), Vec::new());
        assert_eq!(sink_for(OLD, &local).len(), 1);
    }

    #[test]
    fn mv_3_a_substituted_particle_of_775_has_no_trailing_payload() {
        let ids = Ids::of(V775);
        let noxious = particle_options(ids, "minecraft:noxious_gas", &ParticleData::Color(7));
        assert!(noxious.unwrap().data.is_empty());
        let geyser = ParticleData::Geyser { water_blocks: 3 };
        assert!(particle_options(ids, "minecraft:geyser", &geyser).is_none());
        for name in ["minecraft:geyser", "minecraft:noxious_gas"] {
            let setting = ParticleSetting::Power {
                name: name.to_owned(),
                power: 1.0,
            };
            let mut bytes = Vec::new();
            encode_particle_setting(ids, &setting, &mut bytes);
            assert_eq!(bytes.len(), 1, "{name}");
            let mut newer = Vec::new();
            encode_particle_setting(Ids::of(OLD), &setting, &mut newer);
            assert_eq!(newer.len(), 5, "{name}");
        }
    }

    #[test]
    fn mv_3_a_team_without_color_is_reset_for_775() {
        use rspigot_domain::scoreboard::{CollisionRule, Visibility};

        let view = TeamView {
            display_name: rspigot_domain::text::Component::text("a"),
            prefix: rspigot_domain::text::Component::text("b"),
            suffix: rspigot_domain::text::Component::text("c"),
            nametag_visibility: Visibility::Never,
            collision_rule: CollisionRule::PushOwnTeam,
            color: None,
            options: 3,
        };
        let packet = team_packet("t", &TeamOp::Modify(view));
        let mut bytes = Vec::new();
        packet.encode(V775, &mut bytes);
        let display = [8, 0, 1, b'a'];
        assert_eq!(&bytes[3..7], display);
        assert_eq!(&bytes[7..11], [3, 1, 3, 21]);
    }
}
