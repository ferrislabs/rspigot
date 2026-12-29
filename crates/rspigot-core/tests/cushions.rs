mod common;

use common::*;
use rspigot_core::config::PluginSettings;
use rspigot_core::events::{
    ClientEvent, Direction, Hand, Inbound, InputState, MetadataEntry, MetadataValue, PlayerInput,
    StateKind,
};
use rspigot_core::plugins::events::HangingBreakRemoveCause;
use rspigot_core::plugins::{
    Answer, BlockOrder, EventKind, EventPayload, HandlerSpec, Order, Question,
};
use rspigot_domain::{BlockPos, EntityId, Vec3};
use rspigot_entities::{EntityKind as Kind, SoundSource};

const FLOOR: BlockPos = BlockPos::new(1, 63, 1);
const CELL: BlockPos = BlockPos::new(1, 64, 1);
const BREAK_SOUND: &str = "minecraft:entity.cushion.break";

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn set(s: &mut Scene, pos: BlockPos, kind: &str) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::SetWith {
            kind: kind.to_owned(),
            properties: Vec::new(),
        },
    });
}

fn ready(handlers: Vec<HandlerSpec>, mode: &str) -> (Scene, Player) {
    ready_in(scene_with(&["Alice"], handlers), mode)
}

fn ready_waiting(handlers: Vec<HandlerSpec>, mode: &str) -> (Scene, Player) {
    let settings = PluginSettings {
        decision_ticks: 1_000,
        ..PluginSettings::default()
    };
    ready_in(scene_on(server(settings), &["Alice"], handlers), mode)
}

fn ready_in(mut s: Scene, mode: &str) -> (Scene, Player) {
    let alice = s.players[0].clone();
    console(&mut s, &format!("gamemode {mode} Alice"));
    stream_chunk_of(&mut s, FLOOR);
    set(&mut s, FLOOR, "minecraft:stone");
    alice.link.take();
    (s, alice)
}

fn summon(s: &mut Scene, nbt: &str) -> EntityId {
    console(s, &format!("summon minecraft:cushion 1.5 64 1.5 {nbt}"));
    s.tick(2);
    s.server.entities_of(Kind::Cushion)[0].id
}

fn items(s: &Scene) -> Vec<(String, Option<String>)> {
    s.server
        .entities_of(Kind::Item)
        .into_iter()
        .filter_map(|item| {
            let saved = s.server.saved_entity(item.id)?;
            let stack = saved.get_compound("Item")?;
            let name = stack
                .get_compound("components")
                .and_then(|c| c.get_str("minecraft:custom_name"))
                .map(str::to_owned);
            Some((stack.get_str("id")?.to_owned(), name))
        })
        .collect()
}

fn heard_sound(events: &[ClientEvent], name: &str) -> bool {
    events
        .iter()
        .any(|event| matches!(event, ClientEvent::Sound { sound, .. } if *sound == name))
}

fn metadata_of(events: &[ClientEvent], id: EntityId) -> Vec<MetadataEntry> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::EntityMetadata {
                entity, entries, ..
            } if *entity == id => Some(entries.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn hit(s: &mut Scene, alice: &Player, id: EntityId) {
    send_input(&mut s.server, alice, PlayerInput::Attack(id));
    s.tick(2);
}

#[test]
fn a_summoned_cushion_is_simulated_and_sent_with_its_dye_color_metadata() {
    let (mut s, alice) = ready(Vec::new(), "survival");
    let id = summon(&mut s, "{color:\"lime\"}");
    assert!(s.server.entities_of(Kind::Cushion)[0].simulated);
    let entries = metadata_of(&alice.link.take(), id);
    let color = entries.iter().find(|entry| entry.index == 8);
    assert_eq!(
        color.map(|entry| &entry.value),
        Some(&MetadataValue::State(StateKind::DyeColor, 5))
    );
}

#[test]
fn a_cushion_without_support_breaks_with_a_physics_cause_and_drops_its_item() {
    let (mut s, _alice) = ready(vec![observe(1, EventKind::HangingBreak)], "survival");
    let id = summon(&mut s, "{color:\"red\"}");
    set(&mut s, FLOOR, "minecraft:air");
    s.tick(101);
    let events = settled_for(&s.plugin, EventKind::HangingBreak);
    assert_eq!(events.len(), 1);
    let EventPayload::HangingBreak(broken) = &events[0].payload else {
        panic!("expected a hanging break");
    };
    assert_eq!(broken.cause, HangingBreakRemoveCause::Physics);
    assert_eq!(broken.entity.id, id);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert_eq!(items(&s), vec![("minecraft:red_cushion".to_owned(), None)]);
}

#[test]
fn a_survival_hit_breaks_the_cushion_with_a_sound_and_a_named_drop() {
    let (mut s, alice) = ready(
        vec![observe(1, EventKind::HangingBreakByEntity)],
        "survival",
    );
    let id = summon(&mut s, "{color:\"green\",CustomName:\"Bob\"}");
    alice.link.take();
    hit(&mut s, &alice, id);
    let events = settled_for(&s.plugin, EventKind::HangingBreakByEntity);
    assert_eq!(events.len(), 1);
    let EventPayload::HangingBreakByEntity(broken) = &events[0].payload else {
        panic!("expected a break by entity");
    };
    assert_eq!(broken.cause, HangingBreakRemoveCause::Entity);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert!(heard_sound(&alice.link.take(), BREAK_SOUND));
    assert_eq!(
        items(&s),
        vec![("minecraft:green_cushion".to_owned(), Some("Bob".to_owned()))]
    );
}

#[test]
fn a_creative_hit_breaks_the_cushion_without_a_drop() {
    let (mut s, alice) = ready(Vec::new(), "creative");
    let id = summon(&mut s, "{}");
    hit(&mut s, &alice, id);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert!(items(&s).is_empty());
}

#[test]
fn an_adventure_hit_leaves_the_cushion_standing() {
    let (mut s, alice) = ready(Vec::new(), "adventure");
    let id = summon(&mut s, "{}");
    hit(&mut s, &alice, id);
    assert_eq!(s.server.entities_of(Kind::Cushion).len(), 1);
    assert!(items(&s).is_empty());
}

#[test]
fn with_entity_drops_off_a_hit_breaks_the_cushion_without_an_item() {
    let (mut s, alice) = ready(Vec::new(), "survival");
    console(&mut s, "gamerule entity_drops false");
    let id = summon(&mut s, "{}");
    alice.link.take();
    hit(&mut s, &alice, id);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert!(items(&s).is_empty());
    assert!(heard_sound(&alice.link.take(), BREAK_SOUND));
}

#[test]
fn fire_in_the_box_breaks_the_cushion_at_the_next_check() {
    let (mut s, _alice) = ready(Vec::new(), "survival");
    set(&mut s, FLOOR, "minecraft:netherrack");
    summon(&mut s, "{color:\"blue\"}");
    set(&mut s, CELL, "minecraft:fire");
    s.tick(101);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert_eq!(items(&s), vec![("minecraft:blue_cushion".to_owned(), None)]);
}

#[test]
fn lava_in_the_block_breaks_the_cushion_at_the_next_check() {
    let (mut s, alice) = ready(Vec::new(), "survival");
    summon(&mut s, "{color:\"black\"}");
    set(&mut s, CELL, "minecraft:lava");
    alice.link.take();
    s.tick(101);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert!(heard_sound(&alice.link.take(), BREAK_SOUND));
}

fn dropped_invulnerable_times(s: &Scene) -> Vec<i32> {
    s.server
        .entities_of(Kind::Item)
        .into_iter()
        .filter_map(|item| {
            Some(
                s.server
                    .saved_entity(item.id)?
                    .get_i32("invulnerable_time")
                    .unwrap_or(0),
            )
        })
        .collect()
}

fn break_cause(s: &Scene) -> Vec<HangingBreakRemoveCause> {
    settled_for(&s.plugin, EventKind::HangingBreak)
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::HangingBreak(broken) => Some(broken.cause),
            _ => None,
        })
        .collect()
}

#[test]
fn lightning_in_the_area_removes_the_cushion_and_drops_an_invulnerable_item_without_a_break_event()
{
    let (mut s, _alice) = ready(
        vec![
            observe(1, EventKind::HangingBreak),
            observe(2, EventKind::HangingBreakByEntity),
        ],
        "survival",
    );
    summon(&mut s, "{color:\"cyan\"}");
    console(&mut s, "summon minecraft:lightning_bolt 1.5 64 1.5");
    s.tick(2);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert_eq!(items(&s), vec![("minecraft:cyan_cushion".to_owned(), None)]);
    assert_eq!(dropped_invulnerable_times(&s), vec![20]);
    assert!(break_cause(&s).is_empty());
    assert!(settled_for(&s.plugin, EventKind::HangingBreakByEntity).is_empty());
}

#[test]
fn a_tnt_blast_next_to_the_cushion_breaks_it_with_an_explosion_cause() {
    let (mut s, _alice) = ready(
        vec![
            observe(1, EventKind::HangingBreak),
            observe(2, EventKind::HangingBreakByEntity),
        ],
        "survival",
    );
    summon(&mut s, "{color:\"pink\"}");
    console(&mut s, "summon minecraft:tnt 3.5 64.0 1.5 {fuse:5s}");
    s.tick(20);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    let by_entity: Vec<HangingBreakRemoveCause> =
        settled_for(&s.plugin, EventKind::HangingBreakByEntity)
            .iter()
            .filter_map(|event| match &event.payload {
                EventPayload::HangingBreakByEntity(broken) => Some(broken.cause),
                _ => None,
            })
            .collect();
    let causes: Vec<HangingBreakRemoveCause> =
        break_cause(&s).into_iter().chain(by_entity).collect();
    assert_eq!(causes.first(), Some(&HangingBreakRemoveCause::Explosion));
}

#[test]
fn an_arrow_hitting_the_cushion_breaks_it_and_drops_its_item() {
    let (mut s, _alice) = ready(Vec::new(), "survival");
    summon(&mut s, "{color:\"orange\"}");
    console(
        &mut s,
        "summon minecraft:arrow 1.5 64.1 4.5 {NoGravity:1b,Motion:[0.0d,0.0d,-1.0d]}",
    );
    s.tick(10);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert_eq!(
        items(&s),
        vec![("minecraft:orange_cushion".to_owned(), None)]
    );
}

const ARROW: &str = "summon minecraft:arrow 1.5 64.1 4.5 {NoGravity:1b,Motion:[0.0d,0.0d,-1.0d]}";

#[test]
fn an_arrow_hitting_the_cushion_asks_the_projectile_hit_event_before_breaking_it() {
    let (mut s, _alice) = ready_waiting(vec![deciding(1, EventKind::ProjectileHit)], "survival");
    let cushion = summon(&mut s, "{color:\"orange\"}");
    console(&mut s, ARROW);
    s.tick(10);
    let asked = asked_for(&s.plugin, EventKind::ProjectileHit);
    assert_eq!(asked.len(), 1);
    let EventPayload::ProjectileHit(hit) = &asked[0].payload else {
        panic!("a projectile hit");
    };
    assert_eq!(
        hit.hit_entity.as_ref().map(|entity| entity.id),
        Some(cushion)
    );
    assert_eq!(s.server.entities_of(Kind::Cushion).len(), 1);
    rule_on(&mut s.server, 1, asked[0].id, false, None);
    s.tick(2);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
}

#[test]
fn a_cancelled_projectile_hit_leaves_the_cushion_standing() {
    let (mut s, _alice) = ready_waiting(vec![deciding(1, EventKind::ProjectileHit)], "survival");
    summon(&mut s, "{color:\"orange\"}");
    console(&mut s, ARROW);
    s.tick(10);
    let asked = asked_for(&s.plugin, EventKind::ProjectileHit);
    rule_on(&mut s.server, 1, asked[0].id, true, None);
    s.tick(5);
    assert_eq!(s.server.entities_of(Kind::Cushion).len(), 1);
    assert!(items(&s).is_empty());
}

#[test]
fn an_extending_piston_breaks_the_cushion_in_its_path_with_a_physics_cause() {
    let (mut s, _alice) = ready(vec![observe(1, EventKind::HangingBreak)], "survival");
    summon(&mut s, "{color:\"yellow\"}");
    s.act(Order::Block {
        pos: BlockPos::new(0, 64, 1),
        order: BlockOrder::SetWith {
            kind: "minecraft:piston".to_owned(),
            properties: vec![
                ("facing".to_owned(), "east".to_owned()),
                ("extended".to_owned(), "false".to_owned()),
            ],
        },
    });
    set(&mut s, BlockPos::new(0, 64, 0), "minecraft:redstone_block");
    s.tick(10);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    let causes = break_cause(&s);
    assert_eq!(causes, vec![HangingBreakRemoveCause::Physics]);
    assert_eq!(
        items(&s),
        vec![("minecraft:yellow_cushion".to_owned(), None)]
    );
}

#[test]
fn picking_a_cushion_in_creative_gives_the_matching_colored_item() {
    let (mut s, alice) = ready(Vec::new(), "creative");
    let id = summon(&mut s, "{color:\"magenta\"}");
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::PickEntity {
            entity: id,
            include_data: false,
        },
    );
    let Answer::Inventory(state) = s.ask(Question::Inventory(s.players[0].id)) else {
        panic!("expected the inventory");
    };
    let keys: Vec<String> = state
        .slots
        .iter()
        .flatten()
        .map(|item| item.key.clone())
        .collect();
    assert_eq!(keys, vec!["minecraft:magenta_cushion".to_owned()]);
}

const PLACE_SOUND: &str = "minecraft:entity.cushion.place";
const SIT_SOUND: &str = "minecraft:entity.cushion.sit";
const GET_UP_SOUND: &str = "minecraft:entity.cushion.get_up";

fn use_on(s: &mut Scene, alice: &Player, pos: BlockPos, face: Direction, cursor: Vec3) {
    send_input(
        &mut s.server,
        alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos,
            face,
            cursor,
            inside_block: false,
            sequence: 1,
        },
    );
    s.tick(1);
}

fn on_top(s: &mut Scene, alice: &Player) {
    use_on(s, alice, FLOOR, Direction::Up, Vec3::new(0.5, 1.0, 0.5));
}

fn holding(s: &mut Scene, alice: &Player) -> Option<(String, i32)> {
    match s.ask(Question::Inventory(alice.id)) {
        Answer::Inventory(inventory) => inventory.slots[0]
            .clone()
            .map(|item| (item.key, item.count)),
        other => panic!("expected the inventory, got {other:?}"),
    }
}

fn with_item(mode: &str, item: &str) -> (Scene, Player) {
    let (mut s, alice) = ready(Vec::new(), mode);
    console(&mut s, &format!("give Alice {item}"));
    alice.link.take();
    (s, alice)
}

#[test]
fn using_a_cushion_item_on_top_places_it_with_sound_and_spends_one() {
    let (mut s, alice) = with_item("survival", "red_cushion 2");
    on_top(&mut s, &alice);
    let events = alice.link.take();
    let placed = s.server.entities_of(Kind::Cushion);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].position, Vec3::new(1.5, 64.0, 1.5));
    assert!(events.iter().any(|event| matches!(
        event,
        ClientEvent::Sound { sound, source: SoundSource::Blocks, volume, pitch, .. }
            if *sound == PLACE_SOUND && *volume == 0.75 && *pitch == 0.8
    )));
    assert_eq!(
        metadata_of(&events, placed[0].id)
            .iter()
            .find(|entry| entry.index == 8)
            .map(|entry| entry.value.clone()),
        Some(MetadataValue::State(StateKind::DyeColor, 14))
    );
    assert_eq!(
        holding(&mut s, &alice),
        Some(("minecraft:red_cushion".to_owned(), 1))
    );
}

#[test]
fn a_creative_player_keeps_every_cushion_item_after_placing() {
    let (mut s, alice) = with_item("creative", "red_cushion 2");
    on_top(&mut s, &alice);
    assert_eq!(s.server.entities_of(Kind::Cushion).len(), 1);
    assert_eq!(
        holding(&mut s, &alice),
        Some(("minecraft:red_cushion".to_owned(), 2))
    );
}

#[test]
fn a_placed_cushion_takes_the_cardinal_yaw_of_the_player() {
    let (mut s, alice) = with_item("survival", "red_cushion 2");
    console(&mut s, "tp Alice 0.5 64 0.5 100 0");
    on_top(&mut s, &alice);
    let placed = s.server.entities_of(Kind::Cushion);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].yaw, 90.0);
}

#[test]
fn a_cushion_is_not_placed_on_a_side_face_and_the_item_is_kept() {
    let (mut s, alice) = with_item("survival", "red_cushion 2");
    use_on(
        &mut s,
        &alice,
        FLOOR,
        Direction::North,
        Vec3::new(0.5, 0.5, 0.0),
    );
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert_eq!(
        holding(&mut s, &alice),
        Some(("minecraft:red_cushion".to_owned(), 2))
    );
}

#[test]
fn a_cushion_is_not_placed_where_another_cushion_already_sits() {
    let (mut s, alice) = with_item("survival", "red_cushion 2");
    on_top(&mut s, &alice);
    on_top(&mut s, &alice);
    assert_eq!(s.server.entities_of(Kind::Cushion).len(), 1);
    assert_eq!(
        holding(&mut s, &alice),
        Some(("minecraft:red_cushion".to_owned(), 1))
    );
}

#[test]
fn a_cushion_is_not_placed_on_a_replaceable_block_without_anchor() {
    let (mut s, alice) = with_item("survival", "red_cushion 2");
    let grass = BlockPos::new(3, 66, 3);
    set(&mut s, grass, "minecraft:short_grass");
    use_on(
        &mut s,
        &alice,
        grass,
        Direction::Up,
        Vec3::new(0.5, 0.0, 0.5),
    );
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert_eq!(
        holding(&mut s, &alice),
        Some(("minecraft:red_cushion".to_owned(), 2))
    );
}

#[test]
fn an_adventure_player_cannot_place_a_cushion() {
    let (mut s, alice) = with_item("adventure", "red_cushion 2");
    on_top(&mut s, &alice);
    assert!(s.server.entities_of(Kind::Cushion).is_empty());
    assert_eq!(
        holding(&mut s, &alice),
        Some(("minecraft:red_cushion".to_owned(), 2))
    );
}

#[test]
fn a_stack_color_component_and_name_are_applied_to_the_placed_cushion() {
    let (mut s, alice) = with_item(
        "survival",
        "white_cushion[minecraft:cushion/color=\"black\",minecraft:custom_name='\"Siege\"']",
    );
    on_top(&mut s, &alice);
    let placed = s.server.entities_of(Kind::Cushion);
    assert_eq!(placed.len(), 1);
    let entries = metadata_of(&alice.link.take(), placed[0].id);
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.index == 8)
            .map(|entry| entry.value.clone()),
        Some(MetadataValue::State(StateKind::DyeColor, 15))
    );
    let saved = s.server.saved_entity(placed[0].id).expect("saved");
    assert_eq!(saved.get_str("color"), Some("black"));
    assert!(
        saved
            .get_str("CustomName")
            .is_some_and(|name| name.contains("Siege")),
        "{saved:?}"
    );
}

#[test]
fn a_cushion_aimed_at_a_cauldron_rim_is_placed_on_the_cauldron_floor() {
    let (mut s, alice) = with_item("survival", "red_cushion 2");
    let cauldron = BlockPos::new(3, 63, 3);
    set(&mut s, cauldron, "minecraft:cauldron");
    console(&mut s, "tp Alice 3.5 64 3.5");
    alice.link.take();
    use_on(
        &mut s,
        &alice,
        cauldron,
        Direction::Up,
        Vec3::new(0.5, 0.2, 0.5),
    );
    let placed = s.server.entities_of(Kind::Cushion);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].position, Vec3::new(3.5, 63.25, 3.5));
}

fn two_players() -> (Scene, Player, Player) {
    let mut s = scene_with(
        &["Alice", "Bob"],
        vec![
            observe(1, EventKind::EntityMount),
            observe(2, EventKind::VehicleEnter),
        ],
    );
    let alice = s.players[0].clone();
    let bob = s.players[1].clone();
    console(&mut s, "gamemode survival Alice");
    console(&mut s, "gamemode survival Bob");
    stream_chunk_of(&mut s, FLOOR);
    set(&mut s, FLOOR, "minecraft:stone");
    alice.link.take();
    bob.link.take();
    (s, alice, bob)
}

fn click(s: &mut Scene, player: &Player, id: EntityId, sneaking: bool) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::Interact {
            target: id,
            hand: Hand::Main,
            sneaking,
            location: Vec3::new(0.0, 0.0, 0.0),
        },
    );
    s.tick(2);
}

fn seated(events: &[ClientEvent], vehicle: EntityId) -> Vec<Vec<EntityId>> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::Passengers {
                vehicle: v,
                passengers,
            } if *v == vehicle => Some(passengers.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn interacting_with_a_free_cushion_seats_the_player_with_a_sound_and_no_vehicle_event() {
    let (mut s, alice, bob) = two_players();
    let id = summon(&mut s, "{}");
    alice.link.take();
    bob.link.take();
    click(&mut s, &alice, id, false);
    let events = alice.link.take();
    assert!(seated(&events, id).iter().any(|list| list.len() == 1));
    assert!(heard_sound(&events, SIT_SOUND));
    assert_eq!(settled_for(&s.plugin, EventKind::EntityMount).len(), 1);
    assert!(settled_for(&s.plugin, EventKind::VehicleEnter).is_empty());
    bob.link.take();
    click(&mut s, &bob, id, false);
    assert!(!heard_sound(&bob.link.take(), SIT_SOUND));
    assert_eq!(settled_for(&s.plugin, EventKind::EntityMount).len(), 1);
}

#[test]
fn a_sneaking_player_does_not_sit_on_the_cushion() {
    let (mut s, alice, _bob) = two_players();
    let id = summon(&mut s, "{}");
    alice.link.take();
    click(&mut s, &alice, id, true);
    let events = alice.link.take();
    assert!(seated(&events, id).is_empty());
    assert!(!heard_sound(&events, SIT_SOUND));
}

#[test]
fn standing_up_from_a_cushion_plays_the_get_up_sound() {
    let (mut s, alice, _bob) = two_players();
    let id = summon(&mut s, "{}");
    click(&mut s, &alice, id, false);
    alice.link.take();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Input(InputState {
            shift: true,
            ..Default::default()
        }),
    );
    s.tick(2);
    assert!(heard_sound(&alice.link.take(), GET_UP_SOUND));
}

#[test]
fn a_cushion_breaking_under_a_seated_player_ejects_without_a_get_up_sound() {
    let (mut s, alice, _bob) = two_players();
    let id = summon(&mut s, "{}");
    click(&mut s, &alice, id, false);
    alice.link.take();
    set(&mut s, FLOOR, "minecraft:air");
    s.tick(101);
    let events = alice.link.take();
    assert!(!heard_sound(&events, GET_UP_SOUND));
    assert!(seated(&events, id).iter().any(Vec::is_empty));
}
