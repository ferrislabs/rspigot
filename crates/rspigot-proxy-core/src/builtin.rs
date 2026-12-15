use std::collections::BTreeMap;

use crate::{ArgumentKind, CommandArgument, CommandSpec};

pub const BUILTIN_OWNER: u64 = 0;
pub const GLIST_PERMISSION: &str = "rspigot.command.glist";
pub const SEND_PERMISSION: &str = "rspigot.command.send";
pub const END_PERMISSION: &str = "bungeecord.command.end";
pub const IP_PERMISSION: &str = "bungeecord.command.ip";
pub const ALERT_PERMISSION: &str = "bungeecord.command.alert";
pub const ALERTRAW_PERMISSION: &str = "bungeecord.command.alertraw";
pub const FIND_PERMISSION: &str = "bungeecord.command.find";
pub const RELOAD_PERMISSION: &str = "bungeecord.command.reload";
pub const PERMS_PERMISSION: &str = "bungeecord.command.perms";
const ALERT_PREFIX: &str = "§8[§4Alert§8]§r ";
const HEADLESS_MARKER: &str = "&h";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdminCommands {
    pub end: bool,
    pub ip: bool,
    pub alert: bool,
    pub alertraw: bool,
    pub find: bool,
    pub greload: bool,
    pub perms: bool,
    pub bungee: bool,
}

impl AdminCommands {
    pub fn all() -> Self {
        Self {
            end: true,
            ip: true,
            alert: true,
            alertraw: true,
            find: true,
            greload: true,
            perms: true,
            bungee: true,
        }
    }

    pub fn none() -> Self {
        Self {
            end: false,
            ip: false,
            alert: false,
            alertraw: false,
            find: false,
            greload: false,
            perms: false,
            bungee: false,
        }
    }

    pub fn specs(&self) -> Vec<CommandSpec> {
        let player = || vec![argument("player", ArgumentKind::Player, false)];
        let message = |name: &str| vec![argument(name, ArgumentKind::GreedyText, false)];
        let enabled = [
            (
                self.end,
                "end",
                Some(END_PERMISSION),
                vec![argument("message", ArgumentKind::GreedyText, true)],
            ),
            (self.ip, "ip", Some(IP_PERMISSION), player()),
            (
                self.alert,
                "alert",
                Some(ALERT_PERMISSION),
                message("message"),
            ),
            (
                self.alertraw,
                "alertraw",
                Some(ALERTRAW_PERMISSION),
                message("json"),
            ),
            (self.find, "find", Some(FIND_PERMISSION), player()),
            (self.greload, "greload", Some(RELOAD_PERMISSION), Vec::new()),
            (self.perms, "perms", Some(PERMS_PERMISSION), Vec::new()),
            (self.bungee, "bungee", None, Vec::new()),
        ];
        enabled
            .into_iter()
            .filter(|(on, ..)| *on)
            .map(|(_, name, permission, arguments)| spec(name, permission, arguments))
            .collect()
    }
}

impl Default for AdminCommands {
    fn default() -> Self {
        Self::all()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinCommands {
    pub server: bool,
    pub glist: bool,
    pub send: bool,
}

impl BuiltinCommands {
    pub fn all() -> Self {
        Self {
            server: true,
            glist: true,
            send: true,
        }
    }

    pub fn none() -> Self {
        Self {
            server: false,
            glist: false,
            send: false,
        }
    }

    pub fn specs(&self) -> Vec<CommandSpec> {
        let mut specs = Vec::new();
        if self.server {
            specs.push(spec(
                "server",
                None,
                vec![argument("server", ArgumentKind::Server, true)],
            ));
        }
        if self.glist {
            specs.push(spec("glist", Some(GLIST_PERMISSION), Vec::new()));
        }
        if self.send {
            specs.push(spec(
                "send",
                Some(SEND_PERMISSION),
                vec![
                    argument("target", ArgumentKind::Player, false),
                    argument("server", ArgumentKind::Server, false),
                ],
            ));
        }
        specs
    }
}

impl Default for BuiltinCommands {
    fn default() -> Self {
        Self::all()
    }
}

fn spec(name: &str, permission: Option<&str>, arguments: Vec<CommandArgument>) -> CommandSpec {
    CommandSpec {
        name: name.to_owned(),
        aliases: Vec::new(),
        permission: permission.map(str::to_owned),
        arguments,
    }
}

fn argument(name: &str, kind: ArgumentKind, optional: bool) -> CommandArgument {
    CommandArgument {
        name: name.to_owned(),
        kind,
        optional,
        choices: Vec::new(),
    }
}

pub fn server_list_message(current: &str, servers: &[String]) -> String {
    let mut sorted: Vec<&str> = servers.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    format!(
        "You are connected to {current}. Servers: {}",
        sorted.join(", ")
    )
}

pub fn unknown_server(name: &str) -> String {
    format!("Unknown server: {name}")
}

pub fn already_connected(name: &str) -> String {
    format!("You are already connected to {name}.")
}

pub fn unreachable(name: &str) -> String {
    format!("Could not connect to {name}.")
}

pub fn unknown_player(name: &str) -> String {
    format!("Unknown player: {name}")
}

pub fn send_usage() -> String {
    "Usage: /send <player|all|current> <server>".to_owned()
}

pub fn sending(count: usize, server: &str) -> String {
    format!("Sending {count} player(s) to {server}.")
}

pub fn username_needed() -> String {
    "§cPlease follow this command by a username.".to_owned()
}

pub fn user_not_online() -> String {
    "§cThat user is not online.".to_owned()
}

pub fn message_needed() -> String {
    "§cYou must supply a message.".to_owned()
}

pub fn ip_message(name: &str, address: &str) -> String {
    format!("§9IP of {name} is {address}")
}

pub fn online_at_message(name: &str, server: &str) -> String {
    format!("§a{name} §ris online at {server}")
}

pub fn alert_message(arguments: &[String]) -> Option<String> {
    let joined = arguments.join(" ");
    if joined.trim().is_empty() {
        return None;
    }
    let headless = joined
        .get(..HEADLESS_MARKER.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(HEADLESS_MARKER));
    Some(if headless {
        joined[HEADLESS_MARKER.len()..].to_owned()
    } else {
        format!("{ALERT_PREFIX}{joined}")
    })
}

pub fn perms_messages(granted: &[String]) -> Vec<String> {
    let mut lines = vec!["§6You have the following permissions:".to_owned()];
    lines.extend(granted.iter().map(|node| format!("§9- {node}")));
    lines
}

pub fn reload_started() -> String {
    "§l§cThe proxy configuration is being reloaded.".to_owned()
}

pub fn version_message(version: &str) -> String {
    format!("§9This server is running rspigot-proxy version {version}.")
}

pub fn glist_message(by_server: &BTreeMap<String, Vec<String>>, total: usize) -> String {
    let mut lines: Vec<String> = by_server
        .iter()
        .filter(|(_, players)| !players.is_empty())
        .map(|(server, players)| format!("[{server}] ({}): {}", players.len(), players.join(", ")))
        .collect();
    lines.push(format!("Total players online: {total}"));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::ArgumentKind;

    fn names(specs: &[CommandSpec]) -> Vec<&str> {
        specs.iter().map(|spec| spec.name.as_str()).collect()
    }

    #[test]
    fn glist_lists_each_occupied_server_and_the_total() {
        let by_server = BTreeMap::from([
            ("game".to_owned(), vec!["Bob".to_owned()]),
            (
                "lobby".to_owned(),
                vec!["Alex".to_owned(), "Steve".to_owned()],
            ),
        ]);
        assert_eq!(
            glist_message(&by_server, 3),
            "[game] (1): Bob\n[lobby] (2): Alex, Steve\nTotal players online: 3"
        );
        assert_eq!(
            glist_message(&BTreeMap::new(), 0),
            "Total players online: 0"
        );
    }

    #[test]
    fn the_server_list_names_the_current_server_and_sorts_the_rest() {
        assert_eq!(
            server_list_message("lobby", &["lobby".to_owned(), "game".to_owned()]),
            "You are connected to lobby. Servers: game, lobby"
        );
    }

    #[test]
    fn the_fixed_messages_match_the_spec() {
        assert_eq!(unknown_server("nope"), "Unknown server: nope");
        assert_eq!(
            already_connected("lobby"),
            "You are already connected to lobby."
        );
        assert_eq!(unreachable("lobby"), "Could not connect to lobby.");
        assert_eq!(unknown_player("Bob"), "Unknown player: Bob");
        assert_eq!(send_usage(), "Usage: /send <player|all|current> <server>");
        assert_eq!(sending(2, "game"), "Sending 2 player(s) to game.");
    }

    #[test]
    fn admin_specs_use_the_bungeecord_permission_names() {
        let specs = AdminCommands::all().specs();
        let pairs: Vec<(&str, Option<&str>)> = specs
            .iter()
            .map(|spec| (spec.name.as_str(), spec.permission.as_deref()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("end", Some("bungeecord.command.end")),
                ("ip", Some("bungeecord.command.ip")),
                ("alert", Some("bungeecord.command.alert")),
                ("alertraw", Some("bungeecord.command.alertraw")),
                ("find", Some("bungeecord.command.find")),
                ("greload", Some("bungeecord.command.reload")),
                ("perms", Some("bungeecord.command.perms")),
                ("bungee", None),
            ]
        );
        assert!(AdminCommands::none().specs().is_empty());
        let only_ip = AdminCommands {
            ip: true,
            ..AdminCommands::none()
        };
        assert_eq!(names(&only_ip.specs()), ["ip"]);
    }

    #[test]
    fn an_alert_gets_the_prefix_unless_it_starts_with_the_headless_marker() {
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            alert_message(&words("maintenance soon")).as_deref(),
            Some("§8[§4Alert§8]§r maintenance soon")
        );
        assert_eq!(
            alert_message(&words("&Hplain words")).as_deref(),
            Some("plain words")
        );
        assert_eq!(alert_message(&[]), None);
    }

    #[test]
    fn the_admin_messages_match_bungeecord() {
        assert_eq!(ip_message("Bob", "1.2.3.4:5"), "§9IP of Bob is 1.2.3.4:5");
        assert_eq!(
            online_at_message("Bob", "lobby"),
            "§aBob §ris online at lobby"
        );
        assert_eq!(
            perms_messages(&["a.b".to_owned()]),
            ["§6You have the following permissions:", "§9- a.b"]
        );
    }

    #[test]
    fn specs_follow_the_enabled_commands() {
        assert_eq!(
            names(&BuiltinCommands::all().specs()),
            ["server", "glist", "send"]
        );
        assert!(BuiltinCommands::none().specs().is_empty());
        let only_send = BuiltinCommands {
            send: true,
            ..BuiltinCommands::none()
        };
        assert_eq!(names(&only_send.specs()), ["send"]);
        assert_eq!(BuiltinCommands::default(), BuiltinCommands::all());
    }

    #[test]
    fn specs_carry_permissions_and_arguments() {
        let specs = BuiltinCommands::all().specs();
        assert_eq!(specs[0].permission, None);
        assert!(specs[0].arguments[0].optional);
        assert_eq!(specs[0].arguments[0].kind, ArgumentKind::Server);
        assert_eq!(specs[1].permission.as_deref(), Some(GLIST_PERMISSION));
        assert!(specs[1].arguments.is_empty());
        assert_eq!(specs[2].permission.as_deref(), Some(SEND_PERMISSION));
        assert_eq!(specs[2].arguments[0].kind, ArgumentKind::Player);
        assert_eq!(specs[2].arguments[1].kind, ArgumentKind::Server);
        assert_eq!(BUILTIN_OWNER, 0);
    }
}
