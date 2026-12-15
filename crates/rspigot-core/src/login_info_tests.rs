use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};

use crate::end_tests::{Tap, arrive, enter_end};
use crate::events::{ClientEvent, Inbound, JoinInfo};
use crate::server::Server;

fn join_info_of(events: Vec<ClientEvent>) -> Option<JoinInfo> {
    events.into_iter().find_map(|event| match event {
        ClientEvent::Join(info) => Some(*info),
        _ => None,
    })
}

fn newcomer(server: &mut Server<Tap>, name: &str) -> Tap {
    let link = Tap::default();
    server.handle(Inbound::Join {
        profile: GameProfile {
            id: PlayerId::offline(name),
            name: name.to_owned(),
            properties: Vec::new(),
        },
        settings: ClientSettings::default(),
        link: link.clone(),
        address: [127, 0, 0, 1].into(),
        session: 2,
    });
    server.deliver();
    link
}

fn names_of(info: &JoinInfo) -> Vec<&str> {
    info.dimension_names
        .iter()
        .map(|key| key.as_str())
        .collect()
}

#[test]
fn the_login_packet_lists_the_three_dimensions_a_provider_can_load() {
    let (mut server, _, _) = arrive();
    let link = newcomer(&mut server, "Bob");
    let info = join_info_of(link.take()).expect("a login packet");
    assert_eq!(
        names_of(&info),
        [
            "minecraft:overworld",
            "minecraft:the_nether",
            "minecraft:the_end"
        ]
    );
}

#[test]
fn the_login_packet_leaves_out_a_dimension_the_config_forbids() {
    let (mut server, _, _) = arrive();
    server.config.allow_nether = false;
    server.config.allow_end = false;
    let link = newcomer(&mut server, "Bob");
    let info = join_info_of(link.take()).expect("a login packet");
    assert_eq!(names_of(&info), ["minecraft:overworld"]);
}

#[test]
fn the_login_packet_lists_a_loaded_dimension_even_when_forbidden() {
    let (mut server, id, _) = arrive();
    enter_end(&mut server, id);
    server.config.allow_nether = false;
    server.config.allow_end = false;
    let link = newcomer(&mut server, "Bob");
    let info = join_info_of(link.take()).expect("a login packet");
    assert_eq!(
        names_of(&info),
        ["minecraft:overworld", "minecraft:the_end"]
    );
}

#[test]
fn the_login_packet_carries_the_portal_cooldown_of_the_player() {
    let (mut server, id, _) = arrive();
    let player = server.players.get_mut(&id).expect("the player");
    player.portal_cooldown = 137;
    let player = &server.players[&id];
    assert_eq!(server.spawn_info(player).portal_cooldown, 137);
}
