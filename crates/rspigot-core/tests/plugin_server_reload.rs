mod common;

use common::*;
use rspigot_core::admin::AdminLists;
use rspigot_core::config::{GameConfig, PluginSettings};
use rspigot_core::events::Inbound;
use rspigot_core::plugins::events::{ServerLoad, ServerLoadType};
use rspigot_core::plugins::{EventKind, EventPayload};
use rspigot_core::reload::ReloadData;

fn reload(config: Option<GameConfig>) -> Vec<EventPayload> {
    let mut server = server(PluginSettings::default());
    let plugin = connect_with(
        &mut server,
        1,
        "tester",
        vec![observe(1, EventKind::ServerLoad)],
    );
    server.handle(Inbound::Reload(Box::new(ReloadData {
        admin: AdminLists::default(),
        config,
        permissions: None,
    })));
    server.deliver();
    settled_for(&plugin, EventKind::ServerLoad)
        .into_iter()
        .map(|event| event.payload)
        .collect()
}

#[test]
fn a_full_reload_fires_the_server_load_with_the_reload_type() {
    assert_eq!(
        reload(Some(GameConfig::default())),
        [EventPayload::ServerLoad(ServerLoad {
            load_type: ServerLoadType::Reload
        })]
    );
}

#[test]
fn a_whitelist_reload_fires_nothing() {
    assert_eq!(reload(None), []);
}
