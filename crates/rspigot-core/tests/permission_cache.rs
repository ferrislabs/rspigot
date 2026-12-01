mod common;

use common::*;
use rspigot_core::admin::{AdminLists, ListEntry};
use rspigot_core::events::Inbound;
use rspigot_core::management::{
    ListAction, ManagementCall, ManagementReply, ManagementRequest, OperatorRequest, PlayerRef,
};
use rspigot_core::permissions::{NodeDefault, Permissions};
use rspigot_core::plugins::{FromPlugin, PlayerOrder, PluginIntro};
use rspigot_core::reload::ReloadData;
use rspigot_core::server::Server;
use std::sync::Arc;

fn table() -> Permissions {
    Permissions::default()
        .with_group("default", &[], &[])
        .with_group("vip", &["kit.use"], &[])
        .with_group("staff", &["kit.admin"], &[])
        .with_node("only.players", NodeDefault::NotOp, "", &[])
        .with_node("only.ops", NodeDefault::Op, "", &[])
        .with_player("Vera", &["vip"])
}

fn read(server: &Server<Link>, player: &Player) -> Vec<String> {
    server
        .rights_of(player.id)
        .expect("online")
        .nodes()
        .to_vec()
}

fn warm(server: &Server<Link>, player: &Player) -> Vec<String> {
    read(server, player);
    read(server, player)
}

fn plugin_server() -> (Server<Link>, Player, Mailbox) {
    let mut server = server(Default::default()).with_permissions(table());
    let plugin = Mailbox::default();
    server.handle(Inbound::PluginConnected {
        connection: 1,
        intro: PluginIntro {
            name: "market".to_owned(),
            version: "1.0.0".to_owned(),
            handlers: Vec::new(),
            commands: Vec::new(),
        },
        outbox: Box::new(plugin.clone()),
    });
    let steve = arrive(&mut server, "Steve");
    (server, steve, plugin)
}

fn act(server: &mut Server<Link>, steve: &Player, order: PlayerOrder) {
    common::order(server, 1, FromPlugin::Order(to(steve, order)));
}

fn grant(node: &str, value: bool) -> PlayerOrder {
    PlayerOrder::SetPermission {
        node: node.to_owned(),
        value,
    }
}

#[test]
fn two_reads_without_change_share_the_same_allocation() {
    let mut server = server(Default::default()).with_permissions(table());
    let steve = arrive(&mut server, "Steve");
    let first = server.rights_of(steve.id).expect("online").shared();
    let second = server.rights_of(steve.id).expect("online").shared();
    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn op_and_deop_change_the_cached_rights() {
    let mut server = server(Default::default()).with_permissions(table());
    let steve = arrive(&mut server, "Steve");
    assert!(warm(&server, &steve).contains(&"only.players".to_owned()));
    server.handle(Inbound::Console("op Steve".to_owned()));
    let opped = warm(&server, &steve);
    assert!(!opped.contains(&"only.players".to_owned()));
    assert_eq!(opped, ["*"]);
    server.handle(Inbound::Console("deop Steve".to_owned()));
    let back = read(&server, &steve);
    assert!(back.contains(&"only.players".to_owned()));
    assert!(!back.contains(&"*".to_owned()));
}

#[test]
fn a_reload_with_new_operators_changes_the_cached_rights() {
    let mut server = server(Default::default()).with_permissions(table());
    let steve = arrive(&mut server, "Steve");
    assert!(!warm(&server, &steve).contains(&"only.ops".to_owned()));
    server.handle(Inbound::Reload(Box::new(ReloadData {
        admin: AdminLists {
            operators: vec![ListEntry::named("Steve").operator(1)],
            ..AdminLists::default()
        },
        config: Some(Default::default()),
        permissions: None,
    })));
    assert!(read(&server, &steve).contains(&"only.ops".to_owned()));
}

fn manage(server: &mut Server<Link>, request: ManagementRequest) -> ManagementReply {
    let (reply, answer) = crossbeam_channel::bounded(1);
    server.handle(Inbound::Management(ManagementCall { request, reply }));
    answer.recv().expect("answered")
}

fn make_op(server: &mut Server<Link>, level: u8) {
    manage(
        server,
        ManagementRequest::Operators(ListAction::Add(vec![OperatorRequest {
            player: PlayerRef::named("Steve"),
            level: Some(level),
            bypasses_player_limit: None,
        }])),
    );
}

#[test]
fn the_management_protocol_changing_an_op_level_changes_the_cached_rights() {
    let mut server = server(Default::default()).with_permissions(table());
    let steve = arrive(&mut server, "Steve");
    make_op(&mut server, 4);
    assert_eq!(warm(&server, &steve), ["*"]);
    make_op(&mut server, 1);
    let lowered = warm(&server, &steve);
    assert!(lowered.contains(&"only.ops".to_owned()));
    assert!(!lowered.contains(&"*".to_owned()));
    manage(
        &mut server,
        ManagementRequest::Operators(ListAction::Remove(vec![PlayerRef::named("Steve")])),
    );
    let removed = read(&server, &steve);
    assert!(!removed.contains(&"only.ops".to_owned()));
    assert!(removed.contains(&"only.players".to_owned()));
}

#[test]
fn a_reloaded_permissions_table_changes_the_cached_rights() {
    let mut server = server(Default::default()).with_permissions(table());
    let vera = arrive(&mut server, "Vera");
    assert!(warm(&server, &vera).contains(&"kit.use".to_owned()));
    let changed = Permissions::default().with_group("vip", &["kit.other"], &[]);
    server.handle(Inbound::Reload(Box::new(ReloadData {
        admin: AdminLists::default(),
        config: None,
        permissions: Some(changed.with_player("Vera", &["vip"])),
    })));
    let after = read(&server, &vera);
    assert!(!after.contains(&"kit.use".to_owned()));
    assert!(after.contains(&"kit.other".to_owned()));
}

#[test]
fn a_set_permission_order_changes_the_cached_rights() {
    let (mut server, steve, _plugin) = plugin_server();
    assert!(!warm(&server, &steve).contains(&"kit.x".to_owned()));
    act(&mut server, &steve, grant("kit.x", true));
    assert!(read(&server, &steve).contains(&"kit.x".to_owned()));
}

#[test]
fn an_unset_permission_order_changes_the_cached_rights() {
    let (mut server, steve, _plugin) = plugin_server();
    act(&mut server, &steve, grant("kit.x", true));
    assert!(warm(&server, &steve).contains(&"kit.x".to_owned()));
    act(
        &mut server,
        &steve,
        PlayerOrder::UnsetPermission("kit.x".to_owned()),
    );
    assert!(!read(&server, &steve).contains(&"kit.x".to_owned()));
}

#[test]
fn an_add_group_order_changes_the_cached_rights() {
    let (mut server, steve, _plugin) = plugin_server();
    assert!(!warm(&server, &steve).contains(&"kit.admin".to_owned()));
    act(
        &mut server,
        &steve,
        PlayerOrder::AddGroup("staff".to_owned()),
    );
    assert!(read(&server, &steve).contains(&"kit.admin".to_owned()));
}

#[test]
fn a_remove_group_order_changes_the_cached_rights() {
    let (mut server, steve, _plugin) = plugin_server();
    act(
        &mut server,
        &steve,
        PlayerOrder::AddGroup("staff".to_owned()),
    );
    assert!(warm(&server, &steve).contains(&"kit.admin".to_owned()));
    act(
        &mut server,
        &steve,
        PlayerOrder::RemoveGroup("staff".to_owned()),
    );
    assert!(!read(&server, &steve).contains(&"kit.admin".to_owned()));
}

#[test]
fn a_disconnecting_plugin_takes_its_grants_out_of_the_cached_rights() {
    let (mut server, steve, _plugin) = plugin_server();
    act(&mut server, &steve, grant("kit.x", true));
    assert!(warm(&server, &steve).contains(&"kit.x".to_owned()));
    server.handle(Inbound::PluginDisconnected { connection: 1 });
    assert!(!read(&server, &steve).contains(&"kit.x".to_owned()));
}

#[test]
fn a_replaced_plugin_takes_its_grants_out_of_the_cached_rights() {
    let (mut server, steve, _plugin) = plugin_server();
    act(&mut server, &steve, grant("kit.x", true));
    assert!(warm(&server, &steve).contains(&"kit.x".to_owned()));
    server.handle(Inbound::PluginConnected {
        connection: 2,
        intro: PluginIntro {
            name: "market".to_owned(),
            version: "1.0.1".to_owned(),
            handlers: Vec::new(),
            commands: Vec::new(),
        },
        outbox: Box::new(Mailbox::default()),
    });
    assert!(!read(&server, &steve).contains(&"kit.x".to_owned()));
}

struct Model {
    table: Permissions,
    level: u8,
    nodes: Vec<(String, bool)>,
    groups: Vec<String>,
}

impl Model {
    fn expected(&self, steve: &Player) -> Vec<String> {
        let groups: Vec<&str> = self.groups.iter().map(String::as_str).collect();
        self.table
            .rights_with(steve.id, "Steve", self.level, &groups)
            .extended(self.nodes.iter().map(|(node, value)| {
                if *value {
                    node.clone()
                } else {
                    format!("-{node}")
                }
            }))
            .nodes()
            .to_vec()
    }

    fn set(&mut self, node: &str, value: bool) {
        self.nodes.retain(|(known, _)| known != node);
        self.nodes.push((node.to_owned(), value));
    }

    fn unset(&mut self, node: &str) {
        self.nodes.retain(|(known, _)| known != node);
    }

    fn add_group(&mut self, group: &str) {
        self.groups.retain(|known| known != group);
        self.groups.push(group.to_owned());
    }

    fn remove_group(&mut self, group: &str) {
        self.groups.retain(|known| known != group);
    }
}

#[test]
fn the_cached_rights_always_equal_an_uncached_computation_after_any_mutation() {
    let (mut server, steve, _plugin) = plugin_server();
    let mut model = Model {
        table: table(),
        level: 0,
        nodes: Vec::new(),
        groups: Vec::new(),
    };
    let check = |server: &Server<Link>, model: &Model, step: &str| {
        let expected = model.expected(&steve);
        assert_eq!(read(server, &steve), expected, "after {step}");
        assert_eq!(read(server, &steve), expected, "cached after {step}");
    };
    check(&server, &model, "arrival");

    act(&mut server, &steve, grant("kit.x", true));
    model.set("kit.x", true);
    check(&server, &model, "set kit.x");

    act(
        &mut server,
        &steve,
        PlayerOrder::AddGroup("staff".to_owned()),
    );
    model.add_group("staff");
    check(&server, &model, "add staff");

    act(&mut server, &steve, grant("kit.y", false));
    model.set("kit.y", false);
    check(&server, &model, "set -kit.y");

    act(&mut server, &steve, grant("kit.x", true));
    model.set("kit.x", true);
    check(&server, &model, "set kit.x again");

    act(&mut server, &steve, PlayerOrder::AddGroup("vip".to_owned()));
    model.add_group("vip");
    check(&server, &model, "add vip");

    act(
        &mut server,
        &steve,
        PlayerOrder::AddGroup("staff".to_owned()),
    );
    model.add_group("staff");
    check(&server, &model, "add staff again");

    server.handle(Inbound::Console("op Steve".to_owned()));
    model.level = 4;
    check(&server, &model, "op");

    act(
        &mut server,
        &steve,
        PlayerOrder::UnsetPermission("kit.x".to_owned()),
    );
    model.unset("kit.x");
    check(&server, &model, "unset kit.x while op");

    server.handle(Inbound::Console("deop Steve".to_owned()));
    model.level = 0;
    check(&server, &model, "deop");

    let changed = Permissions::default()
        .with_group("default", &[], &[])
        .with_group("vip", &["kit.other"], &[])
        .with_group("staff", &["kit.root"], &[])
        .with_node("only.players", NodeDefault::NotOp, "", &[]);
    server.handle(Inbound::Reload(Box::new(ReloadData {
        admin: AdminLists::default(),
        config: None,
        permissions: Some(changed.clone()),
    })));
    model.table = changed;
    check(&server, &model, "reload");

    act(
        &mut server,
        &steve,
        PlayerOrder::RemoveGroup("staff".to_owned()),
    );
    model.remove_group("staff");
    check(&server, &model, "remove staff");

    act(&mut server, &steve, grant("kit.z", true));
    model.set("kit.z", true);
    check(&server, &model, "set kit.z");

    server.handle(Inbound::PluginDisconnected { connection: 1 });
    model.nodes.clear();
    model.groups.clear();
    check(&server, &model, "plugin disconnect");
}
