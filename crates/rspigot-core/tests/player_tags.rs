mod common;

use common::*;
use rspigot_core::events::{Inbound, PlayerInput};

fn say(s: &mut Scene, player: &Player, line: &str) -> Vec<String> {
    s.server.handle(Inbound::Input {
        player: player.id,
        input: PlayerInput::Command(line.to_owned()),
    });
    s.server.deliver();
    system_texts(player)
}

#[test]
fn a_player_tag_survives_leaving_and_joining_again() {
    let (mut s, _saves) = saving_scene(&["Alice"], Vec::new());
    let alice = s.players[0].clone();
    s.server.handle(Inbound::Console("op Alice".to_owned()));
    s.server.deliver();
    alice.link.take();
    let added = say(&mut s, &alice, "tag Alice add x");
    assert_eq!(added, ["commands.tag.add.success.single x Alice"]);
    s.server.handle(leave_of(&alice));
    s.server.deliver();
    let back = join(&mut s.server, "Alice");
    s.server.deliver();
    back.link.take();
    let listed = say(&mut s, &back, "tag Alice list");
    assert!(
        listed
            .iter()
            .any(|t| t.contains("commands.tag.list.single.success")),
        "{listed:?}"
    );
}
