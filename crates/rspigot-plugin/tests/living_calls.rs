mod fake_host;

use fake_host::*;
use rspigot_plugin::{BlockPos, PickupStatus, StandPart, Uuid};
use rspigot_plugin_protocol::v1::{
    self, answer, entity_edit::Edit, entity_order, extra_answer, extra_question, from_plugin,
    player_extra, question, typed_change::Change,
};

fn snapshot(id: i32, kind: &str) -> v1::EntitySnapshot {
    v1::EntitySnapshot {
        entity_id: id,
        uuid: Uuid::from_u128(id as u128).to_string(),
        kind: kind.to_owned(),
        position: Some(v1::Vec3 {
            x: 0.0,
            y: 64.0,
            z: 0.0,
        }),
        ..Default::default()
    }
}

fn edit(id: i32, edit: Edit) -> from_plugin::Body {
    from_plugin::Body::Entity(v1::EntityOrder {
        entity: id,
        order: Some(entity_order::Order::Edit(v1::EntityEdit {
            edit: Some(edit),
        })),
    })
}

fn change(id: i32, change: Change) -> from_plugin::Body {
    from_plugin::Body::Entity(v1::EntityOrder {
        entity: id,
        order: Some(entity_order::Order::Change(v1::TypedChange {
            change: Some(change),
        })),
    })
}

fn extra(order: player_extra::Order) -> from_plugin::Body {
    from_plugin::Body::Player(v1::PlayerOrder {
        player: STEVE.to_owned(),
        order: Some(v1::player_order::Order::Extra(v1::PlayerExtra {
            order: Some(order),
        })),
    })
}

fn extra_query(query: extra_question::Query) -> question::Question {
    question::Question::Extra(v1::ExtraQuestion { query: Some(query) })
}

fn extra_body(body: extra_answer::Answer) -> answer::Body {
    answer::Body::Extra(v1::ExtraAnswer { answer: Some(body) })
}

async fn serve_entities(called: &mut Called, entities: Vec<v1::EntitySnapshot>) {
    let (request, _) = called.session.asked().await;
    called.session.say(answer(
        request,
        answer::Body::Entities(v1::EntityList { entities }),
    ));
}

#[tokio::test]
async fn living_edits_player_orders_and_typed_changes_go_on_the_wire() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let found = player.world.entities.get_entities().await.unwrap();
            let zombie = &found[0];
            zombie.set_no_damage_ticks(7);
            zombie.set_last_damage(3.5);
            zombie.set_collidable(false);
            player.set_no_damage_ticks(3);
            player.set_spectator_target(Some(zombie));
            player.set_spectator_target(None);
            player.open_sign(BlockPos { x: 1, y: 2, z: 3 }, true);
            player.sleep(BlockPos { x: 4, y: 5, z: 6 }, true);
            player.wake_up(true);
            player.set_display_name(Some("Boss"));
            player.set_tab_list_name(None);
            let stand = found[1].as_armor_stand().expect("an armor stand");
            stand.set_pose(StandPart::RightArm, (10.0, 20.0, 30.0));
            stand.set_small(true);
            stand.set_arms(true);
            stand.set_base_plate(false);
            stand.set_marker(true);
            let arrow = found[2].as_arrow().expect("an arrow");
            arrow.set_critical(true);
            arrow.set_pierce_level(2);
            arrow.set_damage(5.5);
            arrow.set_pickup_status(PickupStatus::CreativeOnly);
            let villager = found[3].as_villager().expect("a villager");
            villager.set_type(4);
            villager.set_level(3);
            assert!(found[0].as_armor_stand().is_none());
        })
    })
    .await;
    serve_entities(
        &mut called,
        vec![
            snapshot(30, "minecraft:zombie"),
            snapshot(31, "minecraft:armor_stand"),
            snapshot(32, "minecraft:arrow"),
            snapshot(33, "minecraft:villager"),
        ],
    )
    .await;

    for expected in [
        edit(30, Edit::SetNoDamageTicks(7)),
        edit(30, Edit::SetLastDamage(3.5)),
        edit(30, Edit::SetCollidable(false)),
        edit(12, Edit::SetNoDamageTicks(3)),
        extra(player_extra::Order::SetSpectatorTarget(
            v1::OptionalEntity { entity: Some(30) },
        )),
        extra(player_extra::Order::SetSpectatorTarget(
            v1::OptionalEntity { entity: None },
        )),
        extra(player_extra::Order::OpenSign(v1::SignOpen {
            pos: Some(v1::BlockPos { x: 1, y: 2, z: 3 }),
            front: true,
        })),
        extra(player_extra::Order::Sleep(v1::ForcedSleep {
            bed: Some(v1::BlockPos { x: 4, y: 5, z: 6 }),
            force: true,
        })),
        extra(player_extra::Order::WakeUp(true)),
        extra(player_extra::Order::SetDisplayName(v1::OptionalText {
            text: Some("Boss".to_owned()),
        })),
        extra(player_extra::Order::SetTabListName(v1::OptionalText {
            text: None,
        })),
        change(
            31,
            Change::ArmorStandPose(v1::StandPose {
                part: 3,
                x: 10.0,
                y: 20.0,
                z: 30.0,
            }),
        ),
        change(31, Change::ArmorStandSmall(true)),
        change(31, Change::ArmorStandArms(true)),
        change(31, Change::ArmorStandNoBasePlate(true)),
        change(31, Change::ArmorStandMarker(true)),
        change(32, Change::ArrowCrit(true)),
        change(32, Change::ArrowPierceLevel(2)),
        change(32, Change::ArrowBaseDamage(5.5)),
        change(32, Change::ArrowPickup(2)),
        change(33, Change::VillagerType(4)),
        change(33, Change::VillagerLevel(3)),
    ] {
        assert_eq!(called.session.hear().await, expected);
    }
    called.finished().await;
}

#[tokio::test]
async fn damage_state_names_spectator_target_and_line_of_sight_are_read() {
    let mut called = calling(|player| {
        Box::pin(async move {
            let found = player.world.entities.get_entities().await.unwrap();
            let state = found[0].get_damage_state().await.unwrap();
            assert_eq!((state.no_damage_ticks, state.max_no_damage_ticks), (7, 20));
            assert_eq!(state.last_damage, 3.5);
            assert!(!state.collidable);
            assert!(player.has_line_of_sight(&found[0]).await.unwrap());
            assert_eq!(player.get_spectator_target().await.unwrap(), Some(30));
            let names = player.get_names().await.unwrap();
            assert_eq!(names.display_name.as_deref(), Some("Boss"));
            assert_eq!(names.tab_list_name, None);
        })
    })
    .await;
    serve_entities(&mut called, vec![snapshot(30, "minecraft:zombie")]).await;

    let (request, asked) = called.session.asked().await;
    assert_eq!(asked, extra_query(extra_question::Query::DamageState(30)));
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::DamageState(v1::DamageState {
            no_damage_ticks: 7,
            max_no_damage_ticks: 20,
            last_damage: 3.5,
            collidable: false,
        })),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::LineOfSight(v1::EntitySight {
            from: 12,
            to: 30
        }))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::Flag(true)),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::SpectatorTarget(STEVE.to_owned()))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::SpectatorTarget(v1::OptionalEntity {
            entity: Some(30),
        })),
    ));
    let (request, asked) = called.session.asked().await;
    assert_eq!(
        asked,
        extra_query(extra_question::Query::PlayerNames(STEVE.to_owned()))
    );
    called.session.say(answer(
        request,
        extra_body(extra_answer::Answer::PlayerNames(v1::PlayerNames {
            display_name: Some("Boss".to_owned()),
            tab_list_name: None,
        })),
    ));
    called.finished().await;
}
