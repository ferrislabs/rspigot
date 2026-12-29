use std::num::NonZeroU8;

use rspigot_core::block_editors::{JigsawEdit, StructureEdit, StructureMode, StructureUpdate};
use rspigot_core::events::{
    ChatMessage, ChatSessionKey, ClickInput, CommandBlockMode, ComponentHasher, ContainerClick,
    DigAction, Direction, Hand, HashedItem, HashedSlot, InputState, LastSeenUpdate,
    MessageSignature, MovementAction, PlayerInput, SignedCommand,
};
use rspigot_core::plugins::events::ResourcePackStatus;
use rspigot_core::ports::{TemplateMirror, TemplateRotation};
use rspigot_core::recipe_book::BookKind;
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::GameMode;
use rspigot_domain::world::Difficulty;
use rspigot_domain::{BlockPos, EntityId, ItemId, Rotation, Vec3};
use rspigot_nbt::Tag;
use rspigot_protocol::Protocol;
use rspigot_protocol::codec::{Position, decode_string};
use rspigot_protocol::common::ResourcePackAction;
use rspigot_protocol::configuration::ServerboundConfiguration;
use rspigot_protocol::play::ServerboundPlay;
use rspigot_protocol::play::gaps::{
    StructureMirror as WireMirror, StructureMode as WireStructureMode,
    StructureRotation as WireRotation, StructureUpdateType as WireUpdate,
};
use rspigot_protocol::play::serverbound::CommandBlockMode as WireCommandBlockMode;
use rspigot_protocol::play::serverbound::{
    ClientCommandAction, ContainerInput, GameRuleKey, PlayerActionKind, PlayerCommandAction,
    RecipeBookType, SeenAdvancements, SignTextSlot,
};
use rspigot_protocol::play::slot::{HashedStack, ItemStack as WireStack};
use rspigot_protocol::play::types::{
    Difficulty as WireDifficulty, Direction as WireDirection, GameMode as WireGameMode,
    Hand as WireHand,
};

use rspigot_versions::{Ids, StaticRegistry};

use crate::connection::client_settings;
use crate::registry::{UNKNOWN_ID, reference_name};

pub(crate) fn pack_status(action: ResourcePackAction) -> ResourcePackStatus {
    match action {
        ResourcePackAction::SuccessfullyLoaded => ResourcePackStatus::SuccessfullyLoaded,
        ResourcePackAction::Declined => ResourcePackStatus::Declined,
        ResourcePackAction::FailedDownload => ResourcePackStatus::FailedDownload,
        ResourcePackAction::Accepted => ResourcePackStatus::Accepted,
        ResourcePackAction::Downloaded => ResourcePackStatus::Downloaded,
        ResourcePackAction::InvalidUrl => ResourcePackStatus::InvalidUrl,
        ResourcePackAction::FailedReload => ResourcePackStatus::FailedReload,
        ResourcePackAction::Discarded => ResourcePackStatus::Discarded,
    }
}

fn tag_json(tag: &Tag) -> serde_json::Value {
    use serde_json::{Number, Value};
    let number = |value: f64| Number::from_f64(value).map_or(Value::Null, Value::Number);
    match tag {
        Tag::Byte(v) => Value::from(*v),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => number(f64::from(*v)),
        Tag::Double(v) => number(*v),
        Tag::String(v) => Value::from(v.as_str()),
        Tag::ByteArray(v) => v.iter().map(|b| Value::from(*b as i8)).collect(),
        Tag::IntArray(v) => v.iter().map(|n| Value::from(*n)).collect(),
        Tag::LongArray(v) => v.iter().map(|n| Value::from(*n)).collect(),
        Tag::List(v) => v.iter().map(tag_json).collect(),
        Tag::Compound(v) => v
            .iter()
            .map(|(key, value)| (key.to_owned(), tag_json(value)))
            .collect(),
    }
}

const BRAND_CHANNEL: &str = "minecraft:brand";
const MAX_BRAND_CHARS: usize = 32_767;

pub(crate) fn configuration_input(packet: ServerboundConfiguration) -> Option<PlayerInput> {
    match packet {
        ServerboundConfiguration::CookieResponse(p) => Some(PlayerInput::CookieResponse {
            key: p.key.as_str().to_owned(),
            payload: p.payload,
        }),
        ServerboundConfiguration::CustomClickAction(p) => Some(PlayerInput::CustomClick {
            id: p.id.to_string(),
            data: p.payload.as_ref().map(|tag| tag_json(tag).to_string()),
        }),
        ServerboundConfiguration::CustomPayload(p) if p.channel.as_str() == BRAND_CHANNEL => {
            decode_string(&mut p.data.as_slice(), MAX_BRAND_CHARS)
                .ok()
                .map(PlayerInput::ClientBrand)
        }
        ServerboundConfiguration::CustomPayload(p) => Some(PlayerInput::CustomPayload {
            channel: p.channel.as_str().to_owned(),
            data: p.data,
        }),
        _ => None,
    }
}

pub enum Decoded {
    Input(PlayerInput),
    KeepAlive(i64),
    Ping(i64),
    Ignored,
}

fn block_pos(pos: Position) -> BlockPos {
    BlockPos::new(pos.x, pos.y, pos.z)
}

fn hand(hand: WireHand) -> Hand {
    match hand {
        WireHand::MainHand => Hand::Main,
        WireHand::OffHand => Hand::Off,
    }
}

fn direction(direction: WireDirection) -> Direction {
    match direction {
        WireDirection::Down => Direction::Down,
        WireDirection::Up => Direction::Up,
        WireDirection::North => Direction::North,
        WireDirection::South => Direction::South,
        WireDirection::West => Direction::West,
        WireDirection::East => Direction::East,
    }
}

fn game_mode(mode: WireGameMode) -> GameMode {
    match mode {
        WireGameMode::Survival => GameMode::Survival,
        WireGameMode::Creative => GameMode::Creative,
        WireGameMode::Adventure => GameMode::Adventure,
        WireGameMode::Spectator => GameMode::Spectator,
    }
}

pub fn item_stack(ids: Ids, stack: &WireStack) -> Option<ItemStack> {
    if stack.is_empty() {
        return None;
    }
    let item = ids.to_reference(StaticRegistry::Item, stack.item)?;
    let item = u16::try_from(item).ok()?;
    let count = NonZeroU8::new(u8::try_from(stack.count.clamp(1, 99)).ok()?)?;
    let components = crate::components::decode_components(ids, &stack.components);
    let (item, components) = crate::components::restore_item(ids, i32::from(item), components);
    Some(ItemStack {
        item: ItemId(u16::try_from(item).ok()?),
        count,
        components,
    })
}

const UNKNOWN_COMPONENT: &str = "minecraft:unknown";

fn beacon_effect(ids: Ids, effect: Option<i32>) -> Option<i32> {
    effect.map(|id| {
        ids.to_reference(StaticRegistry::MobEffect, id)
            .unwrap_or(UNKNOWN_ID)
    })
}

fn hashed(ids: Ids, stack: &HashedStack) -> HashedSlot {
    HashedSlot(stack.0.as_ref().map(|item| {
        HashedItem {
            item: ids
                .to_reference(StaticRegistry::Item, item.item)
                .unwrap_or(UNKNOWN_ID),
            count: item.count,
            added: item
                .added
                .iter()
                .map(|component| {
                    (
                        crate::components::component_name(ids, component.type_id)
                            .unwrap_or(UNKNOWN_COMPONENT)
                            .to_owned(),
                        component.hash,
                    )
                })
                .collect(),
            removed: item
                .removed
                .iter()
                .map(|type_id| {
                    crate::components::component_name(ids, *type_id)
                        .unwrap_or(UNKNOWN_COMPONENT)
                        .to_owned()
                })
                .collect(),
            hasher: ComponentHasher(crate::components::component_hasher(ids.protocol())),
        }
    }))
}

fn last_seen(update: &rspigot_protocol::play::chat::LastSeenUpdate) -> LastSeenUpdate {
    let [low, mid, high] = update.acknowledged.0;
    LastSeenUpdate {
        offset: update.offset,
        acknowledged: u32::from(low) | u32::from(mid) << 8 | u32::from(high) << 16,
        checksum: update.checksum,
    }
}

fn click_input(input: ContainerInput) -> ClickInput {
    match input {
        ContainerInput::Pickup => ClickInput::Pickup,
        ContainerInput::QuickMove => ClickInput::QuickMove,
        ContainerInput::Swap => ClickInput::Swap,
        ContainerInput::Clone => ClickInput::Clone,
        ContainerInput::Throw => ClickInput::Throw,
        ContainerInput::QuickCraft => ClickInput::QuickCraft,
        ContainerInput::PickupAll => ClickInput::PickupAll,
    }
}

fn difficulty(value: WireDifficulty) -> Difficulty {
    match value {
        WireDifficulty::Peaceful => Difficulty::Peaceful,
        WireDifficulty::Easy => Difficulty::Easy,
        WireDifficulty::Normal => Difficulty::Normal,
        WireDifficulty::Hard => Difficulty::Hard,
    }
}

fn finite(value: f64) -> bool {
    value.is_finite()
}

fn input(value: PlayerInput) -> Decoded {
    Decoded::Input(value)
}

pub fn decode(ids: Ids, packet: ServerboundPlay) -> Decoded {
    match packet {
        ServerboundPlay::AcceptTeleportation(p) => {
            input(PlayerInput::TeleportConfirm(p.teleport_id))
        }
        ServerboundPlay::MovePlayerPos(p) if finite(p.x) && finite(p.y) && finite(p.z) => {
            input(PlayerInput::Move {
                position: Some(Vec3::new(p.x, p.y, p.z)),
                rotation: None,
                on_ground: p.flags.on_ground,
            })
        }
        ServerboundPlay::MovePlayerPosRot(p) if finite(p.x) && finite(p.y) && finite(p.z) => {
            input(PlayerInput::Move {
                position: Some(Vec3::new(p.x, p.y, p.z)),
                rotation: Some(Rotation::new(p.y_rot, p.x_rot)),
                on_ground: p.flags.on_ground,
            })
        }
        ServerboundPlay::MovePlayerRot(p) => input(PlayerInput::Move {
            position: None,
            rotation: Some(Rotation::new(p.y_rot, p.x_rot)),
            on_ground: p.flags.on_ground,
        }),
        ServerboundPlay::MoveVehicle(p)
            if finite(p.position.x) && finite(p.position.y) && finite(p.position.z) =>
        {
            input(PlayerInput::MoveVehicle {
                position: Vec3::new(p.position.x, p.position.y, p.position.z),
                rotation: Rotation::new(p.y_rot, p.x_rot),
                on_ground: p.on_ground,
            })
        }
        ServerboundPlay::PaddleBoat(p) => input(PlayerInput::PaddleBoat {
            left: p.left,
            right: p.right,
        }),
        ServerboundPlay::MovePlayerStatusOnly(p) => input(PlayerInput::Move {
            position: None,
            rotation: None,
            on_ground: p.flags.on_ground,
        }),
        ServerboundPlay::Chat(p) => input(PlayerInput::ChatMessage(Box::new(ChatMessage {
            content: p.message,
            timestamp_ms: p.timestamp,
            salt: p.salt,
            signature: p.signature.map(|signature| MessageSignature(signature.0)),
            last_seen: last_seen(&p.last_seen),
        }))),
        ServerboundPlay::ChatAck(p) => input(PlayerInput::ChatAck(p.offset)),
        ServerboundPlay::ChatCommand(p) => input(PlayerInput::Command(p.command)),
        ServerboundPlay::ChatCommandSigned(p) => input(PlayerInput::SignedCommand(SignedCommand {
            command: p.command,
            timestamp_ms: p.timestamp,
            salt: p.salt,
            arguments: p
                .argument_signatures
                .into_iter()
                .map(|entry| (entry.name, MessageSignature(entry.signature.0)))
                .collect(),
            last_seen: last_seen(&p.last_seen),
        })),
        ServerboundPlay::ChunkBatchReceived(p) => input(PlayerInput::ChunkBatchReceived {
            chunks_per_tick: p.desired_chunks_per_tick,
        }),
        ServerboundPlay::ClientCommand(p) => match p.action {
            ClientCommandAction::PerformRespawn => input(PlayerInput::Respawn),
            ClientCommandAction::RequestStats => input(PlayerInput::RequestStats),
            ClientCommandAction::RequestGameRuleValues => input(PlayerInput::RequestGameRuleValues),
        },
        ServerboundPlay::SetJigsawBlock(p) => {
            input(PlayerInput::SetJigsawBlock(Box::new(JigsawEdit {
                pos: block_pos(p.pos),
                name: p.name.to_string(),
                target: p.target.to_string(),
                pool: p.pool.to_string(),
                final_state: p.final_state,
                joint: p.joint,
                selection_priority: p.selection_priority,
                placement_priority: p.placement_priority,
            })))
        }
        ServerboundPlay::JigsawGenerate(p) => input(PlayerInput::JigsawGenerate {
            pos: block_pos(p.pos),
            levels: p.levels,
            keep_jigsaws: p.keep_jigsaws,
        }),
        ServerboundPlay::SetStructureBlock(p) => {
            input(PlayerInput::SetStructureBlock(Box::new(StructureEdit {
                pos: block_pos(p.pos),
                update: match p.update_type {
                    WireUpdate::UpdateData => StructureUpdate::UpdateData,
                    WireUpdate::SaveArea => StructureUpdate::SaveArea,
                    WireUpdate::LoadArea => StructureUpdate::LoadArea,
                    WireUpdate::ScanArea => StructureUpdate::ScanArea,
                },
                mode: match p.mode {
                    WireStructureMode::Save => StructureMode::Save,
                    WireStructureMode::Load => StructureMode::Load,
                    WireStructureMode::Corner => StructureMode::Corner,
                    WireStructureMode::Data => StructureMode::Data,
                },
                name: p.name,
                offset: p.offset.map(i32::from),
                size: p.size.map(i32::from),
                mirror: match p.mirror {
                    WireMirror::None => TemplateMirror::None,
                    WireMirror::LeftRight => TemplateMirror::LeftRight,
                    WireMirror::FrontBack => TemplateMirror::FrontBack,
                },
                rotation: match p.rotation {
                    WireRotation::None => TemplateRotation::None,
                    WireRotation::Clockwise90 => TemplateRotation::Clockwise90,
                    WireRotation::Clockwise180 => TemplateRotation::Clockwise180,
                    WireRotation::Counterclockwise90 => TemplateRotation::Counterclockwise90,
                },
                data: p.data,
                integrity: p.integrity,
                seed: p.seed,
                ignore_entities: p.ignore_entities,
                show_air: p.show_air,
                show_bounding_box: p.show_bounding_box,
                strict: p.strict,
            })))
        }
        ServerboundPlay::ClientInformation(info) => {
            input(PlayerInput::Settings(client_settings(&info)))
        }
        ServerboundPlay::CommandSuggestion(p) => input(PlayerInput::CommandSuggestion {
            id: p.id,
            text: p.command,
        }),
        ServerboundPlay::PlayerAction(p) => {
            let action = match p.action {
                PlayerActionKind::StartDestroyBlock => DigAction::Start,
                PlayerActionKind::AbortDestroyBlock => DigAction::Cancel,
                PlayerActionKind::StopDestroyBlock => DigAction::Finish,
                PlayerActionKind::DropAllItems => DigAction::DropStack,
                PlayerActionKind::DropItem => DigAction::DropItem,
                PlayerActionKind::ReleaseUseItem => DigAction::ReleaseUseItem,
                PlayerActionKind::SwapItemWithOffhand => DigAction::SwapHands,
                PlayerActionKind::Stab => DigAction::Stab,
                PlayerActionKind::CancelUseItem => DigAction::CancelUseItem,
                PlayerActionKind::ChangeDestroyDirection => DigAction::ChangeDestroyDirection,
            };
            input(PlayerInput::Dig {
                action,
                pos: block_pos(p.pos),
                face: direction(p.direction),
                sequence: p.sequence,
            })
        }
        ServerboundPlay::UseItemOn(p) => input(PlayerInput::UseItemOn {
            hand: hand(p.hand),
            pos: block_pos(p.hit.pos),
            face: direction(p.hit.direction),
            cursor: Vec3::new(
                f64::from(p.hit.cursor_x),
                f64::from(p.hit.cursor_y),
                f64::from(p.hit.cursor_z),
            ),
            inside_block: p.hit.inside,
            sequence: p.sequence,
        }),
        ServerboundPlay::UseItem(p) => input(PlayerInput::UseItem {
            hand: hand(p.hand),
            sequence: p.sequence,
            rotation: Rotation::new(p.y_rot, p.x_rot),
        }),
        ServerboundPlay::SetCarriedItem(p) => match u8::try_from(p.slot) {
            Ok(slot) if slot < 9 => input(PlayerInput::HeldSlot(slot)),
            _ => Decoded::Ignored,
        },
        ServerboundPlay::SetCreativeModeSlot(p) => input(
            if ids.protocol() >= Protocol::V26_4
                && !p.item.is_empty()
                && (ids
                    .to_reference(StaticRegistry::Item, p.item.item)
                    .is_none()
                    || crate::components::names_unknown_content(ids, &p.item.components))
            {
                PlayerInput::CreativeSlotRefused { slot: p.slot }
            } else {
                PlayerInput::CreativeSlot {
                    slot: p.slot,
                    stack: item_stack(ids, &p.item),
                }
            },
        ),
        ServerboundPlay::Punch(_) => input(PlayerInput::Swing(Hand::Main)),
        ServerboundPlay::Swing(p) => input(PlayerInput::Swing(hand(p.hand))),
        ServerboundPlay::PlayerCommand(p) => match p.action {
            PlayerCommandAction::StartSprinting => {
                input(PlayerInput::Movement(MovementAction::StartSprinting))
            }
            PlayerCommandAction::StopSprinting => {
                input(PlayerInput::Movement(MovementAction::StopSprinting))
            }
            PlayerCommandAction::StopSleeping => {
                input(PlayerInput::Movement(MovementAction::LeaveBed))
            }
            PlayerCommandAction::StartFallFlying => {
                input(PlayerInput::Movement(MovementAction::StartFallFlying))
            }
            PlayerCommandAction::StartRidingJump => input(PlayerInput::Movement(
                MovementAction::StartRidingJump(p.data),
            )),
            PlayerCommandAction::StopRidingJump => {
                input(PlayerInput::Movement(MovementAction::StopRidingJump))
            }
            PlayerCommandAction::OpenInventory => {
                input(PlayerInput::Movement(MovementAction::OpenVehicleInventory))
            }
        },
        ServerboundPlay::PlayerInput(p) => input(PlayerInput::Input(InputState {
            forward: p.forward,
            backward: p.backward,
            left: p.left,
            right: p.right,
            jump: p.jump,
            shift: p.shift,
            sprint: p.sprint,
        })),
        ServerboundPlay::PlayerLoaded(_) => input(PlayerInput::Loaded),
        ServerboundPlay::ClientTickEnd(_) => input(PlayerInput::ClientTickEnd),
        ServerboundPlay::PlayerAbilities(p) => input(PlayerInput::Abilities { flying: p.flying }),
        ServerboundPlay::ChangeGameMode(p) => input(PlayerInput::ChangeGameMode(game_mode(p.mode))),
        ServerboundPlay::PickItemFromBlock(p) => input(PlayerInput::PickBlock {
            pos: block_pos(p.pos),
            include_data: p.include_data,
        }),
        ServerboundPlay::Attack(p) => input(PlayerInput::Attack(EntityId(p.entity_id))),
        ServerboundPlay::Interact(p) => input(PlayerInput::Interact {
            target: EntityId(p.entity_id),
            hand: hand(p.hand),
            sneaking: p.using_secondary_action,
            location: Vec3::new(p.location.0.x, p.location.0.y, p.location.0.z),
        }),
        ServerboundPlay::ContainerClick(p) => input(PlayerInput::ContainerClick(ContainerClick {
            container: p.container_id,
            state_id: p.state_id,
            slot: p.slot,
            button: p.button,
            input: click_input(p.input),
            changed: p
                .changed_slots
                .iter()
                .map(|changed| (changed.slot, hashed(ids, &changed.item)))
                .collect(),
            carried: hashed(ids, &p.carried),
        })),
        ServerboundPlay::ContainerClose(p) => input(PlayerInput::ContainerClose(p.container_id)),
        ServerboundPlay::SetBeacon(p) => input(PlayerInput::SetBeacon {
            primary: beacon_effect(ids, p.primary),
            secondary: beacon_effect(ids, p.secondary),
        }),
        ServerboundPlay::ContainerButtonClick(p) => input(PlayerInput::ContainerButtonClick {
            window: p.container_id,
            button: p.button_id,
        }),
        ServerboundPlay::ContainerSlotStateChanged(p) => input(PlayerInput::ContainerSlotState {
            window: p.container_id,
            slot: p.slot_id,
            enabled: p.new_state,
        }),
        ServerboundPlay::SelectTrade(p) => input(PlayerInput::SelectTrade(p.item)),
        ServerboundPlay::SelectBundleItem(p) => input(PlayerInput::BundleItemSelected {
            slot: p.slot_id,
            index: p.selected_item_index,
        }),
        ServerboundPlay::RenameItem(p) => input(PlayerInput::RenameItem(p.name)),
        ServerboundPlay::SeenAdvancements(action) => {
            input(PlayerInput::AdvancementTab(match action {
                SeenAdvancements::OpenedTab { tab } => Some(tab),
                SeenAdvancements::ClosedScreen => None,
            }))
        }
        ServerboundPlay::PlaceRecipe(p) => input(PlayerInput::PlaceRecipe {
            window: p.container_id,
            display_id: p.recipe,
            max: p.use_max_items,
        }),
        ServerboundPlay::RecipeBookSeen(p) => input(PlayerInput::RecipeSeen(p.recipe)),
        ServerboundPlay::RecipeBookSettings(p) => input(PlayerInput::RecipeBookSettings {
            kind: match p.book {
                RecipeBookType::Crafting => BookKind::Crafting,
                RecipeBookType::Furnace => BookKind::Furnace,
                RecipeBookType::BlastFurnace => BookKind::BlastFurnace,
                RecipeBookType::Smoker => BookKind::Smoker,
            },
            open: p.open,
            filtering: p.filtering,
        }),
        ServerboundPlay::EditBook(p) => input(PlayerInput::EditBook {
            slot: p.slot,
            pages: p.pages.clone(),
            title: p.title.clone(),
        }),
        ServerboundPlay::SignUpdate(p) => input(PlayerInput::SignUpdate {
            pos: block_pos(p.pos),
            front: matches!(p.slot, SignTextSlot::Front),
            lines: p.lines.to_vec(),
        }),
        ServerboundPlay::SetCommandBlock(p) => input(PlayerInput::SetCommandBlock {
            pos: block_pos(p.pos),
            command: p.command,
            mode: match p.mode {
                WireCommandBlockMode::Sequence => CommandBlockMode::Sequence,
                WireCommandBlockMode::Auto => CommandBlockMode::Auto,
                WireCommandBlockMode::Redstone => CommandBlockMode::Redstone,
            },
            track_output: p.track_output,
            conditional: p.conditional,
            automatic: p.automatic,
        }),
        ServerboundPlay::SetCommandMinecart(p) => input(PlayerInput::SetCommandMinecart {
            entity: EntityId(p.entity_id),
            command: p.command,
            track_output: p.track_output,
        }),
        ServerboundPlay::ResourcePack(p) => input(PlayerInput::ResourcePack {
            id: p.id,
            status: pack_status(p.action),
        }),
        ServerboundPlay::CookieResponse(p) => input(PlayerInput::CookieResponse {
            key: p.key.as_str().to_owned(),
            payload: p.payload,
        }),
        ServerboundPlay::CustomClickAction(p) => input(PlayerInput::CustomClick {
            id: p.id.to_string(),
            data: p.payload.as_ref().map(|tag| tag_json(tag).to_string()),
        }),
        ServerboundPlay::ChangeDifficulty(p) => {
            input(PlayerInput::ChangeDifficulty(difficulty(p.difficulty)))
        }
        ServerboundPlay::LockDifficulty(p) => input(PlayerInput::LockDifficulty(p.locked)),
        ServerboundPlay::BlockEntityTagQuery(p) => input(PlayerInput::BlockTagQuery {
            transaction: p.transaction_id,
            pos: block_pos(p.pos),
        }),
        ServerboundPlay::EntityTagQuery(p) => input(PlayerInput::EntityTagQuery {
            transaction: p.transaction_id,
            entity: EntityId(p.entity_id),
        }),
        ServerboundPlay::TeleportToEntity(p) => input(PlayerInput::TeleportToEntity(p.target)),
        ServerboundPlay::SetGameRule(p) => input(PlayerInput::SetGameRules(
            p.entries
                .into_iter()
                .filter_map(|entry| {
                    let rule = match &entry.rule {
                        GameRuleKey::Name(name) => name.as_str(),
                        GameRuleKey::Id(id) => reference_name(ids, StaticRegistry::GameRule, *id)?,
                    };
                    Some((rule.to_owned(), entry.value))
                })
                .collect(),
        )),
        ServerboundPlay::ChatSessionUpdate(p) => input(PlayerInput::ChatSession(ChatSessionKey {
            session: p.session.session_id,
            expires_at_ms: p.session.expires_at,
            public_key: p.session.public_key,
            key_signature: p.session.key_signature,
        })),
        ServerboundPlay::CustomPayload(p) if p.channel.as_str() == BRAND_CHANNEL => {
            match decode_string(&mut p.data.as_slice(), MAX_BRAND_CHARS) {
                Ok(brand) => input(PlayerInput::ClientBrand(brand)),
                Err(_) => Decoded::Ignored,
            }
        }
        ServerboundPlay::CustomPayload(p) => input(PlayerInput::CustomPayload {
            channel: p.channel.as_str().to_owned(),
            data: p.data,
        }),
        ServerboundPlay::PickItemFromEntity(p) => input(PlayerInput::PickEntity {
            entity: EntityId(p.entity_id),
            include_data: p.include_data,
        }),
        ServerboundPlay::SpectatorAction(p) => input(PlayerInput::SpectatorAction(
            p.spectate_entity_id.map(EntityId),
        )),
        ServerboundPlay::SpectateEntity(p) => {
            input(PlayerInput::SpectatorAction(Some(EntityId(p.entity_id))))
        }
        ServerboundPlay::KeepAlive(p) => Decoded::KeepAlive(p.id),
        ServerboundPlay::PingRequest(p) => Decoded::Ping(p.time),
        _ => Decoded::Ignored,
    }
}

#[cfg(test)]
mod tests {
    use rspigot_protocol::PacketKind;
    use rspigot_protocol::codec::Encode;
    use rspigot_protocol::ids::play::serverbound as sb;

    use super::*;

    use rspigot_protocol::play::slot::DataComponentPatch;
    use std::num::NonZeroU8;

    fn ids() -> Ids {
        Ids::of(Protocol::V26_3)
    }

    fn parsed(kind: PacketKind, body: &[u8]) -> ServerboundPlay {
        let id = kind.id(Protocol::V26_3).unwrap();
        ServerboundPlay::decode(Protocol::V26_3, id, body).unwrap()
    }

    fn decoded(kind: PacketKind, body: &[u8]) -> PlayerInput {
        match decode(ids(), parsed(kind, body)) {
            Decoded::Input(input) => input,
            _ => panic!("packet {} was not turned into a player input", kind.name()),
        }
    }

    #[test]
    fn the_game_rule_request_and_the_block_editors_become_inputs() {
        assert_eq!(
            decoded(sb::CLIENT_COMMAND, &[2]),
            PlayerInput::RequestGameRuleValues
        );
        let pos = Position { x: 1, y: 2, z: 3 };
        let mut body = Vec::new();
        pos.encode(Protocol::V26_3, &mut body);
        body.extend_from_slice(&[4, 1]);
        assert_eq!(
            decoded(sb::JIGSAW_GENERATE, &body),
            PlayerInput::JigsawGenerate {
                pos: BlockPos::new(1, 2, 3),
                levels: 4,
                keep_jigsaws: true
            }
        );
        let jigsaw = rspigot_protocol::play::gaps::SetJigsawBlock {
            pos,
            name: rspigot_protocol::common::Identifier::parse("a").unwrap(),
            target: rspigot_protocol::common::Identifier::parse("b").unwrap(),
            pool: rspigot_protocol::common::Identifier::parse("p").unwrap(),
            final_state: "air".to_owned(),
            joint: "aligned".to_owned(),
            selection_priority: 3,
            placement_priority: 4,
        };
        let mut body = Vec::new();
        jigsaw.encode(Protocol::V26_3, &mut body);
        let PlayerInput::SetJigsawBlock(edit) = decoded(sb::SET_JIGSAW_BLOCK, &body) else {
            panic!("a jigsaw edit");
        };
        assert_eq!(edit.pool, "minecraft:p");
        assert_eq!(edit.joint, "aligned");
        assert_eq!(edit.placement_priority, 4);
        let structure = rspigot_protocol::play::gaps::SetStructureBlock {
            pos,
            update_type: WireUpdate::LoadArea,
            mode: WireStructureMode::Load,
            name: "n".to_owned(),
            offset: [1, -2, 3],
            size: [4, 5, 6],
            mirror: WireMirror::FrontBack,
            rotation: WireRotation::Clockwise180,
            data: String::new(),
            integrity: 0.5,
            seed: 7,
            ignore_entities: true,
            show_air: false,
            show_bounding_box: true,
            strict: false,
        };
        let mut body = Vec::new();
        structure.encode(Protocol::V26_3, &mut body);
        let PlayerInput::SetStructureBlock(edit) = decoded(sb::SET_STRUCTURE_BLOCK, &body) else {
            panic!("a structure edit");
        };
        assert_eq!(edit.update, StructureUpdate::LoadArea);
        assert_eq!(edit.mode, StructureMode::Load);
        assert_eq!(edit.offset, [1, -2, 3]);
        assert_eq!(edit.mirror, TemplateMirror::FrontBack);
        assert_eq!(edit.rotation, TemplateRotation::Clockwise180);
        assert!(edit.ignore_entities && edit.show_bounding_box && !edit.strict);
    }

    #[test]
    fn a_bundle_selection_becomes_a_player_input() {
        assert_eq!(
            decoded(sb::BUNDLE_ITEM_SELECTED, &[36, 1]),
            PlayerInput::BundleItemSelected { slot: 36, index: 1 }
        );
    }

    #[test]
    fn test_blocks_and_debug_subscriptions_are_ignored() {
        let ignored = |kind: PacketKind, body: &[u8]| {
            matches!(decode(ids(), parsed(kind, body)), Decoded::Ignored)
        };
        assert!(ignored(sb::DEBUG_SUBSCRIPTION_REQUEST, &[1, 0]));
        let mut test_block = Vec::new();
        Position { x: 0, y: 0, z: 0 }.encode(Protocol::V26_3, &mut test_block);
        test_block.extend_from_slice(&[1, 1, b'x']);
        assert!(ignored(sb::SET_TEST_BLOCK, &test_block));
    }

    #[test]
    fn vehicle_moves_become_inputs() {
        let mut body = Vec::new();
        for value in [1.0f64, 2.0, 3.0] {
            body.extend_from_slice(&value.to_be_bytes());
        }
        body.extend_from_slice(&90.0f32.to_be_bytes());
        body.extend_from_slice(&0.0f32.to_be_bytes());
        body.push(1);
        assert_eq!(
            decoded(sb::MOVE_VEHICLE, &body),
            PlayerInput::MoveVehicle {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Rotation::new(90.0, 0.0),
                on_ground: true,
            }
        );
    }

    fn decoded_as(protocol: Protocol, kind: PacketKind, body: &[u8]) -> PlayerInput {
        let id = kind.id(protocol).unwrap();
        let packet = ServerboundPlay::decode(protocol, id, body).unwrap();
        match decode(Ids::of(protocol), packet) {
            Decoded::Input(input) => input,
            _ => panic!("packet {} was not turned into a player input", kind.name()),
        }
    }

    #[test]
    fn mv_41_cancel_use_item_reaches_the_core() {
        let mut body = vec![7];
        Position { x: 1, y: 2, z: 3 }.encode(Protocol::V26_4, &mut body);
        body.extend_from_slice(&[0, 5]);
        assert_eq!(
            decoded_as(Protocol::V26_4, sb::PLAYER_ACTION, &body),
            PlayerInput::Dig {
                action: DigAction::CancelUseItem,
                pos: BlockPos::new(1, 2, 3),
                face: Direction::Down,
                sequence: 5,
            }
        );
    }

    #[test]
    fn mv_42_a_game_rule_id_names_its_rule() {
        const RULE: &str = "minecraft:keep_inventory";
        let id = crate::registry::client_index(
            Ids::of(Protocol::V26_4_1),
            StaticRegistry::GameRule,
            RULE,
        )
        .unwrap();
        let mut by_name = vec![1];
        for text in [RULE, "true"] {
            text.to_owned().encode(Protocol::V26_3, &mut by_name);
        }
        let mut by_id = vec![2];
        for rule in [id, 9999] {
            rspigot_protocol::codec::VarInt(rule).encode(Protocol::V26_4_1, &mut by_id);
            "true".to_owned().encode(Protocol::V26_4_1, &mut by_id);
        }
        assert_eq!(
            decoded_as(Protocol::V26_4_1, sb::SET_GAME_RULE, &by_id),
            decoded(sb::SET_GAME_RULE, &by_name)
        );
    }

    #[test]
    fn mv_19_an_item_the_reference_lacks_is_refused() {
        for protocol in [Protocol::V26_3, Protocol::V26_4] {
            let ids = Ids::of(protocol);
            let unknown = (1..)
                .find(|id| ids.to_reference(StaticRegistry::Item, *id).is_none())
                .unwrap();
            let mut body = vec![0, 36, 1];
            rspigot_protocol::codec::VarInt(unknown).encode(protocol, &mut body);
            body.extend_from_slice(&[0, 0]);
            let expected = if protocol == Protocol::V26_3 {
                PlayerInput::CreativeSlot {
                    slot: 36,
                    stack: None,
                }
            } else {
                PlayerInput::CreativeSlotRefused { slot: 36 }
            };
            assert_eq!(
                decoded_as(protocol, sb::SET_CREATIVE_MODE_SLOT, &body),
                expected
            );
        }
    }

    fn client_id(registry: StaticRegistry, name: &str) -> i32 {
        crate::registry::client_index(Ids::of(Protocol::V26_4_1), registry, name).unwrap()
    }

    fn component(name: &str) -> i32 {
        client_id(StaticRegistry::DataComponentType, name)
    }

    fn var(value: i32, out: &mut Vec<u8>) {
        rspigot_protocol::play::wire::write_var(value, out);
    }

    fn creative(protocol: Protocol, item: &str, added: &[(i32, Vec<u8>)]) -> PlayerInput {
        let item = crate::registry::client_index(Ids::of(protocol), StaticRegistry::Item, item);
        let mut body = vec![0, 36, 1];
        var(item.unwrap(), &mut body);
        var(i32::try_from(added.len()).unwrap(), &mut body);
        var(0, &mut body);
        for (type_id, data) in added {
            var(*type_id, &mut body);
            var(i32::try_from(data.len()).unwrap(), &mut body);
            body.extend_from_slice(data);
        }
        decoded_as(protocol, sb::SET_CREATIVE_MODE_SLOT, &body)
    }

    fn kept(input: PlayerInput) -> ItemStack {
        let PlayerInput::CreativeSlot { slot: 36, stack } = input else {
            panic!("not a creative slot: {input:?}");
        };
        stack.unwrap()
    }

    fn potion(id: i32) -> (i32, Vec<u8>) {
        let mut data = vec![1];
        var(id, &mut data);
        data.extend([0, 0, 0]);
        (component("minecraft:potion_contents"), data)
    }

    const NEWER_POTION: i32 = 46;
    const NEWER_ITEM: i32 = 12;

    #[test]
    fn a_creative_potion_of_a_newer_version_is_refused() {
        let ids = Ids::of(Protocol::V26_4_1);
        assert_eq!(ids.to_reference(StaticRegistry::Potion, NEWER_POTION), None);
        assert_eq!(
            creative(
                Protocol::V26_4_1,
                "minecraft:potion",
                &[potion(NEWER_POTION)]
            ),
            PlayerInput::CreativeSlotRefused { slot: 36 }
        );
    }

    #[test]
    fn a_creative_bundle_holding_a_newer_item_is_refused() {
        let ids = Ids::of(Protocol::V26_4_1);
        assert_eq!(ids.to_reference(StaticRegistry::Item, NEWER_ITEM), None);
        let mut data = vec![2];
        for item in [
            client_id(StaticRegistry::Item, "minecraft:diamond"),
            NEWER_ITEM,
        ] {
            var(item, &mut data);
            data.extend([1, 0, 0]);
        }
        assert_eq!(
            creative(
                Protocol::V26_4_1,
                "minecraft:bundle",
                &[(component("minecraft:bundle_contents"), data)]
            ),
            PlayerInput::CreativeSlotRefused { slot: 36 }
        );
    }

    #[test]
    fn a_creative_potion_of_the_reference_is_kept() {
        let id = client_id(StaticRegistry::Potion, "minecraft:healing");
        let stack = kept(creative(
            Protocol::V26_4_1,
            "minecraft:potion",
            &[potion(id)],
        ));
        assert!(stack.components.get("minecraft:potion_contents").is_some());
    }

    #[test]
    fn a_creative_slot_with_a_dispense_behavior_is_still_accepted() {
        let stack = kept(creative(
            Protocol::V26_4_1,
            "minecraft:stone",
            &[
                (45, vec![8, 0, 1, b'a']),
                (component("minecraft:custom_name"), vec![8, 0, 1, b'A']),
            ],
        ));
        assert_eq!(
            stack.components.get("minecraft:custom_name"),
            Some(&Tag::String("A".to_owned()))
        );
        assert_eq!(stack.components.iter().count(), 1);
    }

    #[test]
    fn a_777_slot_with_a_component_that_does_not_decode_is_still_accepted() {
        let contents = crate::components::component_type(ids(), "minecraft:potion_contents");
        let stack = kept(creative(
            Protocol::V26_3,
            "minecraft:potion",
            &[(contents.unwrap(), potion(9999).1)],
        ));
        assert!(stack.components.get("minecraft:potion_contents").is_none());
    }

    #[test]
    fn a_creative_slot_keeps_the_components_of_the_client_stack() {
        let body = [0, 36, 1, 1, 1, 1, 6, 4, 8, 0, 1, 0x41, 3];
        let PlayerInput::CreativeSlot { slot, stack } = decoded(sb::SET_CREATIVE_MODE_SLOT, &body)
        else {
            panic!("not a creative slot");
        };
        assert_eq!(slot, 36);
        let stack = stack.unwrap();
        assert_eq!(stack.item, ItemId(1));
        assert_eq!(
            stack.components.get("minecraft:custom_name"),
            Some(&Tag::String("A".to_owned()))
        );
    }

    #[test]
    fn paddles_become_inputs() {
        assert_eq!(
            decoded(sb::PADDLE_BOAT, &[0, 1]),
            PlayerInput::PaddleBoat {
                left: false,
                right: true,
            }
        );
    }

    #[test]
    fn container_click_golden_bytes_become_a_click() {
        let body = [0, 3, 0xFC, 0x19, 1, 4, 1, 0, 36, 1, 1, 4, 0, 0, 0];
        assert_eq!(
            decoded(sb::CONTAINER_CLICK, &body),
            PlayerInput::ContainerClick(ContainerClick {
                container: 0,
                state_id: 3,
                slot: -999,
                button: 1,
                input: ClickInput::Throw,
                changed: vec![(
                    36,
                    HashedSlot(Some(HashedItem {
                        item: 1,
                        count: 4,
                        added: Vec::new(),
                        removed: Vec::new(),
                        hasher: ComponentHasher(crate::components::component_hash),
                    }))
                )],
                carried: HashedSlot::EMPTY,
            })
        );
    }

    #[test]
    fn a_vanilla_component_hash_matches_the_stack_the_server_holds() {
        let custom_name =
            crate::components::component_type(Ids::of(Protocol::V26_3), "minecraft:custom_name")
                .unwrap();
        let mut body = vec![0, 1, 0, 0, 0, 0, 0, 1, 1, 1, 1];
        body.push(u8::try_from(custom_name).unwrap());
        body.extend(815_466_656_i32.to_be_bytes());
        body.push(0);
        let PlayerInput::ContainerClick(click) = decoded(sb::CONTAINER_CLICK, &body) else {
            panic!("not a click");
        };
        let mut held = ItemStack::new(ItemId(1), NonZeroU8::new(1).unwrap());
        held.components
            .insert("minecraft:custom_name", Tag::String("Hello".to_owned()));
        assert!(click.carried.matches(&Some(held.clone())));
        held.components
            .insert("minecraft:custom_name", Tag::String("Other".to_owned()));
        assert!(!click.carried.matches(&Some(held)));
    }

    #[test]
    fn a_signed_chat_keeps_its_timestamp_salt_signature_and_last_seen_update() {
        let mut body = vec![2, b'h', b'i'];
        body.extend(1_700_000_000_123_i64.to_be_bytes());
        body.extend(77_i64.to_be_bytes());
        body.push(1);
        body.extend([9u8; 256]);
        body.extend([3, 0b0000_0101, 0b0000_0010, 0b0000_1000, 0xFE]);
        assert_eq!(
            decoded(sb::CHAT, &body),
            PlayerInput::ChatMessage(Box::new(ChatMessage {
                content: "hi".to_owned(),
                timestamp_ms: 1_700_000_000_123,
                salt: 77,
                signature: Some(MessageSignature([9; 256])),
                last_seen: LastSeenUpdate {
                    offset: 3,
                    acknowledged: 0b0000_1000_0000_0010_0000_0101,
                    checksum: -2,
                },
            }))
        );
    }

    #[test]
    fn an_unsigned_chat_has_no_signature() {
        let mut body = vec![1, b'x'];
        body.extend(5_i64.to_be_bytes());
        body.extend(6_i64.to_be_bytes());
        body.push(0);
        body.extend([0, 0, 0, 0, 0]);
        let PlayerInput::ChatMessage(message) = decoded(sb::CHAT, &body) else {
            panic!("not a chat");
        };
        assert_eq!(message.signature, None);
        assert_eq!(message.last_seen, LastSeenUpdate::default());
    }

    #[test]
    fn a_chat_acknowledgement_carries_its_offset() {
        assert_eq!(decoded(sb::CHAT_ACK, &[5]), PlayerInput::ChatAck(5));
    }

    #[test]
    fn a_signed_command_keeps_each_argument_signature() {
        let mut body = vec![9];
        body.extend(b"msg a hey");
        body.extend(10_i64.to_be_bytes());
        body.extend(11_i64.to_be_bytes());
        body.push(1);
        body.extend([7, b'm', b'e', b's', b's', b'a', b'g', b'e']);
        body.extend([4u8; 256]);
        body.extend([0, 0, 0, 0, 0]);
        assert_eq!(
            decoded(sb::CHAT_COMMAND_SIGNED, &body),
            PlayerInput::SignedCommand(SignedCommand {
                command: "msg a hey".to_owned(),
                timestamp_ms: 10,
                salt: 11,
                arguments: vec![("message".to_owned(), MessageSignature([4; 256]))],
                last_seen: LastSeenUpdate::default(),
            })
        );
    }

    #[test]
    fn renaming_carries_the_typed_name() {
        assert_eq!(
            decoded(sb::RENAME_ITEM, &[2, b'h', b'i']),
            PlayerInput::RenameItem("hi".into())
        );
    }

    #[test]
    fn selecting_a_trade_carries_its_index() {
        assert_eq!(decoded(sb::SELECT_TRADE, &[2]), PlayerInput::SelectTrade(2));
    }

    #[test]
    fn container_click_with_component_hashes_keeps_each_hash_by_component_name() {
        let body = [0, 1, 0, 36, 0, 0, 0, 1, 1, 5, 1, 7, 0, 0, 0, 9, 0];
        let PlayerInput::ContainerClick(click) = decoded(sb::CONTAINER_CLICK, &body) else {
            panic!("not a click");
        };
        assert_eq!(click.input, ClickInput::Pickup);
        assert!(click.changed.is_empty());
        assert_eq!(
            click.carried,
            HashedSlot(Some(HashedItem {
                item: 1,
                count: 5,
                added: vec![("minecraft:minimum_attack_charge".to_owned(), 9)],
                removed: Vec::new(),
                hasher: ComponentHasher(crate::components::component_hash),
            }))
        );
    }

    #[test]
    fn placing_a_recipe_carries_the_window_the_display_id_and_the_maximum() {
        assert_eq!(
            decoded(sb::PLACE_RECIPE, &[1, 5, 1]),
            PlayerInput::PlaceRecipe {
                window: 1,
                display_id: 5,
                max: true,
            }
        );
        assert_eq!(
            decoded(sb::RECIPE_BOOK_SEEN_RECIPE, &[5]),
            PlayerInput::RecipeSeen(5)
        );
    }

    #[test]
    fn opening_a_tab_or_closing_the_screen_decodes_to_the_tab() {
        let mut opened = vec![0];
        "minecraft:story/root"
            .to_owned()
            .encode(Protocol::V26_3, &mut opened);
        assert_eq!(
            decoded(sb::SEEN_ADVANCEMENTS, &opened),
            PlayerInput::AdvancementTab(Some("minecraft:story/root".to_owned()))
        );
        assert_eq!(
            decoded(sb::SEEN_ADVANCEMENTS, &[1]),
            PlayerInput::AdvancementTab(None)
        );
    }

    #[test]
    fn a_client_command_asks_for_the_stats() {
        assert_eq!(decoded(sb::CLIENT_COMMAND, &[1]), PlayerInput::RequestStats);
    }

    #[test]
    fn recipe_book_settings_carry_the_book_and_both_flags() {
        assert_eq!(
            decoded(sb::RECIPE_BOOK_CHANGE_SETTINGS, &[3, 1, 1]),
            PlayerInput::RecipeBookSettings {
                kind: BookKind::Smoker,
                open: true,
                filtering: true,
            }
        );
    }

    #[test]
    fn an_edit_book_carries_its_slot_pages_and_optional_title() {
        let mut body = vec![0, 2];
        for page in ["a", "bc"] {
            page.to_owned().encode(Protocol::V26_3, &mut body);
        }
        body.push(1);
        "T".to_owned().encode(Protocol::V26_3, &mut body);
        assert_eq!(
            decoded(sb::EDIT_BOOK, &body),
            PlayerInput::EditBook {
                slot: 0,
                pages: vec!["a".to_owned(), "bc".to_owned()],
                title: Some("T".to_owned()),
            }
        );
    }

    #[test]
    fn a_sign_update_carries_its_side_and_four_lines() {
        let mut body = Vec::new();
        Position { x: 1, y: 64, z: 2 }.encode(Protocol::V26_3, &mut body);
        for line in ["a", "", "c", "d"] {
            line.to_owned().encode(Protocol::V26_3, &mut body);
        }
        body.push(0);
        assert_eq!(
            decoded(sb::SIGN_UPDATE, &body),
            PlayerInput::SignUpdate {
                pos: BlockPos::new(1, 64, 2),
                front: false,
                lines: ["a", "", "c", "d"].map(str::to_owned).to_vec(),
            }
        );
        let last = body.len() - 1;
        body[last] = 1;
        assert!(matches!(
            decoded(sb::SIGN_UPDATE, &body),
            PlayerInput::SignUpdate { front: true, .. }
        ));
    }

    #[test]
    fn a_set_command_block_carries_its_mode_and_flags() {
        let mut body = Vec::new();
        Position { x: 1, y: 64, z: 2 }.encode(Protocol::V26_3, &mut body);
        "say hi".to_owned().encode(Protocol::V26_3, &mut body);
        body.extend_from_slice(&[2, 0x05]);
        assert_eq!(
            decoded(sb::SET_COMMAND_BLOCK, &body),
            PlayerInput::SetCommandBlock {
                pos: BlockPos::new(1, 64, 2),
                command: "say hi".to_owned(),
                mode: CommandBlockMode::Redstone,
                track_output: true,
                conditional: false,
                automatic: true,
            }
        );
        let mode = body.len() - 2;
        body[mode] = 0;
        assert!(matches!(
            decoded(sb::SET_COMMAND_BLOCK, &body),
            PlayerInput::SetCommandBlock {
                mode: CommandBlockMode::Sequence,
                ..
            }
        ));
        body[mode] = 1;
        assert!(matches!(
            decoded(sb::SET_COMMAND_BLOCK, &body),
            PlayerInput::SetCommandBlock {
                mode: CommandBlockMode::Auto,
                ..
            }
        ));
    }

    #[test]
    fn a_set_command_minecart_carries_its_entity_command_and_tracking() {
        let mut body = Vec::new();
        rspigot_protocol::codec::VarInt(300).encode(Protocol::V26_3, &mut body);
        "say hi".to_owned().encode(Protocol::V26_3, &mut body);
        body.push(1);
        assert_eq!(
            decoded(sb::SET_COMMAND_MINECART, &body),
            PlayerInput::SetCommandMinecart {
                entity: EntityId(300),
                command: "say hi".to_owned(),
                track_output: true,
            }
        );
    }

    #[test]
    fn a_resource_pack_answer_becomes_an_input() {
        let mut body = 7u128.to_be_bytes().to_vec();
        body.push(1);
        assert_eq!(
            decoded(sb::RESOURCE_PACK, &body),
            PlayerInput::ResourcePack {
                id: uuid::Uuid::from_u128(7),
                status: ResourcePackStatus::Declined,
            }
        );
    }

    #[test]
    fn a_spectator_action_names_its_entity_or_none() {
        use rspigot_protocol::ids::play::serverbound as sb;
        assert_eq!(
            decoded(sb::SPECTATOR_ACTION, &[6]),
            PlayerInput::SpectatorAction(Some(EntityId(5)))
        );
        assert_eq!(
            decoded(sb::SPECTATOR_ACTION, &[0]),
            PlayerInput::SpectatorAction(None)
        );
    }

    #[test]
    fn a_cookie_response_becomes_an_input() {
        let mut body = vec![4];
        body.extend_from_slice(b"a:bc");
        body.push(1);
        body.extend_from_slice(&[2, 7, 8]);
        assert_eq!(
            decoded(sb::COOKIE_RESPONSE, &body),
            PlayerInput::CookieResponse {
                key: "a:bc".to_owned(),
                payload: Some(vec![7, 8]),
            }
        );
        let mut absent = vec![4];
        absent.extend_from_slice(b"a:bc");
        absent.push(0);
        assert_eq!(
            decoded(sb::COOKIE_RESPONSE, &absent),
            PlayerInput::CookieResponse {
                key: "a:bc".to_owned(),
                payload: None,
            }
        );
    }

    #[test]
    fn a_custom_click_carries_its_payload_as_json() {
        let mut body = vec![8];
        body.extend_from_slice(b"shop:buy");
        let mut nbt = vec![10, 3, 0, 1, b'n', 0, 0, 0, 5, 0];
        body.push(u8::try_from(nbt.len()).unwrap());
        body.append(&mut nbt);
        assert_eq!(
            decoded(sb::CUSTOM_CLICK_ACTION, &body),
            PlayerInput::CustomClick {
                id: "shop:buy".to_owned(),
                data: Some("{\"n\":5}".to_owned()),
            }
        );
        let mut bare = vec![8];
        bare.extend_from_slice(b"shop:buy");
        bare.extend_from_slice(&[1, 0]);
        assert_eq!(
            decoded(sb::CUSTOM_CLICK_ACTION, &bare),
            PlayerInput::CustomClick {
                id: "shop:buy".to_owned(),
                data: None,
            }
        );
    }

    #[test]
    fn difficulty_packets_become_a_change_and_a_lock() {
        assert_eq!(
            decoded(sb::CHANGE_DIFFICULTY, &[3]),
            PlayerInput::ChangeDifficulty(Difficulty::Hard)
        );
        assert_eq!(
            decoded(sb::LOCK_DIFFICULTY, &[1]),
            PlayerInput::LockDifficulty(true)
        );
    }

    #[test]
    fn tag_queries_become_inputs() {
        let mut body = vec![5];
        Position { x: 1, y: 64, z: 2 }.encode(Protocol::V26_3, &mut body);
        assert_eq!(
            decoded(sb::BLOCK_ENTITY_TAG_QUERY, &body),
            PlayerInput::BlockTagQuery {
                transaction: 5,
                pos: BlockPos::new(1, 64, 2),
            }
        );
        assert_eq!(
            decoded(sb::ENTITY_TAG_QUERY, &[5, 9]),
            PlayerInput::EntityTagQuery {
                transaction: 5,
                entity: EntityId(9),
            }
        );
    }

    #[test]
    fn teleporting_to_an_entity_carries_its_uuid() {
        assert_eq!(
            decoded(sb::TELEPORT_TO_ENTITY, &9u128.to_be_bytes()),
            PlayerInput::TeleportToEntity(uuid::Uuid::from_u128(9))
        );
    }

    #[test]
    fn game_rule_entries_keep_their_key_and_text_value() {
        let mut body = vec![1];
        for text in ["minecraft:keep_inventory", "true"] {
            text.to_owned().encode(Protocol::V26_3, &mut body);
        }
        assert_eq!(
            decoded(sb::SET_GAME_RULE, &body),
            PlayerInput::SetGameRules(vec![(
                "minecraft:keep_inventory".to_owned(),
                "true".to_owned()
            )])
        );
    }

    #[test]
    fn a_chat_session_update_carries_its_key_material() {
        let mut body = 5u128.to_be_bytes().to_vec();
        body.extend_from_slice(&1_700_000_000_000i64.to_be_bytes());
        body.extend_from_slice(&[3, 1, 2, 3, 2, 9, 8]);
        assert_eq!(
            decoded(sb::CHAT_SESSION_UPDATE, &body),
            PlayerInput::ChatSession(ChatSessionKey {
                session: uuid::Uuid::from_u128(5),
                expires_at_ms: 1_700_000_000_000,
                public_key: vec![1, 2, 3],
                key_signature: vec![9, 8],
            })
        );
    }

    #[test]
    fn the_brand_payload_becomes_the_client_brand_and_other_channels_become_custom_payloads() {
        let mut body = Vec::new();
        "minecraft:brand"
            .to_owned()
            .encode(Protocol::V26_3, &mut body);
        "vanilla".to_owned().encode(Protocol::V26_3, &mut body);
        assert_eq!(
            decoded(sb::CUSTOM_PAYLOAD, &body),
            PlayerInput::ClientBrand("vanilla".to_owned())
        );
        let mut other = Vec::new();
        "shop:buy".to_owned().encode(Protocol::V26_3, &mut other);
        other.push(1);
        assert_eq!(
            decoded(sb::CUSTOM_PAYLOAD, &other),
            PlayerInput::CustomPayload {
                channel: "shop:buy".to_owned(),
                data: vec![1],
            }
        );
    }

    #[test]
    fn a_configuration_custom_payload_of_another_channel_becomes_a_custom_payload_input() {
        use rspigot_protocol::common::{Identifier, ServerboundCustomPayload};
        let packet = ServerboundConfiguration::CustomPayload(ServerboundCustomPayload {
            channel: Identifier::parse("mg:lobby").unwrap(),
            data: vec![7, 8],
        });
        assert_eq!(
            configuration_input(packet),
            Some(PlayerInput::CustomPayload {
                channel: "mg:lobby".to_owned(),
                data: vec![7, 8],
            })
        );
    }

    #[test]
    fn picking_from_a_block_or_an_entity_keeps_the_target_and_the_data_flag() {
        let mut body = Vec::new();
        Position { x: 1, y: 64, z: 2 }.encode(Protocol::V26_3, &mut body);
        body.push(1);
        assert_eq!(
            decoded(sb::PICK_ITEM_FROM_BLOCK, &body),
            PlayerInput::PickBlock {
                pos: BlockPos::new(1, 64, 2),
                include_data: true,
            }
        );
        assert_eq!(
            decoded(sb::PICK_ITEM_FROM_ENTITY, &[9, 0]),
            PlayerInput::PickEntity {
                entity: EntityId(9),
                include_data: false,
            }
        );
    }

    #[test]
    fn container_close_golden_bytes_become_a_close() {
        assert_eq!(
            decoded(sb::CONTAINER_CLOSE, &[0]),
            PlayerInput::ContainerClose(0)
        );
    }

    fn item_count() -> i32 {
        rspigot_data::registries::static_entries("minecraft:item")
            .unwrap()
            .len() as i32
    }

    #[test]
    fn an_item_id_past_the_registry_decodes_to_no_stack() {
        assert_eq!(item_stack(ids(), &WireStack::new(item_count(), 1)), None);
    }

    fn hashed_item(item: i32) -> i32 {
        let stack = HashedStack(Some(rspigot_protocol::play::slot::HashedItem {
            item,
            count: 1,
            added: Vec::new(),
            removed: Vec::new(),
        }));
        hashed(ids(), &stack).0.unwrap().item
    }

    #[test]
    fn an_unknown_hashed_item_gets_the_unknown_id() {
        assert_eq!(hashed_item(item_count()), UNKNOWN_ID);
        assert_eq!(hashed_item(1), 1);
    }

    #[test]
    fn an_unknown_beacon_effect_stays_invalid() {
        assert_eq!(beacon_effect(ids(), Some(9999)), Some(UNKNOWN_ID));
        assert_eq!(beacon_effect(ids(), None), None);
        assert_eq!(beacon_effect(ids(), Some(0)), Some(0));
    }
    fn old() -> Ids {
        Ids::of(Protocol::V26_2)
    }

    #[test]
    fn mv_34_a_26_2_swing_becomes_a_swing_of_its_hand() {
        assert_eq!(
            decoded_as(Protocol::V26_2, sb::SWING, &[0]),
            PlayerInput::Swing(Hand::Main)
        );
        assert_eq!(
            decoded_as(Protocol::V26_2, sb::SWING, &[1]),
            PlayerInput::Swing(Hand::Off)
        );
    }

    #[test]
    fn mv_2_a_26_2_client_has_no_punch() {
        assert_eq!(sb::PUNCH.id(Protocol::V26_2), None);
    }

    #[test]
    fn mv_2_the_older_forms_of_sign_update_teleport_and_dig_are_read() {
        let mut sign = Vec::new();
        Position { x: 1, y: 64, z: 2 }.encode(Protocol::V26_2, &mut sign);
        sign.push(1);
        for line in ["a", "", "c", "d"] {
            line.to_owned().encode(Protocol::V26_2, &mut sign);
        }
        assert_eq!(
            decoded_as(Protocol::V26_2, sb::SIGN_UPDATE, &sign),
            PlayerInput::SignUpdate {
                pos: BlockPos::new(1, 64, 2),
                front: true,
                lines: ["a", "", "c", "d"].map(str::to_owned).to_vec(),
            }
        );
        assert_eq!(
            decoded_as(Protocol::V26_2, sb::ACCEPT_TELEPORTATION, &[5]),
            PlayerInput::TeleportConfirm(5)
        );
        let mut dig = vec![1];
        Position { x: 1, y: 2, z: 3 }.encode(Protocol::V26_2, &mut dig);
        dig.extend_from_slice(&[0, 5]);
        assert_eq!(
            decoded_as(Protocol::V26_2, sb::PLAYER_ACTION, &dig),
            PlayerInput::Dig {
                action: DigAction::Cancel,
                pos: BlockPos::new(1, 2, 3),
                face: Direction::Down,
                sequence: 5,
            }
        );
    }

    fn reference_item(name: &str) -> ItemId {
        let id = crate::registry::reference_index(StaticRegistry::Item, name).unwrap();
        ItemId(u16::try_from(id).unwrap())
    }

    fn server_stack(name: &str, snbt: &str) -> ItemStack {
        ItemStack {
            item: reference_item(name),
            count: NonZeroU8::new(2).unwrap(),
            components: rspigot_nbt::parse_tag(snbt)
                .unwrap()
                .as_compound()
                .unwrap()
                .clone(),
        }
    }

    fn echoed(slot: i16, client_item: i32, patch: &DataComponentPatch) -> PlayerInput {
        let mut body = slot.to_be_bytes().to_vec();
        var(2, &mut body);
        var(client_item, &mut body);
        var(i32::try_from(patch.added.len()).unwrap(), &mut body);
        var(i32::try_from(patch.removed.len()).unwrap(), &mut body);
        for value in &patch.added {
            var(value.type_id, &mut body);
            var(i32::try_from(value.data.len()).unwrap(), &mut body);
            body.extend_from_slice(&value.data);
        }
        for type_id in &patch.removed {
            var(*type_id, &mut body);
        }
        decoded_as(Protocol::V26_2, sb::SET_CREATIVE_MODE_SLOT, &body)
    }

    fn moved(stack: &ItemStack) -> ItemStack {
        let wire = crate::encode::stack(old(), &Some(stack.clone()));
        assert_eq!(wire.count, i32::from(stack.count.get()));
        let PlayerInput::CreativeSlot {
            slot: 37,
            stack: Some(kept),
        } = echoed(37, wire.item, &wire.components)
        else {
            panic!("the slot was not kept");
        };
        kept
    }

    #[test]
    fn mv_37_a_moved_substitute_stays_the_reference_item() {
        for (name, snbt) in [
            ("minecraft:poplar_button", "{}"),
            (
                "minecraft:poplar_button",
                r#"{"minecraft:custom_data":{a:1},"minecraft:waxed":{}}"#,
            ),
            (
                "minecraft:decorated_pot",
                r#"{"minecraft:pot_decorations":{back:{id:"minecraft:poplar_button",count:1}}}"#,
            ),
            (
                "minecraft:bundle",
                r#"{"minecraft:bundle_contents":[{id:"minecraft:poplar_button",count:1}]}"#,
            ),
            (
                "minecraft:stone",
                r#"{"minecraft:interact_animation":{type:"stab",duration:3},"!minecraft:waxed":{}}"#,
            ),
        ] {
            let stack = server_stack(name, snbt);
            let kept = moved(&stack);
            assert_eq!(kept.item, stack.item, "{name} {snbt}");
            assert_eq!(kept.count, stack.count, "{name} {snbt}");
            let same = |components: &rspigot_nbt::Compound| {
                crate::components::encode_components(ids(), components)
            };
            assert_eq!(
                same(&kept.components),
                same(&stack.components),
                "{name} {snbt}"
            );
        }
    }

    #[test]
    fn mv_37_an_item_the_client_sees_as_it_is_carries_no_marker() {
        let stack = server_stack("minecraft:stone", r#"{"minecraft:damage":1}"#);
        let patch = crate::components::encode_item_components(
            old(),
            i32::from(stack.item.0),
            &stack.components,
        );
        assert_eq!(patch.added.len(), 1);
    }

    #[test]
    fn mv_37_a_marker_on_another_item_is_dropped_and_not_applied() {
        let stack = server_stack("minecraft:poplar_button", "{}");
        let patch = crate::components::encode_item_components(
            old(),
            i32::from(stack.item.0),
            &stack.components,
        );
        let stone = i32::from(reference_item("minecraft:stone").0);
        let client = old().to_client(StaticRegistry::Item, stone).unwrap();
        let PlayerInput::CreativeSlot {
            stack: Some(kept), ..
        } = echoed(36, client, &patch)
        else {
            panic!("the slot was not kept");
        };
        assert_eq!(kept.item, reference_item("minecraft:stone"));
        assert!(kept.components.is_empty());
    }

    #[test]
    fn mv_3_a_775_spectate_entity_is_a_spectator_action() {
        use rspigot_protocol::ids::play::serverbound as sb;
        assert_eq!(
            decoded_as(Protocol::V26_1, sb::SPECTATE_ENTITY, &[5]),
            PlayerInput::SpectatorAction(Some(EntityId(5)))
        );
    }
}
