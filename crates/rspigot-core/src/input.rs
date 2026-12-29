use std::num::NonZeroU8;

use rspigot_domain::bed;
use rspigot_domain::item::ItemStack;
use rspigot_domain::placement;
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::{BlockPos, BlockStateId, ItemId, Rotation, Vec3};

use rspigot_blocks::{
    BlockKind, Face, PlaceContext, SCAFFOLDING_MAX_DISTANCE, StateFlags, UseContext,
};

use crate::block_tools::ToolUse;
use crate::campfire;
use crate::chests;
use crate::crops;
use crate::doors::is_door_state;
use crate::events::{
    ChatMessage, ClientEvent, DigAction, Direction, EquipmentSlot, Hand, LastSeenUpdate,
    MovementAction, PlayerInput,
};
use crate::loot::LootContext;
use crate::player::Player;
use crate::plugins::EventKind;
use crate::plugins::events::PlayerRespawnReason;
use crate::plugins::steps::{AbortStep, BuildStep, ClickStep, FinishStep, UseItem, UseOnStep};
use crate::plugins::{Continuation, Held, PluginTyping, SuggestStep};
use crate::ports::ClientLink;
use crate::redstone::is_opener;
use crate::server::{Audience, Server};

const CAMPFIRE_DOUSE_EVENT: i32 = 1009;
const OFFHAND_SLOT: usize = 45;
const BLOCK_REACH_BUFFER: f64 = 1.0;

const NOTE_BLOCK_TOP_INSTRUMENTS: &str = "minecraft:noteblock_top_instruments";

fn is_note_block_top_instrument(item: ItemId) -> bool {
    rspigot_data::tags::tag("minecraft:item", NOTE_BLOCK_TOP_INSTRUMENTS)
        .is_some_and(|items| items.binary_search(&u32::from(item.0)).is_ok())
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn handle_input(&mut self, id: PlayerId, input: PlayerInput) {
        let tick = self.tick;
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if resets_last_action(&input, player) {
            player.last_action = tick;
        }
        if self.extras.paused(id, &input) {
            return;
        }
        if player.vitals.dying && acts(&input) {
            self.refuse_while_dying(id, &input);
            return;
        }
        match input {
            PlayerInput::Move {
                position,
                rotation,
                on_ground,
            } => self.handle_move(id, position, rotation, on_ground),
            PlayerInput::MoveVehicle {
                position,
                rotation,
                on_ground,
            } => self.move_vehicle(id, position, rotation, on_ground),
            PlayerInput::PaddleBoat { left, right } => self.paddle_boat(id, left, right),
            PlayerInput::TeleportConfirm(teleport) => {
                if let Some(player) = self.players.get_mut(&id)
                    && player.pending_teleport == Some(teleport)
                {
                    player.pending_teleport = None;
                }
            }
            PlayerInput::Chat(message) => self.handle_chat_message(
                id,
                ChatMessage {
                    content: message,
                    timestamp_ms: 0,
                    salt: 0,
                    signature: None,
                    last_seen: LastSeenUpdate::default(),
                },
            ),
            PlayerInput::ChatMessage(message) => self.handle_chat_message(id, *message),
            PlayerInput::ChatAck(offset) => self.handle_chat_ack(id, offset),
            PlayerInput::Command(command) => self.handle_unsigned_command(id, &command),
            PlayerInput::SignedCommand(signed) => self.handle_signed_command(id, signed),
            PlayerInput::Dig {
                action,
                pos,
                face,
                sequence,
            } => self.handle_dig(id, action, pos, face, sequence),
            PlayerInput::UseItemOn {
                hand,
                pos,
                face,
                cursor,
                sequence,
                ..
            } => self.handle_use_item_on(id, hand, pos, face, cursor, sequence),
            PlayerInput::UseItem {
                hand,
                sequence,
                rotation,
            } => {
                if self.held_on_cooldown(id, hand) {
                    self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                } else {
                    self.use_item(id, hand, sequence, rotation);
                }
            }
            PlayerInput::HeldSlot(slot) => {
                if slot < 9 {
                    self.select_slot(id, slot);
                }
            }
            PlayerInput::CreativeSlot { slot, stack } => self.handle_creative_slot(id, slot, stack),
            PlayerInput::CreativeSlotRefused { slot } => {
                self.resend_refused_creative_slot(id, slot);
            }
            PlayerInput::Swing(hand) => self.punch(id, hand),
            PlayerInput::Movement(action) => match action {
                MovementAction::StartSprinting => self.toggle_sprint(id, true),
                MovementAction::StopSprinting => self.toggle_sprint(id, false),
                MovementAction::StartRidingJump(power) => self.start_riding_jump(id, power),
                MovementAction::OpenVehicleInventory => self.open_vehicle_inventory(id),
                MovementAction::LeaveBed => self.stop_sleep_in_bed(id, false, true),
                MovementAction::StartFallFlying => self.start_fall_flying(id),
                _ => {}
            },
            PlayerInput::Input(state) => self.press(id, state),
            PlayerInput::Settings(settings) => self.change_settings(id, settings),
            PlayerInput::ChunkBatchReceived { chunks_per_tick } => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.streamer.on_batch_received(chunks_per_tick);
                }
            }
            PlayerInput::Loaded => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.loaded = true;
                    player.vitals.load_timeout = 0;
                }
            }
            PlayerInput::Abilities { flying } => self.toggle_flight(id, flying),
            PlayerInput::ChangeGameMode(mode) => {
                if self
                    .players
                    .get(&id)
                    .is_some_and(|p| p.permission_level() >= 2)
                {
                    self.change_game_mode(id, mode, Vec::new());
                }
            }
            PlayerInput::PickBlock { pos, include_data } => {
                self.handle_pick_block(id, pos, include_data)
            }
            PlayerInput::PickEntity {
                entity,
                include_data,
            } => self.handle_pick_entity(id, entity, include_data),
            PlayerInput::CommandSuggestion { id: request, text } => {
                self.handle_suggestion(id, request, &text)
            }
            PlayerInput::Respawn => {
                if self.players.get(&id).is_some_and(|player| player.won_game) {
                    let key = self.world.dimension.key.clone();
                    self.portal_queue
                        .push((key, crate::end_portal::Traveler::Credits(id)));
                } else {
                    self.respawn(id, PlayerRespawnReason::Death);
                }
            }
            PlayerInput::ClientTickEnd => {
                if let Some(player) = self.players.get_mut(&id) {
                    if !player.moved_this_tick {
                        player.known_movement = Vec3::ZERO;
                    }
                    player.moved_this_tick = false;
                }
            }
            PlayerInput::Attack(target) => self.handle_attack(id, target),
            PlayerInput::Interact {
                target,
                hand,
                sneaking,
                location,
            } => self.handle_interact(id, target, hand, sneaking, location),
            PlayerInput::ContainerClick(click) => self.handle_container_click(id, click),
            PlayerInput::ContainerClose(window) => self.handle_container_close(id, window),
            PlayerInput::ContainerButtonClick { window, button } => {
                self.press_button(id, window, button);
            }
            PlayerInput::ContainerSlotState {
                window,
                slot,
                enabled,
            } => self.set_crafter_slot_state(id, window, slot, enabled),
            PlayerInput::SetBeacon { primary, secondary } => {
                self.handle_set_beacon(id, primary, secondary);
            }
            PlayerInput::RequestStats => self.send_stats(id),
            PlayerInput::PlaceRecipe {
                window,
                display_id,
                max,
            } => self.handle_place_recipe(id, window, display_id, max),
            PlayerInput::RecipeSeen(display_id) => self.mark_recipe_seen(id, display_id),
            PlayerInput::AdvancementTab(tab) => self.select_advancement_tab(id, tab.as_deref()),
            PlayerInput::SelectTrade(index) => self.select_trade(id, index),
            PlayerInput::BundleItemSelected { slot, index } => {
                self.select_bundle_item(id, slot, index);
            }
            PlayerInput::RenameItem(name) => self.rename_item(id, &name),
            PlayerInput::RecipeBookSettings {
                kind,
                open,
                filtering,
            } => self.change_recipe_book_settings(id, kind, open, filtering),
            PlayerInput::EditBook { slot, pages, title } => {
                self.handle_edit_book(id, slot, pages, title);
            }
            PlayerInput::SignUpdate { pos, front, lines } => {
                self.handle_sign_update(id, pos, front, lines);
            }
            PlayerInput::SetCommandBlock {
                pos,
                command,
                mode,
                track_output,
                conditional,
                automatic,
            } => self.handle_set_command_block(
                id,
                &crate::command_block::BlockEdit {
                    pos,
                    command,
                    mode,
                    track_output,
                    conditional,
                    automatic,
                },
            ),
            PlayerInput::SetCommandMinecart {
                entity,
                command,
                track_output,
            } => self.handle_set_command_minecart(id, entity, command, track_output),
            PlayerInput::ResourcePack { id: pack, status } => {
                self.enforce_required_pack(id, pack, status);
                self.hear_resource_pack(id, pack, status);
            }
            PlayerInput::CookieResponse { key, payload } => {
                self.handle_cookie_response(id, key, payload)
            }
            PlayerInput::Reconfigured => self.finish_reconfiguration(id),
            PlayerInput::CustomClick { id: click, data } => {
                self.hear_custom_click(id, click, data);
            }
            PlayerInput::ChangeDifficulty(difficulty) => {
                self.handle_change_difficulty(id, difficulty)
            }
            PlayerInput::LockDifficulty(locked) => self.handle_lock_difficulty(id, locked),
            PlayerInput::ChatSession(key) => self.handle_chat_session(id, key),
            PlayerInput::ClientBrand(brand) => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.client_brand = Some(brand);
                }
            }
            PlayerInput::CustomPayload { channel, data } => {
                self.hear_custom_payload(id, channel, data);
            }
            PlayerInput::SetGameRules(entries) => self.handle_set_game_rules(id, entries),
            PlayerInput::RequestGameRuleValues => self.send_game_rule_values(id),
            PlayerInput::SetJigsawBlock(edit) => self.handle_set_jigsaw_block(id, &edit),
            PlayerInput::JigsawGenerate { pos, levels, .. } => {
                self.handle_jigsaw_generate(id, pos, levels);
            }
            PlayerInput::SetStructureBlock(edit) => self.handle_set_structure_block(id, &edit),
            PlayerInput::TeleportToEntity(target) => self.handle_teleport_to_entity(id, target),
            PlayerInput::SpectatorAction(target) => self.handle_spectator_action(id, target),
            PlayerInput::BlockTagQuery { transaction, pos } => {
                self.handle_block_tag_query(id, transaction, pos);
            }
            PlayerInput::EntityTagQuery {
                transaction,
                entity,
            } => self.handle_entity_tag_query(id, transaction, entity),
            PlayerInput::Latency(millis) => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.latency = player.latency.wrapping_mul(3).wrapping_add(millis) / 4;
                }
            }
        }
    }

    fn refuse_while_dying(&mut self, id: PlayerId, input: &PlayerInput) {
        match input {
            PlayerInput::Dig { pos, sequence, .. }
            | PlayerInput::UseItemOn { pos, sequence, .. } => {
                self.refuse_block(id, *pos, *sequence);
            }
            PlayerInput::UseItem { sequence, .. } => {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(*sequence));
            }
            PlayerInput::ContainerClick(_) | PlayerInput::CreativeSlot { .. } => {
                self.send_inventory(id);
            }
            _ => {}
        }
    }

    fn handle_move(
        &mut self,
        id: PlayerId,
        position: Option<Vec3>,
        rotation: Option<Rotation>,
        on_ground: bool,
    ) {
        let reference = self.decisions.reference(id);
        let riding = self
            .players
            .get(&id)
            .is_some_and(|player| self.entities.rides.is_passenger(player.entity_id));
        let position = if riding { None } else { position };
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.pending_teleport.is_some() || player.vitals.is_dead() || player.sleeping.is_some()
        {
            return;
        }
        let from = reference.unwrap_or(player.position);
        let moved = position.is_some_and(|target| target != from);
        let packets = self.count_move_packet(id, moved);
        if let Some(target) = position
            && !self.validate_move(id, from, target, packets)
        {
            return;
        }
        let walks_listened = self.listened(EventKind::PlayerMove);
        let turns_listened = self.listened(EventKind::PlayerRotate);
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let marks = self.decisions.marks(
            id,
            player.teleport_counter,
            &player.dim,
            from,
            player.rotation,
        );
        let walked = position.filter(|to| marks.moved_far(*to));
        let turned = rotation.filter(|to| marks.turned_far(*to));
        let walked_from = marks.moved;
        let turned_from = marks.turned;
        if let Some(to) = walked {
            marks.moved = to;
        }
        if let Some(to) = turned {
            marks.turned = to;
        }
        let walked = walked.filter(|_| walks_listened);
        let turned = turned.filter(|_| turns_listened);
        match (walked, turned) {
            (Some(to), None) => self.decide_move(id, walked_from, to, rotation, on_ground),
            (Some(to), Some(turn)) => {
                self.decide_move(id, walked_from, to, rotation, on_ground);
                self.decide_rotate(id, to, (turned_from, turn), None, on_ground);
            }
            (None, Some(turn)) => {
                self.decide_rotate(id, from, (turned_from, turn), position, on_ground);
            }
            (None, None) => self.hold_or_apply(
                id,
                Held {
                    position,
                    rotation,
                    on_ground,
                },
            ),
        }
    }

    pub(crate) fn apply_move(
        &mut self,
        id: PlayerId,
        position: Option<Vec3>,
        rotation: Option<Rotation>,
        on_ground: bool,
    ) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let from = player.position;
        let previous = player.known_movement;
        if let Some(target) = position {
            player.known_movement = target - from;
            player.moved_this_tick = true;
            player.position = target;
        }
        if let Some(rotation) = rotation {
            player.rotation = Rotation::new(
                rotation.yaw.rem_euclid(360.0),
                rotation.pitch.clamp(-90.0, 90.0),
            );
        }
        player.on_ground = on_ground;
        let chunk = player.position.chunk();
        if chunk != player.streamer.center() {
            player
                .streamer
                .move_to(chunk, &mut self.world.chunks, &self.workers, &player.link);
        }
        let entity = player.entity_id;
        let to = player.position;
        let yaw = player.rotation.yaw;
        if on_ground {
            let carried = self
                .players
                .get(&id)
                .map_or(0.0, |p| p.vitals.fall_distance);
            let landed = carried + (from.y - to.y).max(0.0);
            if landed > 0.0 {
                self.trample_farmland(id, landed);
            }
        }
        self.check_fall(id, to.y - from.y, on_ground);
        if position.is_some() {
            self.fly_into_wall(id, from, previous, to - from);
            self.note_floating(id, from, to, on_ground);
            self.count_movement(id, from, to);
            self.player_step(id, from, to, on_ground);
        }
        if position.is_some() || rotation.is_some() {
            self.push(
                Audience::Trackers(entity),
                ClientEvent::EntityMoved {
                    entity,
                    from,
                    to,
                    rotation: rotation.map(|_| Rotation::new(yaw, to_pitch(rotation))),
                    on_ground,
                },
            );
        }
        if rotation.is_some() {
            self.push(
                Audience::Trackers(entity),
                ClientEvent::EntityHeadRotation { entity, yaw },
            );
        }
        self.refresh_player_view(id);
    }

    pub(crate) fn within_reach(&self, id: PlayerId, pos: BlockPos) -> bool {
        self.players.get(&id).is_some_and(|p| {
            let reach = crate::health::block_interaction_range(p) + BLOCK_REACH_BUFFER;
            let cube = rspigot_domain::entity::Aabb::new(
                f64::from(pos.x),
                f64::from(pos.y),
                f64::from(pos.z),
                f64::from(pos.x) + 1.0,
                f64::from(pos.y) + 1.0,
                f64::from(pos.z) + 1.0,
            );
            crate::interact::box_distance_squared(&cube, p.eye_position()) < reach * reach
        })
    }

    pub(crate) fn is_protected(&self, id: PlayerId, pos: BlockPos) -> bool {
        let radius = self.config.spawn_protection as i32;
        if radius == 0
            || self.players.get(&id).is_some_and(|p| p.operator)
            || self.players.len() <= 1 && self.admin.operators.is_empty()
        {
            return false;
        }
        let spawn = self.world.spawn.block();
        (pos.x - spawn.x).abs() <= radius && (pos.z - spawn.z).abs() <= radius
    }

    pub(crate) fn refuse_block(&mut self, id: PlayerId, pos: BlockPos, sequence: i32) {
        if let Some(state) = self.world.chunks.block(pos) {
            self.push(Audience::One(id), ClientEvent::BlockUpdate { pos, state });
        }
        self.ack_block(id, sequence);
    }

    fn handle_dig(
        &mut self,
        id: PlayerId,
        action: DigAction,
        pos: BlockPos,
        face: Direction,
        sequence: i32,
    ) {
        if !self.players.contains_key(&id) {
            return;
        }
        match action {
            DigAction::Start => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.motion.destroy_direction = Some(face);
                }
                self.redstone_ore_interact(pos, None);
                self.dragon_egg_teleport(pos);
                self.start_digging(id, pos, face, sequence);
            }
            DigAction::ChangeDestroyDirection => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.motion.destroy_direction = Some(face);
                }
            }
            DigAction::Finish => self.fire_deferred(
                id,
                Continuation::Finish(FinishStep {
                    player: id,
                    pos,
                    sequence,
                }),
            ),
            DigAction::Cancel => self.fire_deferred(
                id,
                Continuation::Abort(AbortStep {
                    player: id,
                    pos,
                    sequence,
                }),
            ),
            DigAction::SwapHands => self.swap_hands(id),
            DigAction::DropItem => self.handle_drop_action(id, false),
            DigAction::DropStack => self.handle_drop_action(id, true),
            DigAction::ReleaseUseItem => self.release_use_item(id),
            DigAction::CancelUseItem => self.stop_using_now(id),
            DigAction::Stab => {
                if !self.spear_stab(id) {
                    self.send_inventory(id);
                }
            }
        }
    }

    pub(crate) fn break_block_naturally(&mut self, pos: BlockPos) -> bool {
        let Some(state) = self.world.chunks.block(pos).filter(|state| !state.is_air()) else {
            return false;
        };
        let entity_data = self.block_entity_data(pos);
        self.pop_block_loot(
            pos,
            &LootContext::block(state, None, None).with_block_entity(entity_data.as_ref()),
        );
        self.spawn_after_break(pos, state, None);
        self.set_block(pos, BlockStateId::AIR)
    }

    fn pop_block_loot(&mut self, pos: BlockPos, context: &LootContext<'_>) {
        if !self.config.rules.block_drops {
            return;
        }
        for stack in self.block_drops_in_world(context) {
            self.spawn_item(pos, stack);
        }
    }

    pub(crate) fn set_block(&mut self, pos: BlockPos, state: BlockStateId) -> bool {
        let before = self.world.chunks.block(pos);
        let state = campfire::doused(state);
        if before.is_some_and(|old| campfire::is_lit(old) && campfire::is_waterlogged(state)) {
            self.level_event(CAMPFIRE_DOUSE_EVENT, pos, 0);
        }
        let holder = before.filter(|old| !old.is_air());
        let mut lost = holder
            .map(|old| self.contents_lost_by(pos, old, state))
            .unwrap_or_default();
        if let Some(old) = holder {
            lost.extend(self.shelf_items_lost_by(pos, old, state));
            lost.extend(self.bookshelf_items_lost_by(pos, old, state));
            lost.extend(self.pot_items_lost_by(pos, old, state));
        }
        let book = holder.and_then(|old| self.lectern_book_lost_by(pos, old, state));
        let jukebox = holder
            .filter(|old| old.kind() == Some(BlockKind::Jukebox) && old.kind() != state.kind());
        let record = jukebox.and_then(|_| self.jukebox_record(pos));
        let owed = match holder {
            Some(old) => self.furnace_experience_lost_by(pos, old, state),
            None => Vec::new(),
        };
        match self.world.chunks.set_block(pos, state) {
            Some(old) if old != state => {
                self.drop_contents(pos, lost);
                if let Some(old_jukebox) = jukebox {
                    self.jukebox_removed(pos, old_jukebox, record);
                }
                self.pop_furnace_experience(pos, owed);
                if let Some((at, book)) = book {
                    self.pop_book(at, book);
                }
                self.mob_paths_block_changed(pos, old, state);
                self.on_place(pos);
                self.ask_physics(pos, state);
                if !self.falls.redstone.unsent {
                    self.push(
                        Audience::ChunkViewers(pos.chunk()),
                        ClientEvent::BlockUpdate { pos, state },
                    );
                }
                self.fix_chest_pairs(pos, old, state);
                if !state.is_air() {
                    self.ensure_container_entity(pos, state);
                    self.ensure_sculk_entity(pos, state);
                    self.ensure_statue_entity(pos, state);
                    self.ensure_portal_entity(pos, state);
                    self.ensure_gateway_entity(pos, state);
                    self.ensure_beehive_entity(pos, state);
                    self.ensure_jukebox_entity(pos, state);
                    self.ensure_conduit_entity(pos, state);
                    self.ensure_potent_sulfur_entity(pos, state);
                    self.ensure_shelf_entity(pos, state);
                    self.ensure_command_block_entity(pos, state);
                    self.ensure_spawner_entity(pos, state);
                    self.ensure_creaking_heart_entity(pos, state);
                    self.ensure_trial_spawner_entity(pos, state);
                    self.ensure_vault_entity(pos, state);
                }
                if state.kind() == Some(BlockKind::Fire) {
                    self.hive_fire_placed(pos);
                    if old.kind() != Some(BlockKind::Fire) {
                        self.try_light_portal(pos);
                    }
                }
                self.try_spawn_copper_golem(pos, old, state);
                self.rail_placed(pos, old, state);
                self.redstone_block_changed(pos, old, state);
                self.snowy_changed(pos, old, state);
                true
            }
            _ => false,
        }
    }

    fn handle_use_item_on(
        &mut self,
        id: PlayerId,
        hand: Hand,
        pos: BlockPos,
        face: Direction,
        cursor: Vec3,
        sequence: i32,
    ) {
        self.click_block(ClickStep {
            player: id,
            hand,
            pos,
            face,
            cursor,
            sequence,
        });
    }

    pub(crate) fn use_item_on_now(&mut self, step: &UseOnStep, block_ok: bool, item_ok: bool) {
        let (id, hand, slot, pos, face, cursor, sequence) = (
            step.player,
            step.hand,
            step.slot,
            step.pos,
            step.face,
            step.cursor,
            step.sequence,
        );
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let sneaking = player.sneaking;
        let game_mode = player.game_mode;
        let rotation = player.rotation;
        let stack = player.inventory.get(slot).cloned();
        let clicked = step.clicked;
        if block_ok {
            let head_on_note = face == Direction::Up
                && clicked.kind() == Some(BlockKind::NoteBlock)
                && stack
                    .as_ref()
                    .is_some_and(|held| is_note_block_top_instrument(held.item));
            if !sneaking
                && !head_on_note
                && (self.use_block(id, pos, clicked, sneaking)
                    || self.use_redstone(id, pos, clicked))
            {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            let holding = stack.is_some()
                || self
                    .players
                    .get(&id)
                    .is_some_and(|player| player.inventory.get(OFFHAND_SLOT).is_some());
            if !(sneaking && holding)
                && self.snuff_candle(id, stack.as_ref(), pos, clicked, cursor.y, sequence)
            {
                return;
            }
            if !(sneaking && holding) && self.use_command_block(id, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_sign_applicator(id, hand, pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_sign(id, pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_shelf(step) {
                return;
            }
            if self.use_fence_lead(step) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_chiseled_bookshelf(step) {
                return;
            }
            if !(sneaking && holding) && self.use_decorated_pot(step) {
                return;
            }
            if !(sneaking && holding) && self.place_book_on_lectern(id, slot, pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding)
                && self.place_food_on_campfire(id, hand, slot, pos, clicked, sequence)
            {
                return;
            }
            if !(sneaking && holding) && self.open_block_menu(id, pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding)
                && self.use_composter(id, hand, stack.as_ref(), pos, clicked, sequence)
            {
                return;
            }
            if !(sneaking && holding)
                && self.use_berries(id, stack.as_ref(), pos, clicked, sequence)
            {
                return;
            }
            if !(sneaking && holding)
                && self.use_beehive(id, hand, stack.as_ref(), pos, clicked, sequence)
            {
                return;
            }
            if !(sneaking && holding)
                && self.use_jukebox(id, hand, stack.as_ref(), pos, clicked, sequence)
            {
                self.item_used_on_block(id, stack.as_ref(), pos);
                return;
            }
            if !(sneaking && holding)
                && self.use_cauldron(id, hand, stack.as_ref(), pos, clicked, sequence)
            {
                return;
            }
            if !(sneaking && holding)
                && (self.use_cake(id, hand, stack.as_ref(), pos, clicked, sequence)
                    || self.use_flower_pot(id, hand, stack.as_ref(), pos, clicked, sequence))
            {
                return;
            }
            if !(sneaking && holding) && self.use_bed(id, pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding)
                && self.use_respawn_anchor(id, hand, stack.as_ref(), pos, clicked)
            {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_redstone_ore(stack.as_ref(), pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_light_block(id, stack.as_ref(), pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_dragon_egg(pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding)
                && self.use_pumpkin_shears(id, hand, stack.as_ref(), pos, clicked, face)
            {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !sneaking && self.use_bell(id, pos, clicked, block_face(face), cursor.y) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_tnt(id, hand, stack.as_ref(), pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding) && self.use_vault(id, hand, stack.as_ref(), pos, clicked) {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
            if !(sneaking && holding)
                && self.use_golem_statue(id, hand, stack.as_ref(), pos, clicked)
            {
                self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
                return;
            }
        } else {
            self.resync_denied_block(id, pos, face, clicked, stack.as_ref());
        }
        if item_ok && self.use_brush(id, hand) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if !item_ok {
            self.refuse_click(id, pos, face, sequence);
            return;
        }
        let usage = ToolUse {
            hand,
            pos,
            face,
            clicked,
            sneaking,
            game_mode,
        };
        if stack.is_some()
            && (self.use_honeycomb_on_block(id, hand, pos, clicked)
                || self.use_water_bottle_on_dirt(id, hand, pos, clicked)
                || self.use_shears_on_plant(id, hand, pos, clicked))
        {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if let Some(held) = &stack
            && (self.use_fire_starter(id, hand, held, pos, face, sequence)
                || self.douse_with_shovel(id, held, &usage, sequence))
        {
            return;
        }
        if let Some(held) = &stack
            && self.use_tool_on_block(id, held, &usage, slot, sequence)
        {
            return;
        }
        if let Some(held) = &stack
            && crops::is_bone_meal(held.item)
            && !matches!(game_mode, GameMode::Adventure | GameMode::Spectator)
            && self.within_reach(id, pos)
            && !self.is_protected(id, pos)
            && self.use_plant_bone_meal(id, hand, pos, sequence)
        {
            return;
        }
        if let Some(held) = &stack
            && crops::is_bone_meal(held.item)
            && !matches!(game_mode, GameMode::Adventure | GameMode::Spectator)
            && self.within_reach(id, pos)
            && !self.is_protected(id, pos)
            && self.use_bone_meal(id, hand, pos, sequence)
        {
            return;
        }
        if self.use_ender_eye(id, hand, slot, pos, clicked) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if self.use_end_crystal(id, slot, pos, face, clicked) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if self.use_cushion_item(id, slot, pos, face, cursor, clicked) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if self.use_hanging_item(id, slot, pos, face) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if self.use_firework_on(id, hand, pos, face, cursor) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if self.use_map_on(id, hand, pos) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if self.use_armor_stand(id, slot, pos, face, clicked) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if self.use_minecart(id, hand, pos, face, clicked) {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        if let Some(held) = &stack
            && !matches!(game_mode, GameMode::Adventure | GameMode::Spectator)
            && (self.use_egg_on_spawner(id, slot, held, pos)
                || self.spawn_from_egg_on_block(id, slot, held, pos, face, clicked))
        {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        }
        let kind = stack.as_ref().and_then(|s| BlockKind::from_item(s.item.0));
        let (Some(stack), Some(kind)) = (stack, kind) else {
            self.push(Audience::One(id), ClientEvent::BlockChangedAck(sequence));
            return;
        };
        if crate::adventure::use_restricted_by_mode(game_mode, Some(&stack), clicked) {
            self.refuse_block(id, pos, sequence);
            return;
        }
        if is_game_master_block(kind) && !self.can_use_game_master_blocks(id) {
            let (dx, dy, dz) = face.offset();
            self.refuse_block(id, pos.offset(dx, dy, dz), sequence);
            return;
        }
        if kind == BlockKind::SeaPickle
            && !sneaking
            && rspigot_domain::sea_pickle::merged(clicked).is_some()
        {
            self.stack_sea_pickle(
                UseItem {
                    player: id,
                    hand,
                    slot,
                    stack,
                    against: pos,
                    sequence,
                    game_mode,
                },
                pos,
                clicked,
            );
            return;
        }
        let (dx, dy, dz) = face.offset();
        let click_on = |replacing_clicked: bool| placement::Click {
            face: block_face(face),
            cursor_y: cursor.y,
            look: placement::Look {
                yaw: rotation.yaw,
                pitch: rotation.pitch,
            },
            sneaking,
            replacing_clicked,
        };
        let view = |at: BlockPos| self.shape_view(at);
        let scaffold = if kind == BlockKind::Scaffolding {
            let eye_inside = self.players.get(&id).is_some_and(|p| {
                let eye = p.eye_position();
                let inside = |value: f64, cell: i32| {
                    value >= f64::from(cell) && value < f64::from(cell) + 1.0
                };
                inside(eye.x, pos.x) && inside(eye.y, pos.y) && inside(eye.z, pos.z)
            });
            let height = self.world.dimension.height;
            placement::scaffolding_target(
                &view,
                pos,
                clicked,
                block_face(face),
                sneaking,
                eye_inside,
                placement::Look {
                    yaw: rotation.yaw,
                    pitch: rotation.pitch,
                }
                .horizontal(),
                height.min_y..height.min_y + height.height as i32,
            )
        } else {
            placement::ScaffoldTarget::Normal
        };
        let (replacing_clicked, target) = match scaffold {
            placement::ScaffoldTarget::Refused => {
                self.refuse_block(id, pos, sequence);
                return;
            }
            placement::ScaffoldTarget::At(at) => (false, at),
            placement::ScaffoldTarget::Normal => {
                let replacing =
                    placement::can_be_replaced(clicked, pos, kind, &click_on(true), &view);
                let target = if replacing {
                    pos
                } else {
                    pos.offset(dx, dy, dz)
                };
                if kind == BlockKind::Scaffolding
                    && placement::scaffolding_distance(&view, target) == SCAFFOLDING_MAX_DISTANCE
                {
                    self.refuse_block(id, target, sequence);
                    return;
                }
                (replacing, target)
            }
        };
        let target_ok = self.world.chunks.block(target).is_some_and(|existing| {
            placement::can_be_replaced(existing, target, kind, &click_on(replacing_clicked), &view)
        }) && self.world.dimension.height.contains(target.y);
        let Some(old) = self.world.chunks.block(target).filter(|_| target_ok) else {
            self.refuse_block(id, target, sequence);
            return;
        };
        if !self.within_reach(id, target) || self.is_protected(id, target) {
            self.refuse_block(id, target, sequence);
            return;
        }
        let context = PlaceContext {
            default_state: kind.default_state(),
            wall_variant: kind.wall_variant().map(BlockKind::default_state),
            face: block_face(face),
            yaw: rotation.yaw,
            pitch: rotation.pitch,
            cursor_y: cursor.y as f32,
        };
        let Some(placement) = kind.place(&context) else {
            self.refuse_block(id, target, sequence);
            return;
        };
        let attached = crate::redstone::attached(placement.state, block_face(face), rotation.yaw);
        let Some(state) = self.placement_state(target, attached, rotation.pitch, sneaking) else {
            self.refuse_block(id, target, sequence);
            return;
        };
        let state = campfire::placed(state, old);
        let chunks = &self.world.chunks;
        let state = chests::placed_state(state, target, face, sneaking, |at| chunks.block(at));
        let Some(adjusted) = placement::adjust(state, target, &click_on(replacing_clicked), &view)
        else {
            self.refuse_block(id, target, sequence);
            return;
        };
        let state = adjusted.state;
        let mut linked = adjusted
            .upper
            .map(|upper| (target.offset(0, 1, 0), upper))
            .or_else(|| {
                placement
                    .linked
                    .map(|linked| (target.offset(0, i32::from(linked.dy), 0), linked.state))
            });
        if bed::bed_of(state).is_some() {
            let head = bed::head_pos(target, state).filter(|head| {
                self.world.chunks.block(*head).is_some_and(is_replaceable)
                    && self.world.dimension.height.contains(head.y)
            });
            let Some(head) = head else {
                self.refuse_block(id, target, sequence);
                return;
            };
            let Some(head_state) = state.with_property("part", "head") else {
                self.refuse_block(id, target, sequence);
                return;
            };
            linked = Some((head, head_state));
        }
        let buildable = !self.obstructed(target, state);
        self.ask_can_build(BuildStep {
            using: UseItem {
                player: id,
                hand,
                slot,
                stack,
                against: pos,
                sequence,
                game_mode,
            },
            target,
            old,
            state,
            linked,
            buildable,
        });
    }

    fn resync_denied_block(
        &mut self,
        id: PlayerId,
        pos: BlockPos,
        face: Direction,
        clicked: BlockStateId,
        stack: Option<&ItemStack>,
    ) {
        let (dx, dy, dz) = face.offset();
        let halves: Vec<BlockPos> = match clicked.property("half") {
            Some("lower") if is_door(clicked) => vec![pos.offset(0, 1, 0)],
            Some("upper") if is_door(clicked) => vec![pos.offset(0, -1, 0)],
            _ if stack.is_some_and(places_two_blocks) => {
                vec![pos.offset(dx, dy + 1, dz), pos.offset(0, 1, 0)]
            }
            _ => Vec::new(),
        };
        for at in std::iter::once(pos).chain(halves) {
            if let Some(state) = self.world.chunks.block(at) {
                self.push(
                    Audience::One(id),
                    ClientEvent::BlockUpdate { pos: at, state },
                );
            }
        }
        self.send_inventory(id);
    }

    fn use_block(
        &mut self,
        id: PlayerId,
        pos: BlockPos,
        state: BlockStateId,
        sneaking: bool,
    ) -> bool {
        let Some(kind) = state.kind() else {
            return false;
        };
        let Some(result) = kind.use_block(&UseContext { state, sneaking }) else {
            return false;
        };
        self.set_block(pos, result.state);
        if is_door_state(state) || is_opener(state) {
            self.play_door_sound(
                Some(id),
                pos,
                kind,
                result.state.property("open") == Some("true"),
            );
        }
        if let Some(linked) = result.linked {
            let other = pos.offset(0, i32::from(linked.dy), 0);
            if let Some(other_state) = self.world.chunks.block(other)
                && other_state.kind() == Some(kind)
                && let Some(changed) = other_state.with_property(linked.property, linked.value)
            {
                self.set_block(other, changed);
            }
        }
        true
    }

    pub(crate) fn intersects_player(&self, pos: BlockPos) -> bool {
        self.players.values().any(|p| {
            p.game_mode != GameMode::Spectator && {
                let feet = p.position.block();
                pos.x == feet.x && pos.z == feet.z && (pos.y == feet.y || pos.y == feet.y + 1)
            }
        })
    }

    pub(crate) fn consume_one(&mut self, id: PlayerId, slot: usize, stack: ItemStack) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let remaining = stack.count.get() - 1;
        let new = NonZeroU8::new(remaining).map(|count| ItemStack { count, ..stack });
        player.inventory.set(slot, new);
        self.sync_inventory(id);
        self.broadcast_held_item(id);
    }

    fn dimension_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.dormant.keys().map(ToString::to_string).collect();
        names.push(self.world.dimension.key.to_string());
        if self.dimension_provider.is_some() {
            names.push("minecraft:overworld".to_owned());
            names.push("minecraft:the_nether".to_owned());
            names.push("minecraft:the_end".to_owned());
        }
        names.sort();
        names.dedup();
        names
    }

    fn handle_suggestion(&mut self, id: PlayerId, request: i32, text: &str) {
        let input = text.trim_start_matches('/');
        let offset = (text.len() - input.len()) as i32;
        let typing = self.plugin_typing(id, input);
        if typing == PluginTyping::Silent {
            return;
        }
        let (start, prefix, candidates): (i32, &str, Vec<String>) = match input.rsplit_once(' ') {
            None => {
                let level = self.players.get(&id).map_or(0, |p| p.permission_level());
                let tree = self.command_tree(level);
                let names = tree.nodes[tree.root]
                    .children
                    .iter()
                    .filter_map(|c| match &tree.nodes[*c].kind {
                        crate::commands::CommandNodeKind::Literal(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect();
                (offset, input, names)
            }
            Some((head, last)) => (
                offset + head.len() as i32 + 1,
                last,
                if let PluginTyping::Choices(choices) = &typing {
                    choices.clone()
                } else if typing == PluginTyping::Dynamic {
                    Vec::new()
                } else if completes_dimension(head) {
                    self.dimension_names()
                } else if completes_function(head) {
                    self.function_names()
                } else if let Some(names) = self.pack_names_after(head) {
                    names
                } else if let Some(names) = self.game_command_names(
                    self.players.get(&id).map_or(0, |p| p.permission_level()),
                    head,
                ) {
                    names
                } else {
                    self.players
                        .values()
                        .map(|p| p.profile.name.clone())
                        .collect()
                },
            ),
        };
        let lower = prefix.to_ascii_lowercase();
        let mut matches: Vec<String> = candidates
            .into_iter()
            .filter(|c| c.to_ascii_lowercase().starts_with(&lower))
            .collect();
        matches.sort();
        let step = SuggestStep {
            player: id,
            request,
            start,
            length: prefix.len() as i32,
            matches,
            filter: matches!(typing, PluginTyping::Dynamic | PluginTyping::Choices(_))
                .then_some(lower),
        };
        self.ask_tab_complete(text, step);
    }

    pub(crate) fn send_inventory(&mut self, id: PlayerId) {
        if let Some(player) = self.players.get_mut(&id) {
            let (slots, carried) = player.menu.sync_all(&player.inventory);
            let state_id = player.next_inventory_state();
            player.link.send(ClientEvent::InventoryContent {
                state_id,
                slots,
                carried,
            });
        }
    }

    pub(crate) fn broadcast_held_item(&mut self, id: PlayerId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let entity = player.entity_id;
        let main = player.inventory.held().cloned();
        let off = player.inventory.get(OFFHAND_SLOT).cloned();
        self.push(
            Audience::Trackers(entity),
            ClientEvent::EntityEquipment {
                entity,
                slots: vec![
                    (EquipmentSlot::MainHand, main),
                    (EquipmentSlot::OffHand, off),
                ],
            },
        );
    }

    pub(crate) fn broadcast_metadata(&mut self, id: PlayerId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let entity = player.entity_id;
        let entries = Self::metadata(player);
        self.push(
            Audience::Trackers(entity),
            ClientEvent::EntityMetadata {
                entity,
                kind: crate::events::EntityKind::Player,
                entries,
            },
        );
    }

    pub(crate) fn set_game_mode_now(&mut self, id: PlayerId, mode: GameMode) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.game_mode == mode {
            return;
        }
        player.previous_game_mode = Some(player.game_mode);
        player.game_mode = mode;
        player.allow_flight = None;
        if !mode.can_fly() {
            player.flying = false;
        }
        player.link.send(ClientEvent::GameEvent(
            crate::events::GameEvent::ChangeGameMode(mode),
        ));
        player.link.send(ClientEvent::Abilities(player.abilities()));
        self.push(
            Audience::All,
            ClientEvent::PlayerInfoGameMode {
                player: id,
                game_mode: mode,
            },
        );
        self.sync_attributes(
            id,
            &[
                "minecraft:block_interaction_range",
                "minecraft:entity_interaction_range",
            ],
        );
    }
}

const KNOWN_MOVEMENT_THRESHOLD_SQR: f64 = 9.999_999_747_378_752e-6;

fn resets_last_action<L: ClientLink>(input: &PlayerInput, player: &Player<L>) -> bool {
    match input {
        PlayerInput::Move { position, .. } => position.is_some_and(|target| {
            let dx = target.x - player.position.x;
            let dy = target.y - player.position.y;
            let dz = target.z - player.position.z;
            dx * dx + dy * dy + dz * dz > KNOWN_MOVEMENT_THRESHOLD_SQR
        }),
        PlayerInput::Input(_) => player.loaded,
        PlayerInput::Chat(_) | PlayerInput::ChatMessage(_) => {
            player.settings.chat_visibility.accepts_system(false)
        }
        PlayerInput::Dig { .. }
        | PlayerInput::UseItemOn { .. }
        | PlayerInput::UseItem { .. }
        | PlayerInput::HeldSlot(_)
        | PlayerInput::Command(_)
        | PlayerInput::SignedCommand(_)
        | PlayerInput::Swing(_)
        | PlayerInput::Movement(_)
        | PlayerInput::Attack(_)
        | PlayerInput::Interact { .. }
        | PlayerInput::SpectatorAction(_)
        | PlayerInput::Respawn
        | PlayerInput::RequestStats
        | PlayerInput::ContainerClick(_)
        | PlayerInput::PlaceRecipe { .. }
        | PlayerInput::ContainerButtonClick { .. }
        | PlayerInput::SignUpdate { .. } => true,
        _ => false,
    }
}

const fn acts(input: &PlayerInput) -> bool {
    matches!(
        input,
        PlayerInput::Dig { .. }
            | PlayerInput::UseItemOn { .. }
            | PlayerInput::UseItem { .. }
            | PlayerInput::CreativeSlot { .. }
            | PlayerInput::PickBlock { .. }
            | PlayerInput::PickEntity { .. }
            | PlayerInput::Attack(_)
            | PlayerInput::Interact { .. }
            | PlayerInput::ContainerClick(_)
            | PlayerInput::ContainerClose(_)
            | PlayerInput::ContainerButtonClick { .. }
            | PlayerInput::ContainerSlotState { .. }
            | PlayerInput::SetBeacon { .. }
            | PlayerInput::SelectTrade(_)
            | PlayerInput::BundleItemSelected { .. }
            | PlayerInput::RenameItem(_)
    )
}

fn to_pitch(rotation: Option<Rotation>) -> f32 {
    rotation.map_or(0.0, |r| r.pitch.clamp(-90.0, 90.0))
}

fn is_door(state: BlockStateId) -> bool {
    state
        .kind()
        .is_some_and(|kind| kind.name().ends_with("_door"))
}

fn is_game_master_block(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::CommandBlock
            | BlockKind::ChainCommandBlock
            | BlockKind::RepeatingCommandBlock
            | BlockKind::StructureBlock
            | BlockKind::Jigsaw
            | BlockKind::TestBlock
            | BlockKind::TestInstanceBlock
    )
}

fn places_two_blocks(stack: &ItemStack) -> bool {
    BlockKind::from_item(stack.item.0).is_some_and(|kind| {
        let context = PlaceContext {
            default_state: kind.default_state(),
            wall_variant: None,
            face: Face::Up,
            yaw: 0.0,
            pitch: 0.0,
            cursor_y: 0.0,
        };
        kind.place(&context)
            .is_some_and(|placement| placement.linked.is_some())
    })
}

pub(crate) fn is_replaceable(state: BlockStateId) -> bool {
    state.flags().contains(StateFlags::REPLACEABLE)
}

const fn block_face(face: Direction) -> Face {
    match face {
        Direction::Down => Face::Down,
        Direction::Up => Face::Up,
        Direction::North => Face::North,
        Direction::South => Face::South,
        Direction::West => Face::West,
        Direction::East => Face::East,
    }
}

fn completes_function(head: &str) -> bool {
    let words: Vec<String> = head
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let words: Vec<&str> = words
        .iter()
        .map(|word| word.strip_prefix("minecraft:").unwrap_or(word))
        .collect();
    match words.as_slice() {
        ["function"] | ["schedule", "function"] => true,
        [first, .., "function"] if *first == "execute" => true,
        _ => false,
    }
}

fn completes_dimension(head: &str) -> bool {
    let mut words = head.split_whitespace();
    let first = words.next().map(str::to_ascii_lowercase);
    let first = first
        .as_deref()
        .map(|word| word.strip_prefix("minecraft:").unwrap_or(word));
    first == Some("execute") && head.split_whitespace().last() == Some("in")
}

#[cfg(test)]
mod movement_rule_tests {
    use rspigot_domain::Vec3;

    use crate::end_tests::arrive;
    use crate::events::{ClientEvent, Inbound, PlayerInput};

    fn bounced(elytra_check: bool, gliding: bool) -> bool {
        let (mut server, id, link) = arrive();
        server.config.rules.elytra_movement_check = elytra_check;
        if let Some(player) = server.players.get_mut(&id) {
            player.fall_flying = gliding;
            player.pending_teleport = None;
        }
        link.take();
        server.handle(Inbound::Input {
            player: id,
            input: PlayerInput::Move {
                position: Some(Vec3::new(500.5, 64.0, 0.5)),
                rotation: None,
                on_ground: false,
            },
        });
        server.deliver();
        link.take()
            .iter()
            .any(|event| matches!(event, ClientEvent::Teleport { .. }))
    }

    #[test]
    fn the_elytra_check_rule_spares_only_gliding_players() {
        assert!(bounced(true, true));
        assert!(!bounced(false, true));
        assert!(bounced(false, false));
    }
}
