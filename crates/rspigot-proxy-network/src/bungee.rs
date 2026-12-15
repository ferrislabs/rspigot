use std::net::SocketAddr;

use rspigot_domain::text_nbt::{component_from_tag, component_to_tag};
use rspigot_nbt::{Compound, Tag};
use rspigot_protocol::types::Text;
use serde_json::Value;
use uuid::Uuid;

use crate::forwarding::ForwardedPlayer;
use crate::shared::{Command, Queued, State};
use crate::text;

pub(crate) const CHANNEL: &str = "bungeecord:main";
pub(crate) const LEGACY_CHANNEL: &str = "BungeeCord";
const ALL: &str = "ALL";
const LIST_SEPARATOR: &str = ", ";
pub(crate) const MAX_QUEUED_PER_SERVER: usize = 128;
const ONLINE: &str = "ONLINE";

pub(crate) fn is_channel(name: &str) -> bool {
    name == CHANNEL || name == LEGACY_CHANNEL
}

struct Input<'a>(&'a [u8]);

impl Input<'_> {
    fn take(&mut self, len: usize) -> Option<&[u8]> {
        let (head, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(head)
    }

    fn short_bytes(&mut self) -> Option<Vec<u8>> {
        let len = i16::from_be_bytes(self.take(2)?.try_into().ok()?);
        Some(self.take(usize::try_from(len).ok()?)?.to_vec())
    }

    fn utf(&mut self) -> Option<String> {
        let len = u16::from_be_bytes(self.take(2)?.try_into().ok()?);
        decode_modified_utf8(self.take(usize::from(len))?)
    }
}

fn decode_modified_utf8(bytes: &[u8]) -> Option<String> {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = u16::from(bytes[index]);
        let continuation = |at: usize| -> Option<u16> {
            let byte = *bytes.get(at)?;
            (byte & 0xC0 == 0x80).then_some(u16::from(byte & 0x3F))
        };
        match first {
            0x00..=0x7F => {
                units.push(first);
                index += 1;
            }
            0xC0..=0xDF => {
                units.push(((first & 0x1F) << 6) | continuation(index + 1)?);
                index += 2;
            }
            0xE0..=0xEF => {
                let value = ((first & 0x0F) << 12)
                    | (continuation(index + 1)? << 6)
                    | continuation(index + 2)?;
                units.push(value);
                index += 3;
            }
            _ => return None,
        }
    }
    String::from_utf16(&units).ok()
}

fn write_utf(out: &mut Vec<u8>, value: &str) -> Option<()> {
    let mut encoded = Vec::with_capacity(value.len());
    for unit in value.encode_utf16() {
        match unit {
            0x0001..=0x007F => encoded.push(unit as u8),
            0x0000 | 0x0080..=0x07FF => {
                encoded.push(0xC0 | (unit >> 6) as u8);
                encoded.push(0x80 | (unit & 0x3F) as u8);
            }
            _ => {
                encoded.push(0xE0 | (unit >> 12) as u8);
                encoded.push(0x80 | ((unit >> 6) & 0x3F) as u8);
                encoded.push(0x80 | (unit & 0x3F) as u8);
            }
        }
    }
    let len = u16::try_from(encoded.len()).ok()?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&encoded);
    Some(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request {
    Connect(String),
    ConnectOther(String, String),
    Ip,
    IpOther(String),
    PlayerCount(String),
    PlayerList(String),
    GetServers,
    GetServer,
    GetPlayerServer(String),
    Uuid,
    UuidOther(String),
    ServerIp(String),
    Message(String, String),
    MessageRaw(String, String),
    KickPlayer(String, String),
    KickPlayerRaw(String, String),
    Forward(String, String, Vec<u8>),
    ForwardToPlayer(String, String, Vec<u8>),
}

pub(crate) fn parse(data: &[u8]) -> Option<Request> {
    let mut input = Input(data);
    let request = match input.utf()?.as_str() {
        "Connect" => Request::Connect(input.utf()?),
        "ConnectOther" => Request::ConnectOther(input.utf()?, input.utf()?),
        "IP" => Request::Ip,
        "IPOther" => Request::IpOther(input.utf()?),
        "PlayerCount" => Request::PlayerCount(input.utf()?),
        "PlayerList" => Request::PlayerList(input.utf()?),
        "GetServers" => Request::GetServers,
        "GetServer" => Request::GetServer,
        "GetPlayerServer" => Request::GetPlayerServer(input.utf()?),
        "UUID" => Request::Uuid,
        "UUIDOther" => Request::UuidOther(input.utf()?),
        "ServerIP" => Request::ServerIp(input.utf()?),
        "Message" => Request::Message(input.utf()?, input.utf()?),
        "MessageRaw" => Request::MessageRaw(input.utf()?, input.utf()?),
        "KickPlayer" => Request::KickPlayer(input.utf()?, input.utf()?),
        "KickPlayerRaw" => Request::KickPlayerRaw(input.utf()?, input.utf()?),
        "Forward" => Request::Forward(input.utf()?, input.utf()?, input.short_bytes()?),
        "ForwardToPlayer" => {
            Request::ForwardToPlayer(input.utf()?, input.utf()?, input.short_bytes()?)
        }
        _ => return None,
    };
    Some(request)
}

fn json_to_tag(value: &Value) -> Option<Tag> {
    Some(match value {
        Value::Null => return None,
        Value::Bool(flag) => Tag::from(*flag),
        Value::Number(number) => match number.as_i64().and_then(|n| i32::try_from(n).ok()) {
            Some(int) => Tag::Int(int),
            None => Tag::Double(number.as_f64()?),
        },
        Value::String(text) => Tag::String(text.clone()),
        Value::Array(items) => Tag::List(items.iter().filter_map(json_to_tag).collect()),
        Value::Object(fields) => {
            let mut compound = Compound::new();
            for (key, value) in fields {
                if let Some(tag) = json_to_tag(value) {
                    compound.insert(key.clone(), tag);
                }
            }
            Tag::Compound(compound)
        }
    })
}

pub(crate) fn json_text(json: &str) -> Option<Text> {
    let value: Value = serde_json::from_str(json).ok()?;
    let component = component_from_tag(&json_to_tag(&value)?)?;
    Some(Text(component_to_tag(&component)))
}

pub(crate) struct Caller<'a> {
    pub channel: &'a str,
    pub player: &'a ForwardedPlayer,
    pub server: &'a str,
}

fn find<'a>(state: &'a State, name: &str) -> Option<(Uuid, &'a crate::shared::Handle)> {
    state
        .sessions
        .iter()
        .find(|(_, handle)| handle.name.eq_ignore_ascii_case(name))
        .map(|(id, handle)| (*id, handle))
}

fn csv(mut names: Vec<String>) -> String {
    names.sort_unstable();
    names.join(LIST_SEPARATOR)
}

pub(crate) fn enqueue(state: &mut State, server: &str, item: Queued) {
    let queue = state.pending.entry(server.to_owned()).or_default();
    if queue.len() >= MAX_QUEUED_PER_SERVER {
        queue.pop_front();
    }
    queue.push_back(item);
}

fn server_of(state: &State, id: Uuid) -> Option<&str> {
    state.roster.get(id)?.server.as_deref()
}

fn deliver_to_server(state: &mut State, server: &str, item: Queued, queue: bool) {
    let carrier = state
        .sessions
        .iter()
        .filter(|(id, _)| server_of(state, **id) == Some(server))
        .min_by_key(|(id, _)| **id)
        .map(|(_, handle)| handle.sender.clone());
    match carrier {
        Some(sender) => {
            let _ = sender.send(Command::ToBackend(item));
        }
        None if queue => enqueue(state, server, item),
        None => {}
    }
}

fn forwarded(channel: &str, data: &[u8]) -> Option<Vec<u8>> {
    let mut payload = Vec::new();
    write_utf(&mut payload, channel)?;
    payload.extend_from_slice(&i16::try_from(data.len()).ok()?.to_be_bytes());
    payload.extend_from_slice(data);
    Some(payload)
}

fn undashed(id: Uuid) -> String {
    id.simple().to_string()
}

fn for_targets(state: &State, target: &str, command: impl Fn() -> Command) {
    if target == ALL {
        for handle in state.sessions.values() {
            let _ = handle.sender.send(command());
        }
    } else if let Some((_, handle)) = find(state, target) {
        let _ = handle.sender.send(command());
    }
}

pub(crate) fn answer(state: &mut State, caller: &Caller, request: Request) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    match request {
        Request::Connect(name) => {
            if let (Some(server), Some(handle)) = (
                state.registry.get(&name),
                state.sessions.get(&caller.player.id),
            ) {
                let _ = handle.sender.send(Command::Switch { server });
            }
            return None;
        }
        Request::ConnectOther(player, name) => {
            if let (Some((_, handle)), Some(server)) =
                (find(state, &player), state.registry.get(&name))
            {
                let _ = handle.sender.send(Command::Switch { server });
            }
            return None;
        }
        Request::Forward(target, channel, data) => {
            let item = Queued {
                channel: caller.channel.to_owned(),
                data: forwarded(&channel, &data)?,
            };
            match target.as_str() {
                ALL | ONLINE => {
                    let queue = target == ALL;
                    let names: Vec<String> =
                        state.registry.servers().map(|server| server.name).collect();
                    for name in names.iter().filter(|name| *name != caller.server) {
                        deliver_to_server(state, name, item.clone(), queue);
                    }
                }
                named => {
                    if let Some(server) = state.registry.get(named) {
                        deliver_to_server(state, &server.name, item, true);
                    }
                }
            }
            return None;
        }
        Request::ForwardToPlayer(player, channel, data) => {
            if let Some((_, handle)) = find(state, &player) {
                let item = Queued {
                    channel: caller.channel.to_owned(),
                    data: forwarded(&channel, &data)?,
                };
                let _ = handle.sender.send(Command::ToBackend(item));
            }
            return None;
        }
        Request::Ip => {
            write_utf(&mut out, "IP")?;
            write_utf(&mut out, &caller.player.address.to_string())?;
            out.extend_from_slice(&i32::from(caller.player.port).to_be_bytes());
        }
        Request::IpOther(name) => {
            let (_, handle) = find(state, &name)?;
            write_utf(&mut out, "IPOther")?;
            write_utf(&mut out, &handle.name)?;
            write_utf(&mut out, &handle.address.to_string())?;
            out.extend_from_slice(&i32::from(handle.port).to_be_bytes());
        }
        Request::PlayerCount(target) => {
            write_utf(&mut out, "PlayerCount")?;
            if target == ALL {
                write_utf(&mut out, ALL)?;
                out.extend_from_slice(&i32::try_from(state.roster.online()).ok()?.to_be_bytes());
            } else if let Some(server) = state.registry.get(&target) {
                write_utf(&mut out, &server.name)?;
                let count = state.roster.on_server(&server.name);
                out.extend_from_slice(&i32::try_from(count).ok()?.to_be_bytes());
            }
        }
        Request::PlayerList(target) => {
            write_utf(&mut out, "PlayerList")?;
            if target == ALL {
                write_utf(&mut out, ALL)?;
                let names = state
                    .sessions
                    .values()
                    .map(|handle| handle.name.clone())
                    .collect();
                write_utf(&mut out, &csv(names))?;
            } else if let Some(server) = state.registry.get(&target) {
                write_utf(&mut out, &server.name)?;
                let names = state
                    .roster
                    .players_by_server()
                    .remove(&server.name)
                    .unwrap_or_default();
                write_utf(&mut out, &csv(names))?;
            }
        }
        Request::GetServers => {
            write_utf(&mut out, "GetServers")?;
            let names = state.registry.servers().map(|server| server.name).collect();
            write_utf(&mut out, &csv(names))?;
        }
        Request::GetServer => {
            write_utf(&mut out, "GetServer")?;
            write_utf(&mut out, caller.server)?;
        }
        Request::GetPlayerServer(name) => {
            write_utf(&mut out, "GetPlayerServer")?;
            write_utf(&mut out, &name)?;
            let server = find(state, &name)
                .and_then(|(id, _)| state.roster.get(id))
                .and_then(|presence| presence.server.as_deref())
                .unwrap_or_default();
            write_utf(&mut out, server)?;
        }
        Request::Uuid => {
            write_utf(&mut out, "UUID")?;
            write_utf(&mut out, &undashed(caller.player.id))?;
        }
        Request::UuidOther(name) => {
            let (id, handle) = find(state, &name)?;
            write_utf(&mut out, "UUIDOther")?;
            write_utf(&mut out, &handle.name)?;
            write_utf(&mut out, &undashed(id))?;
        }
        Request::ServerIp(name) => {
            let server = state.registry.get(&name)?;
            let address: SocketAddr = server.address.parse().ok()?;
            write_utf(&mut out, "ServerIP")?;
            write_utf(&mut out, &server.name)?;
            write_utf(&mut out, &address.ip().to_string())?;
            out.extend_from_slice(&address.port().to_be_bytes());
        }
        Request::Message(target, message) => {
            let text = text::legacy(&message);
            for_targets(state, &target, || Command::Message(text.clone()));
            return None;
        }
        Request::MessageRaw(target, json) => {
            if let Some(text) = json_text(&json) {
                for_targets(state, &target, || Command::Message(text.clone()));
            }
            return None;
        }
        Request::KickPlayer(target, reason) => {
            if let Some((_, handle)) = find(state, &target) {
                let _ = handle.sender.send(Command::Kick(text::legacy(&reason)));
            }
            return None;
        }
        Request::KickPlayerRaw(target, json) => {
            if let (Some((_, handle)), Some(text)) = (find(state, &target), json_text(&json)) {
                let _ = handle.sender.send(Command::Kick(text));
            }
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::net::IpAddr;

    use rspigot_proxy_core::{CommandRegistry, Roster, ServerRegistry};
    use tokio::sync::mpsc;

    use super::*;
    use crate::shared::Handle;

    const CALLER_PORT: u16 = 40_001;
    const OTHER_PORT: u16 = 40_002;

    struct Fixture {
        state: State,
        inboxes: HashMap<String, mpsc::UnboundedReceiver<Command>>,
    }

    fn id_of(name: &str) -> Uuid {
        Uuid::from_u128(u128::from(name.as_bytes()[0]))
    }

    fn fixture(players: &[(&str, &str)]) -> Fixture {
        let servers: BTreeMap<String, String> = [
            ("lobby", "10.0.0.1:25565"),
            ("game", "game.internal:25565"),
            ("arena", "10.0.0.3:25565"),
        ]
        .into_iter()
        .map(|(name, address)| (name.to_owned(), address.to_owned()))
        .collect();
        let mut state = State {
            registry: ServerRegistry::new(servers, vec!["lobby".to_owned()]).unwrap(),
            roster: Roster::default(),
            commands: CommandRegistry::default(),
            permissions: HashMap::new(),
            sessions: HashMap::new(),
            pending: HashMap::new(),
        };
        let mut inboxes = HashMap::new();
        for (name, server) in players {
            let id = id_of(name);
            state.roster.login(id, name).unwrap();
            state.roster.connected(id, server);
            let (sender, receiver) = mpsc::unbounded_channel();
            state.sessions.insert(
                id,
                Handle {
                    address: "203.0.113.9".parse::<IpAddr>().unwrap(),
                    port: OTHER_PORT,
                    name: (*name).to_owned(),
                    sender,
                    listed: true,
                },
            );
            inboxes.insert((*name).to_owned(), receiver);
        }
        Fixture { state, inboxes }
    }

    fn caller(name: &str) -> ForwardedPlayer {
        ForwardedPlayer {
            address: "203.0.113.9".parse().unwrap(),
            port: CALLER_PORT,
            id: id_of(name),
            name: name.to_owned(),
            properties: Vec::new(),
        }
    }

    fn utf(parts: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for part in parts {
            write_utf(&mut out, part).unwrap();
        }
        out
    }

    fn ask(fixture: &mut Fixture, who: &str, server: &str, parts: &[&str]) -> Option<Vec<u8>> {
        let player = caller(who);
        let request = parse(&utf(parts))?;
        answer(
            &mut fixture.state,
            &Caller {
                channel: CHANNEL,
                player: &player,
                server,
            },
            request,
        )
    }

    fn two_players() -> Fixture {
        fixture(&[("Alex", "lobby"), ("Steve", "game")])
    }

    #[test]
    fn modified_utf8_round_trips_nul_and_supplementary_characters() {
        let text = "a\0é€\u{1F600}";
        let mut out = Vec::new();
        write_utf(&mut out, text).unwrap();
        assert_eq!(Input(&out).utf().as_deref(), Some(text));
        assert!(!out[2..].contains(&0));
    }

    #[test]
    fn unknown_and_truncated_requests_are_ignored() {
        assert_eq!(parse(&utf(&["Nope"])), None);
        assert_eq!(parse(&utf(&["Connect"])), None);
        assert_eq!(parse(&[0, 9, b'C']), None);
        assert_eq!(parse(&utf(&["Forward", "ALL", "x"])), None);
        let mut negative = utf(&["Forward", "ALL", "x"]);
        negative.extend_from_slice(&(-1i16).to_be_bytes());
        assert_eq!(parse(&negative), None);
    }

    #[test]
    fn connect_sends_the_caller_through_the_switch_command() {
        let mut fixture = two_players();
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["Connect", "game"]),
            None
        );
        let inbox = fixture.inboxes.get_mut("Alex").unwrap();
        assert!(matches!(
            inbox.try_recv(),
            Ok(Command::Switch { server }) if server.name == "game"
        ));
    }

    #[test]
    fn connect_to_an_unknown_server_does_nothing() {
        let mut fixture = two_players();
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["Connect", "nowhere"]),
            None
        );
        assert!(fixture.inboxes.get_mut("Alex").unwrap().try_recv().is_err());
    }

    #[test]
    fn connect_other_moves_the_named_player_only() {
        let mut fixture = two_players();
        ask(
            &mut fixture,
            "Alex",
            "lobby",
            &["ConnectOther", "steve", "lobby"],
        );
        assert!(matches!(
            fixture.inboxes.get_mut("Steve").unwrap().try_recv(),
            Ok(Command::Switch { server }) if server.name == "lobby"
        ));
        assert!(fixture.inboxes.get_mut("Alex").unwrap().try_recv().is_err());
        ask(
            &mut fixture,
            "Alex",
            "lobby",
            &["ConnectOther", "Ghost", "lobby"],
        );
        ask(
            &mut fixture,
            "Alex",
            "lobby",
            &["ConnectOther", "Steve", "nowhere"],
        );
        assert!(
            fixture
                .inboxes
                .get_mut("Steve")
                .unwrap()
                .try_recv()
                .is_err()
        );
    }

    #[test]
    fn ip_replies_with_the_address_and_a_port() {
        let mut fixture = two_players();
        let mut expected = utf(&["IP", "203.0.113.9"]);
        expected.extend_from_slice(&i32::from(CALLER_PORT).to_be_bytes());
        assert_eq!(ask(&mut fixture, "Alex", "lobby", &["IP"]), Some(expected));
        let mut other = utf(&["IPOther", "Steve", "203.0.113.9"]);
        other.extend_from_slice(&i32::from(OTHER_PORT).to_be_bytes());
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["IPOther", "steve"]),
            Some(other)
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["IPOther", "Ghost"]),
            None
        );
    }

    #[test]
    fn player_count_answers_for_all_one_server_and_an_unknown_one() {
        let mut fixture = two_players();
        let mut all = utf(&["PlayerCount", "ALL"]);
        all.extend_from_slice(&2i32.to_be_bytes());
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["PlayerCount", "ALL"]),
            Some(all)
        );
        let mut one = utf(&["PlayerCount", "game"]);
        one.extend_from_slice(&1i32.to_be_bytes());
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["PlayerCount", "game"]),
            Some(one)
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["PlayerCount", "nowhere"]),
            Some(utf(&["PlayerCount"]))
        );
    }

    #[test]
    fn player_list_is_a_comma_separated_name_list() {
        let mut fixture = two_players();
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["PlayerList", "ALL"]),
            Some(utf(&["PlayerList", "ALL", "Alex, Steve"]))
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["PlayerList", "game"]),
            Some(utf(&["PlayerList", "game", "Steve"]))
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["PlayerList", "nowhere"]),
            Some(utf(&["PlayerList"]))
        );
    }

    #[test]
    fn server_queries_name_the_servers_and_the_current_one() {
        let mut fixture = two_players();
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["GetServers"]),
            Some(utf(&["GetServers", "arena, game, lobby"]))
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["GetServer"]),
            Some(utf(&["GetServer", "lobby"]))
        );
    }

    #[test]
    fn get_player_server_answers_an_empty_name_for_a_missing_player() {
        let mut fixture = two_players();
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["GetPlayerServer", "Steve"]),
            Some(utf(&["GetPlayerServer", "Steve", "game"]))
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["GetPlayerServer", "Ghost"]),
            Some(utf(&["GetPlayerServer", "Ghost", ""]))
        );
    }

    #[test]
    fn uuid_replies_use_the_undashed_form() {
        let mut fixture = two_players();
        let alex = id_of("Alex").simple().to_string();
        let steve = id_of("Steve").simple().to_string();
        assert_eq!(alex.len(), 32);
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["UUID"]),
            Some(utf(&["UUID", &alex]))
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["UUIDOther", "Steve"]),
            Some(utf(&["UUIDOther", "Steve", &steve]))
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["UUIDOther", "Ghost"]),
            None
        );
    }

    #[test]
    fn server_ip_answers_only_for_a_resolved_address() {
        let mut fixture = two_players();
        let mut expected = utf(&["ServerIP", "lobby", "10.0.0.1"]);
        expected.extend_from_slice(&25565u16.to_be_bytes());
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["ServerIP", "lobby"]),
            Some(expected)
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["ServerIP", "game"]),
            None
        );
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["ServerIP", "nowhere"]),
            None
        );
    }

    #[test]
    fn message_reaches_one_player_or_everyone_and_never_answers() {
        let mut fixture = two_players();
        assert_eq!(
            ask(&mut fixture, "Alex", "lobby", &["Message", "Steve", "§ahi"]),
            None
        );
        assert!(matches!(
            fixture.inboxes.get_mut("Steve").unwrap().try_recv(),
            Ok(Command::Message(_))
        ));
        assert!(fixture.inboxes.get_mut("Alex").unwrap().try_recv().is_err());
        ask(&mut fixture, "Alex", "lobby", &["Message", "ALL", "hi"]);
        for name in ["Alex", "Steve"] {
            assert!(matches!(
                fixture.inboxes.get_mut(name).unwrap().try_recv(),
                Ok(Command::Message(_))
            ));
        }
    }

    #[test]
    fn message_raw_parses_json_and_drops_invalid_json() {
        let mut fixture = two_players();
        ask(
            &mut fixture,
            "Alex",
            "lobby",
            &["MessageRaw", "Steve", r#"{"text":"hello","color":"red"}"#],
        );
        let Ok(Command::Message(text)) = fixture.inboxes.get_mut("Steve").unwrap().try_recv()
        else {
            panic!("expected a message");
        };
        assert_eq!(text::to_legacy(&text), "§chello");
        ask(
            &mut fixture,
            "Alex",
            "lobby",
            &["MessageRaw", "Steve", "{broken"],
        );
        assert!(
            fixture
                .inboxes
                .get_mut("Steve")
                .unwrap()
                .try_recv()
                .is_err()
        );
    }

    #[test]
    fn kick_player_and_kick_player_raw_kick_the_named_player() {
        let mut fixture = two_players();
        assert_eq!(
            ask(
                &mut fixture,
                "Alex",
                "lobby",
                &["KickPlayer", "Steve", "bye"]
            ),
            None
        );
        assert!(matches!(
            fixture.inboxes.get_mut("Steve").unwrap().try_recv(),
            Ok(Command::Kick(_))
        ));
        ask(
            &mut fixture,
            "Alex",
            "lobby",
            &["KickPlayerRaw", "Steve", r#"["bye"]"#],
        );
        assert!(matches!(
            fixture.inboxes.get_mut("Steve").unwrap().try_recv(),
            Ok(Command::Kick(_))
        ));
        ask(
            &mut fixture,
            "Alex",
            "lobby",
            &["KickPlayer", "Ghost", "bye"],
        );
    }

    fn forward_request(subchannel: &str, target: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = utf(&[subchannel, target, "chat"]);
        out.extend_from_slice(&(payload.len() as i16).to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn expected_item(payload: &[u8]) -> Queued {
        let mut data = utf(&["chat"]);
        data.extend_from_slice(&(payload.len() as i16).to_be_bytes());
        data.extend_from_slice(payload);
        Queued {
            channel: CHANNEL.to_owned(),
            data,
        }
    }

    fn forward(
        fixture: &mut Fixture,
        who: &str,
        server: &str,
        subchannel: &str,
        target: &str,
        payload: &[u8],
    ) {
        let player = caller(who);
        let request = parse(&forward_request(subchannel, target, payload)).unwrap();
        let reply = answer(
            &mut fixture.state,
            &Caller {
                channel: CHANNEL,
                player: &player,
                server,
            },
            request,
        );
        assert_eq!(reply, None);
    }

    fn received(fixture: &mut Fixture, name: &str) -> Vec<Queued> {
        let mut items = Vec::new();
        while let Ok(command) = fixture.inboxes.get_mut(name).unwrap().try_recv() {
            if let Command::ToBackend(item) = command {
                items.push(item);
            }
        }
        items
    }

    #[test]
    fn forward_all_reaches_one_player_per_other_server_and_not_the_senders_server() {
        let mut fixture = fixture(&[("Alex", "lobby"), ("Steve", "game"), ("Bob", "game")]);
        forward(&mut fixture, "Alex", "lobby", "Forward", "ALL", b"hi");
        assert_eq!(received(&mut fixture, "Alex"), []);
        let steve = received(&mut fixture, "Steve");
        let bob = received(&mut fixture, "Bob");
        assert_eq!(steve.len() + bob.len(), 1);
        assert_eq!([steve, bob].concat(), [expected_item(b"hi")]);
    }

    #[test]
    fn forward_all_queues_for_a_server_without_players_and_online_does_not() {
        let mut fixture = fixture(&[("Alex", "lobby")]);
        forward(
            &mut fixture,
            "Alex",
            "lobby",
            "Forward",
            "ONLINE",
            b"skipped",
        );
        assert!(fixture.state.pending.is_empty());
        forward(&mut fixture, "Alex", "lobby", "Forward", "ALL", b"kept");
        let queued: Vec<Queued> = fixture.state.pending["game"].iter().cloned().collect();
        assert_eq!(queued, [expected_item(b"kept")]);
        assert_eq!(fixture.state.pending["arena"].len(), 1);
        assert!(!fixture.state.pending.contains_key("lobby"));
    }

    #[test]
    fn forward_to_a_named_server_reaches_it_even_when_it_is_the_senders_own() {
        let mut fixture = two_players();
        forward(&mut fixture, "Alex", "lobby", "Forward", "lobby", b"own");
        assert_eq!(received(&mut fixture, "Alex"), [expected_item(b"own")]);
        forward(&mut fixture, "Alex", "lobby", "Forward", "game", b"other");
        assert_eq!(received(&mut fixture, "Steve"), [expected_item(b"other")]);
        forward(&mut fixture, "Alex", "lobby", "Forward", "nowhere", b"lost");
        assert!(!fixture.state.pending.contains_key("nowhere"));
    }

    #[test]
    fn forward_to_a_named_empty_server_queues_it() {
        let mut fixture = two_players();
        forward(&mut fixture, "Alex", "lobby", "Forward", "arena", b"later");
        assert_eq!(fixture.state.pending["arena"].len(), 1);
    }

    #[test]
    fn the_queue_of_a_server_is_bounded_and_drops_the_oldest() {
        let mut fixture = two_players();
        for n in 0..MAX_QUEUED_PER_SERVER + 5 {
            forward(
                &mut fixture,
                "Alex",
                "lobby",
                "Forward",
                "arena",
                &[n as u8],
            );
        }
        let queue = &fixture.state.pending["arena"];
        assert_eq!(queue.len(), MAX_QUEUED_PER_SERVER);
        assert_eq!(queue.front(), Some(&expected_item(&[5])));
        assert_eq!(
            queue.back(),
            Some(&expected_item(&[(MAX_QUEUED_PER_SERVER + 4) as u8]))
        );
    }

    #[test]
    fn forward_to_player_reaches_only_that_players_backend() {
        let mut fixture = two_players();
        forward(
            &mut fixture,
            "Alex",
            "lobby",
            "ForwardToPlayer",
            "steve",
            b"psst",
        );
        assert_eq!(received(&mut fixture, "Steve"), [expected_item(b"psst")]);
        assert_eq!(received(&mut fixture, "Alex"), []);
        forward(
            &mut fixture,
            "Alex",
            "lobby",
            "ForwardToPlayer",
            "Ghost",
            b"psst",
        );
        assert!(fixture.state.pending.is_empty());
    }

    #[test]
    fn both_channel_names_are_recognised() {
        assert!(is_channel("bungeecord:main"));
        assert!(is_channel("BungeeCord"));
        assert!(!is_channel("minecraft:brand"));
    }
}
