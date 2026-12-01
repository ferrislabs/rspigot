use std::collections::BTreeMap;

use crate::{ArgumentKind, CommandArgument, CommandSpec};

pub const BUILTIN_OWNER: u64 = 0;
pub const GLIST_PERMISSION: &str = "rspigot.command.glist";
pub const SEND_PERMISSION: &str = "rspigot.command.send";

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
