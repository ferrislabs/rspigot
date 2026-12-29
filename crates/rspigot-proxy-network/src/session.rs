use std::net::SocketAddr;

use rspigot_protocol::codec::{Decode, decode_exact, decode_string};
use rspigot_protocol::common::{ClientInformation, Disconnect, ResourcePackPop};
use rspigot_protocol::frame::Frame;
use rspigot_protocol::ids::{State as PacketState, configuration, play};
use rspigot_protocol::login::LoginAcknowledged;
use rspigot_protocol::play::chat::SystemChat;
use rspigot_protocol::play::commands::{CommandSuggestions, Commands, Suggestion};
use rspigot_protocol::play::player::StartConfiguration;
use rspigot_protocol::play::serverbound::{ChatCommand, CommandSuggestion};
use rspigot_protocol::types::Text;
use rspigot_protocol::{
    Encode, PacketKind, Protocol, VarInt, split_packet_id, write_packet, write_packet_with_id,
};
use rspigot_proxy_core::{
    BUILTIN_OWNER, ConnectCause, ConnectOutcome, DisplayState, Invocation, Phase, PlayerView,
    ProxyHooks, Server, Verdict, alert_message, already_connected, glist_message, ip_message,
    message_needed, online_at_message, perms_messages, reload_started, send_usage, sending,
    server_list_message, unknown_player, unknown_server, unreachable, user_not_online,
    username_needed, version_message,
};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until, timeout};
use uuid::Uuid;

use crate::backend::{self, BackendLink};
use crate::bungee::{self, Caller};
use crate::forwarding::ForwardedPlayer;
use crate::metrics::{add, bump};
use crate::shared::{Command, Queued};
use crate::wire::{Reader, Writer};
use crate::{ProxyError, Shared, clientbound_kind, serverbound_kind, status, text, wire_id};

enum Fallback {
    Moved,
    Failed(Option<Text>),
}

const BRAND: &str = "minecraft:brand";

pub struct Link {
    pub server: Server,
    pub reader: Reader,
    pub writer: Writer,
}

enum Event {
    Client(Result<Vec<u8>, ProxyError>),
    Backend(Result<Frame, ProxyError>),
    Command(Option<Command>),
    Deadline,
}

enum Intercept {
    Pass,
    Handled,
    Builtin(Invocation),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

pub struct Session<'a, V, H> {
    protocol: Protocol,
    shared: &'a Shared<V, H>,
    player: &'a ForwardedPlayer,
    client_reader: &'a mut Reader,
    client_writer: &'a mut Writer,
    link: Link,
    commands: mpsc::UnboundedReceiver<Command>,
    phase: Phase,
    display: DisplayState,
    tree: Option<Commands>,
    client_information: Option<Vec<u8>>,
    brand: Option<Vec<u8>>,
    chat_session: Option<Vec<u8>>,
    replay_chat_session: bool,
    passthrough: bool,
    forwarded_in_configuration: bool,
    pack_pushed: bool,
    client_deadline: Instant,
    backend_deadline: Instant,
}

impl<'a, V, H: ProxyHooks> Session<'a, V, H> {
    pub fn new(
        shared: &'a Shared<V, H>,
        player: &'a ForwardedPlayer,
        client_reader: &'a mut Reader,
        client_writer: &'a mut Writer,
        mut link: Link,
        commands: mpsc::UnboundedReceiver<Command>,
    ) -> Self {
        let read_timeout = shared.connection().read_timeout;
        client_writer.set_write_timeout(Some(read_timeout));
        link.writer.set_write_timeout(Some(read_timeout));
        let now = Instant::now();
        let passthrough = client_writer.threshold() == link.reader.threshold();
        let protocol = client_writer.protocol();
        Self {
            shared,
            protocol,
            player,
            client_reader,
            client_writer,
            link,
            commands,
            phase: Phase::Configuration,
            display: DisplayState::default(),
            tree: None,
            client_information: None,
            brand: None,
            chat_session: None,
            replay_chat_session: false,
            passthrough,
            forwarded_in_configuration: false,
            pack_pushed: false,
            client_deadline: now + read_timeout,
            backend_deadline: now + read_timeout,
        }
    }

    pub async fn run(mut self) -> Result<(), ProxyError> {
        let result = self.relay().await;
        if matches!(result, Err(ProxyError::Timeout)) {
            bump(&self.shared.metrics.read_timeouts);
        }
        result
    }

    fn touch_client(&mut self) {
        self.client_deadline = Instant::now() + self.shared.connection().read_timeout;
    }

    fn touch_backend(&mut self) {
        self.backend_deadline = Instant::now() + self.shared.connection().read_timeout;
    }

    async fn relay(&mut self) -> Result<(), ProxyError> {
        loop {
            let (protocol, phase, raw) = (self.protocol, self.phase, self.passthrough);
            let wake = self.client_deadline.min(self.backend_deadline);
            let event = tokio::select! {
                packet = self.client_reader.next() => Event::Client(packet),
                packet = self.link.reader.next_frame(move |id| raw && !inspected(protocol, phase, id)) => Event::Backend(packet),
                command = self.commands.recv() => Event::Command(command),
                () = sleep_until(wake) => Event::Deadline,
            };
            let flow = match event {
                Event::Deadline => {
                    let now = Instant::now();
                    if self.client_deadline <= now {
                        bump(&self.shared.metrics.read_timeouts);
                        tracing::info!("{} timed out", self.player.name);
                        Flow::Stop
                    } else if self.backend_deadline <= now {
                        tracing::info!(
                            "{} timed out on {}",
                            self.player.name,
                            self.link.server.name
                        );
                        self.backend_lost().await?
                    } else {
                        Flow::Continue
                    }
                }
                Event::Client(Ok(packet)) => {
                    self.touch_client();
                    self.client_packets(packet).await?
                }
                Event::Client(Err(ProxyError::Closed | ProxyError::Io(_))) => Flow::Stop,
                Event::Client(Err(error)) => return Err(error),
                Event::Backend(Ok(packet)) => {
                    self.touch_backend();
                    self.backend_packets(packet).await?
                }
                Event::Backend(Err(error)) => {
                    tracing::info!(
                        "{} lost {}: {error}",
                        self.player.name,
                        self.link.server.name
                    );
                    self.backend_lost().await?
                }
                Event::Command(Some(command)) => self.command(command).await?,
                Event::Command(None) => Flow::Continue,
            };
            if flow == Flow::Stop {
                return Ok(());
            }
        }
    }

    fn view(&self) -> PlayerView {
        PlayerView {
            id: self.player.id,
            name: self.player.name.clone(),
            address: self.player.address,
            server: Some(self.link.server.name.clone()),
        }
    }

    async fn command(&mut self, command: Command) -> Result<Flow, ProxyError> {
        match command {
            Command::Message(text) => {
                if self.phase == Phase::Play {
                    self.client_writer
                        .send(&SystemChat {
                            content: text,
                            overlay: false,
                        })
                        .await?;
                }
                Ok(Flow::Continue)
            }
            Command::Kick(reason) => {
                self.client_writer
                    .send_disconnect(self.phase, &reason)
                    .await?;
                Ok(Flow::Stop)
            }
            Command::Transfer { host, port } => {
                self.client_writer
                    .send_transfer(self.phase, &host, port)
                    .await?;
                Ok(Flow::Stop)
            }
            Command::RefreshCommands => {
                if self.phase == Phase::Play
                    && let Some(tree) = self.tree.clone()
                {
                    self.send_tree(tree).await?;
                }
                Ok(Flow::Continue)
            }
            Command::Connect { server, reply } => {
                let outcome = self
                    .connect_on_request(server, ConnectCause::Plugin)
                    .await?;
                let _ = reply.send(outcome);
                Ok(Flow::Continue)
            }
            Command::ToBackend(item) => {
                if self.phase == Phase::Play {
                    self.send_to_backend(&item)?;
                    if let Err(error) = self.link.writer.flush().await {
                        tracing::info!(
                            "{} lost {}: {error}",
                            self.player.name,
                            self.link.server.name
                        );
                        return self.backend_lost().await;
                    }
                } else {
                    let server = self.link.server.name.clone();
                    bungee::enqueue(&mut self.shared.state(), &server, item);
                }
                Ok(Flow::Continue)
            }
            Command::Switch { server } => self.switch_requested(server, ConnectCause::Plugin).await,
            Command::Typed { server } => self.switch_requested(server, ConnectCause::Command).await,
        }
    }

    async fn switch_requested(
        &mut self,
        server: Server,
        cause: ConnectCause,
    ) -> Result<Flow, ProxyError> {
        let name = server.name.clone();
        let failure = match self.connect_on_request(server, cause).await? {
            ConnectOutcome::Denied(message) => Some(message),
            ConnectOutcome::Unreachable => Some(unreachable(&name)),
            ConnectOutcome::UnknownServer => Some(unknown_server(&name)),
            ConnectOutcome::Connected | ConnectOutcome::AlreadyThere | ConnectOutcome::Offline => {
                None
            }
        };
        if let Some(message) = failure
            && self.phase == Phase::Play
        {
            self.reply(&message)?;
            self.client_writer.flush().await?;
        }
        Ok(Flow::Continue)
    }

    fn reply(&mut self, message: &str) -> Result<(), ProxyError> {
        self.client_writer.queue_packet(&SystemChat {
            content: text::legacy(message),
            overlay: false,
        })
    }

    async fn connect_on_request(
        &mut self,
        server: Server,
        cause: ConnectCause,
    ) -> Result<ConnectOutcome, ProxyError> {
        if server.name == self.link.server.name {
            return Ok(ConnectOutcome::AlreadyThere);
        }
        if self.phase != Phase::Play {
            return Ok(ConnectOutcome::Denied(
                "the player is not in game yet".to_owned(),
            ));
        }
        let verdict = self
            .shared
            .hooks
            .pre_connect(self.view(), server.name.clone(), cause)
            .await;
        let server = match verdict {
            Verdict::Allow => server,
            Verdict::Deny(message) => return Ok(ConnectOutcome::Denied(message)),
            Verdict::Redirect { server: target, .. } => {
                let target = self.shared.state().registry.get(&target);
                match target {
                    Some(target) => target,
                    None => return Ok(ConnectOutcome::UnknownServer),
                }
            }
        };
        match self.open(&server).await {
            Some(link) => {
                self.switch(server, link, None).await?;
                Ok(ConnectOutcome::Connected)
            }
            None => Ok(ConnectOutcome::Unreachable),
        }
    }

    async fn client_packets(&mut self, first: Vec<u8>) -> Result<Flow, ProxyError> {
        let mut count = 1;
        self.client_packet(first).await?;
        while let Some(packet) = self.client_reader.ready()? {
            count += 1;
            self.client_packet(packet).await?;
        }
        add(&self.shared.metrics.packets_to_backend, count);
        self.client_writer.flush().await?;
        match self.link.writer.flush().await {
            Ok(()) => Ok(Flow::Continue),
            Err(error) => {
                tracing::info!(
                    "{} lost {}: {error}",
                    self.player.name,
                    self.link.server.name
                );
                self.backend_lost().await
            }
        }
    }

    async fn client_packet(&mut self, packet: Vec<u8>) -> Result<(), ProxyError> {
        let Ok((id, body)) = split_packet_id(&packet) else {
            return self.link.writer.queue(&packet);
        };
        let kind = serverbound_kind(self.protocol, self.phase.state(), id);
        if kind == Some(serverbound_payload_kind(self.phase)) && bungee_payload(body).is_some() {
            return Ok(());
        }
        let mut next = self.phase;
        if let Some(kind) = kind {
            if self.phase == Phase::Play {
                match self.intercept(kind, body)? {
                    Intercept::Pass => {}
                    Intercept::Handled => return Ok(()),
                    Intercept::Builtin(invocation) => return self.builtin(&invocation),
                }
            }
            self.remember(kind, id, body);
            next = self.phase.after_serverbound(kind);
        }
        self.link.writer.queue(&packet)?;
        if self.phase == Phase::Configuration && next == Phase::Play && self.replay_chat_session {
            self.replay_chat_session = false;
            if let Some(session) = &self.chat_session {
                self.link.writer.queue(session)?;
            }
        }
        if self.phase == Phase::Configuration && next == Phase::Play {
            self.phase = next;
            self.deliver_pending()?;
        }
        self.phase = next;
        Ok(())
    }

    fn intercept(&mut self, kind: PacketKind, body: &[u8]) -> Result<Intercept, ProxyError> {
        match kind {
            play::serverbound::CHAT_COMMAND => {
                let Ok(ChatCommand { command }) = decode_exact(self.protocol, body) else {
                    return Ok(Intercept::Pass);
                };
                let found = {
                    let state = self.shared.state();
                    state
                        .commands
                        .parse(&command, |node| state.allows(self.player.id, node))
                };
                let Some(invocation) = found else {
                    return Ok(Intercept::Pass);
                };
                bump(&self.shared.metrics.proxy_commands);
                if invocation.owner == BUILTIN_OWNER {
                    return Ok(Intercept::Builtin(invocation));
                }
                tracing::info!(
                    "{} issued proxy command: /{}",
                    self.player.name,
                    invocation.line
                );
                self.shared.hooks.command(&self.view(), invocation);
                Ok(Intercept::Handled)
            }
            play::serverbound::COMMAND_SUGGESTION => {
                let Ok(CommandSuggestion { id, command }) = decode_exact(self.protocol, body)
                else {
                    return Ok(Intercept::Pass);
                };
                let suggestions = {
                    let state = self.shared.state();
                    let servers: Vec<String> =
                        state.registry.servers().map(|server| server.name).collect();
                    let players: Vec<String> = state
                        .sessions
                        .values()
                        .map(|handle| handle.name.clone())
                        .collect();
                    state
                        .commands
                        .suggest(&command, &servers, &players, |node| {
                            state.allows(self.player.id, node)
                        })
                };
                let Some(suggestions) = suggestions else {
                    return Ok(Intercept::Pass);
                };
                self.client_writer.queue_packet(&CommandSuggestions {
                    id,
                    start: i32::try_from(suggestions.start).unwrap_or(0),
                    length: i32::try_from(suggestions.length).unwrap_or(0),
                    suggestions: suggestions
                        .matches
                        .into_iter()
                        .map(|text| Suggestion {
                            text,
                            tooltip: None,
                        })
                        .collect(),
                })?;
                Ok(Intercept::Handled)
            }
            _ => Ok(Intercept::Pass),
        }
    }

    fn builtin(&mut self, invocation: &Invocation) -> Result<(), ProxyError> {
        tracing::info!(
            "{} issued proxy command: /{}",
            self.player.name,
            invocation.line
        );
        let reply = match invocation.command.as_str() {
            "server" => self.server_command(&invocation.arguments),
            "glist" => Some(self.glist_command()),
            "send" => self.send_command(&invocation.arguments),
            "end" => self.end_command(&invocation.arguments),
            "ip" => Some(self.ip_command(&invocation.arguments)),
            "find" => Some(self.find_command(&invocation.arguments)),
            "alert" => self.alert_command(&invocation.arguments),
            "alertraw" => self.alertraw_command(&invocation.arguments),
            "greload" => {
                self.shared.request_reload();
                Some(reload_started())
            }
            "perms" => Some(self.perms_command()),
            "bungee" => Some(version_message(env!("CARGO_PKG_VERSION"))),
            _ => None,
        };
        match reply {
            Some(message) => self.reply(&message),
            None => Ok(()),
        }
    }

    fn server_command(&self, arguments: &[String]) -> Option<String> {
        let state = self.shared.state();
        let current = &self.link.server.name;
        let Some(name) = arguments.first() else {
            let servers: Vec<String> = state.registry.servers().map(|server| server.name).collect();
            return Some(server_list_message(current, &servers));
        };
        let Some(target) = state.registry.get(name) else {
            return Some(unknown_server(name));
        };
        if target.name == *current {
            return Some(already_connected(name));
        }
        if let Some(handle) = state.sessions.get(&self.player.id) {
            let _ = handle.sender.send(Command::Typed { server: target });
        }
        None
    }

    fn end_command(&self, arguments: &[String]) -> Option<String> {
        let message = arguments.join(" ");
        let message = (!message.trim().is_empty()).then_some(message);
        self.shared.request_stop(message);
        None
    }

    fn ip_command(&self, arguments: &[String]) -> String {
        let Some(name) = arguments.first() else {
            return username_needed();
        };
        match self.shared.address_of(name) {
            Some((name, address, port)) => {
                ip_message(&name, &SocketAddr::new(address, port).to_string())
            }
            None => user_not_online(),
        }
    }

    fn find_command(&self, arguments: &[String]) -> String {
        let [name] = arguments else {
            return username_needed();
        };
        match self.shared.server_of(name) {
            Some((name, server)) => online_at_message(&name, &server),
            None => user_not_online(),
        }
    }

    fn alert_command(&self, arguments: &[String]) -> Option<String> {
        let Some(message) = alert_message(arguments) else {
            return Some(message_needed());
        };
        self.shared.send_message(None, &text::legacy(&message));
        None
    }

    fn alertraw_command(&self, arguments: &[String]) -> Option<String> {
        let json = arguments.join(" ");
        if json.trim().is_empty() {
            return Some(message_needed());
        }
        match text::from_json(&json) {
            Ok(message) => {
                self.shared.send_message(None, &message);
                None
            }
            Err(error) => Some(format!(
                "§cAn error occurred while parsing your message: {error}"
            )),
        }
    }

    fn perms_command(&self) -> String {
        let granted: Vec<String> = self
            .shared
            .state()
            .permissions
            .get(&self.player.id)
            .map(|permissions| permissions.granted().map(str::to_owned).collect())
            .unwrap_or_default();
        perms_messages(&granted).join("\n")
    }

    fn glist_command(&self) -> String {
        let state = self.shared.state();
        glist_message(&state.roster.players_by_server(), state.roster.online())
    }

    fn send_command(&self, arguments: &[String]) -> Option<String> {
        let (Some(who), Some(server)) = (arguments.first(), arguments.get(1)) else {
            return Some(send_usage());
        };
        let state = self.shared.state();
        let Some(target) = state.registry.get(server) else {
            return Some(unknown_server(server));
        };
        let current = &self.link.server.name;
        let targets: Vec<Uuid> = if who.eq_ignore_ascii_case("all") {
            state.sessions.keys().copied().collect()
        } else if who.eq_ignore_ascii_case("current") {
            state
                .sessions
                .keys()
                .copied()
                .filter(|id| {
                    state
                        .roster
                        .get(*id)
                        .is_some_and(|presence| presence.server.as_ref() == Some(current))
                })
                .collect()
        } else {
            state
                .sessions
                .iter()
                .filter(|(_, handle)| handle.name.eq_ignore_ascii_case(who))
                .map(|(id, _)| *id)
                .collect()
        };
        if targets.is_empty() {
            return Some(unknown_player(who));
        }
        for id in &targets {
            if let Some(handle) = state.sessions.get(id) {
                let _ = handle.sender.send(Command::Switch {
                    server: target.clone(),
                });
            }
        }
        Some(sending(targets.len(), &target.name))
    }

    fn remember(&mut self, kind: PacketKind, id: i32, body: &[u8]) {
        match (self.phase, kind) {
            (Phase::Configuration, configuration::serverbound::CLIENT_INFORMATION)
            | (Phase::Play, play::serverbound::CLIENT_INFORMATION) => {
                self.client_information = Some(body.to_vec());
                if let Ok(information) = decode_exact::<ClientInformation>(self.protocol, body)
                    && let Some(handle) = self.shared.state().sessions.get_mut(&self.player.id)
                {
                    handle.listed = information.allows_listing;
                }
            }
            (Phase::Configuration, configuration::serverbound::CUSTOM_PAYLOAD)
            | (Phase::Play, play::serverbound::CUSTOM_PAYLOAD) => {
                if decode_string(&mut &body[..], 32_767).is_ok_and(|channel| channel == BRAND) {
                    self.brand = Some(body.to_vec());
                }
            }
            (Phase::Play, play::serverbound::CHAT_SESSION_UPDATE) => {
                let mut packet = Vec::with_capacity(body.len() + 1);
                VarInt(id).encode(self.protocol, &mut packet);
                packet.extend_from_slice(body);
                self.chat_session = Some(packet);
            }
            _ => {}
        }
    }

    async fn backend_packets(&mut self, first: Frame) -> Result<Flow, ProxyError> {
        let (protocol, phase, raw) = (self.protocol, self.phase, self.passthrough);
        let deflated_before = self.client_writer.deflated_bytes();
        let mut frame = Some(first);
        let mut answered = false;
        while let Some(current) = frame.take() {
            bump(&self.shared.metrics.packets_to_client);
            match current {
                Frame::Raw(raw_frame) => {
                    bump(&self.shared.metrics.frames_passthrough);
                    self.client_writer.queue_raw(&raw_frame.wire);
                    self.forwarded_in_configuration |= phase == Phase::Configuration;
                }
                Frame::Packet(current) => {
                    let read = split_packet_id(&current).ok().and_then(|(id, body)| {
                        Some((
                            clientbound_kind(self.protocol, self.phase.state(), id)?,
                            body,
                        ))
                    });
                    let request = read
                        .filter(|(kind, _)| *kind == clientbound_payload_kind(self.phase))
                        .and_then(|(_, body)| bungee_payload(body));
                    if let Some((channel, data)) = request {
                        answered |= self.bungee_request(&channel, data)?;
                    } else {
                        if let Some(reason) =
                            read.and_then(|(kind, body)| self.kick_reason(kind, body))
                        {
                            self.count_deflated(deflated_before);
                            self.client_writer.flush().await?;
                            return self.kicked(current, reason).await;
                        }
                        let rewritten = match read {
                            Some((kind, body)) => self.rewrite_tree(kind, body)?,
                            None => false,
                        };
                        if !rewritten {
                            self.client_writer.queue(&current)?;
                        }
                        self.forwarded_in_configuration |= phase == Phase::Configuration;
                    }
                }
            }
            frame = self
                .link
                .reader
                .ready_frame(move |id| raw && !inspected(protocol, phase, id))
                .ok()
                .flatten();
        }
        self.count_deflated(deflated_before);
        self.client_writer.flush().await?;
        if answered && let Err(error) = self.link.writer.flush().await {
            tracing::info!(
                "{} lost {}: {error}",
                self.player.name,
                self.link.server.name
            );
            return self.backend_lost().await;
        }
        Ok(Flow::Continue)
    }

    fn bungee_request(&mut self, channel: &str, data: &[u8]) -> Result<bool, ProxyError> {
        let Some(request) = bungee::parse(data) else {
            return Ok(false);
        };
        let reply = {
            let mut state = self.shared.state();
            let caller = Caller {
                channel,
                player: self.player,
                server: &self.link.server.name,
            };
            bungee::answer(&mut state, &caller, request)
        };
        let Some(data) = reply else {
            return Ok(false);
        };
        self.send_to_backend(&Queued {
            channel: channel.to_owned(),
            data,
        })?;
        Ok(true)
    }

    fn send_to_backend(&mut self, item: &Queued) -> Result<(), ProxyError> {
        let mut body = Vec::with_capacity(item.channel.len() + item.data.len() + 2);
        item.channel.encode(self.protocol, &mut body);
        body.extend_from_slice(&item.data);
        queue_with_id(
            &mut self.link.writer,
            serverbound_payload_kind(self.phase),
            &body,
        )
    }

    fn deliver_pending(&mut self) -> Result<(), ProxyError> {
        let waiting = self.shared.state().pending.remove(&self.link.server.name);
        for item in waiting.iter().flatten() {
            self.send_to_backend(item)?;
        }
        Ok(())
    }

    fn count_deflated(&self, before: u64) {
        add(
            &self.shared.metrics.bytes_deflated_to_client,
            self.client_writer.deflated_bytes() - before,
        );
    }

    fn rewrite_tree(&mut self, kind: PacketKind, body: &[u8]) -> Result<bool, ProxyError> {
        if self.phase != Phase::Play {
            return Ok(false);
        }
        if kind != play::clientbound::COMMANDS {
            return Ok(false);
        }
        let Ok(tree) = decode_exact::<Commands>(self.protocol, body) else {
            return Ok(false);
        };
        let injected = self.inject(tree.clone());
        self.tree = Some(tree);
        self.client_writer.queue_packet(&injected)?;
        Ok(true)
    }

    fn inject(&self, mut tree: Commands) -> Commands {
        let state = self.shared.state();
        state
            .commands
            .inject(&mut tree, |node| state.allows(self.player.id, node));
        tree
    }

    async fn send_tree(&mut self, tree: Commands) -> Result<(), ProxyError> {
        let injected = self.inject(tree);
        let mut packet = Vec::new();
        write_packet(self.protocol, &injected, &mut packet)?;
        self.client_writer.queue(&packet)?;
        self.client_writer.flush().await
    }

    fn kick_reason(&mut self, kind: PacketKind, body: &[u8]) -> Option<Text> {
        if kind == self.phase.disconnect_kind() {
            return Some(
                Disconnect::decode(self.protocol, &mut &body[..])
                    .map(|disconnect| disconnect.reason)
                    .unwrap_or_else(|_| status::nbt_text("Kicked")),
            );
        }
        if self.phase == Phase::Play {
            self.display.observe(self.protocol, kind, body);
        }
        if kind == push_kind(self.phase) {
            self.pack_pushed = true;
        }
        None
    }

    async fn kicked(&mut self, packet: Vec<u8>, reason: Text) -> Result<Flow, ProxyError> {
        let from = self.link.server.name.clone();
        bump(&self.shared.metrics.kicks);
        tracing::info!("{} was kicked from {from}", self.player.name);
        if self.phase != Phase::Play && self.forwarded_in_configuration {
            return self.forward_kick(&packet).await;
        }
        let live = self.shared.live();
        let fallbacks: Vec<String> = self
            .shared
            .state()
            .registry
            .fallbacks_from(&from)
            .into_iter()
            .map(|server| server.name)
            .collect();
        let verdict = self
            .shared
            .hooks
            .kicked(self.view(), from, text::to_legacy(&reason), fallbacks)
            .await;
        match verdict {
            Verdict::Allow => {
                if live.failover_on_kick
                    && matches!(
                        self.switch_to_fallback(Some(reason)).await?,
                        Fallback::Moved
                    )
                {
                    return Ok(Flow::Continue);
                }
                self.forward_kick(&packet).await
            }
            Verdict::Deny(message) => {
                self.client_writer
                    .send_disconnect(self.phase, &text::legacy(&message))
                    .await?;
                Ok(Flow::Stop)
            }
            Verdict::Redirect { server, message } => {
                let target = self.shared.state().registry.get(&server);
                let notice = message
                    .map(|message| text::legacy(&message))
                    .or(Some(reason));
                if let Some(target) = target
                    && let Some(link) = self.open(&target).await
                {
                    self.relocate(target, link, notice).await?;
                    return Ok(Flow::Continue);
                }
                self.forward_kick(&packet).await
            }
        }
    }

    async fn forward_kick(&mut self, packet: &[u8]) -> Result<Flow, ProxyError> {
        self.client_writer.queue(packet)?;
        self.client_writer.flush().await?;
        Ok(Flow::Stop)
    }

    async fn backend_lost(&mut self) -> Result<Flow, ProxyError> {
        bump(&self.shared.metrics.backends_lost);
        let failover = self.shared.live().failover_on_unexpected_disconnect;
        let mut refusal = None;
        if failover && (self.phase == Phase::Play || !self.forwarded_in_configuration) {
            let notice = status::nbt_text("The server you were on went down, you have been moved.");
            match self.switch_to_fallback(Some(notice)).await? {
                Fallback::Moved => return Ok(Flow::Continue),
                Fallback::Failed(reason) => refusal = reason,
            }
        }
        let reason =
            refusal.unwrap_or_else(|| status::nbt_text("The server you were on went down."));
        self.client_writer
            .send_disconnect(self.phase, &reason)
            .await?;
        Ok(Flow::Stop)
    }

    async fn switch_to_fallback(&mut self, notice: Option<Text>) -> Result<Fallback, ProxyError> {
        let fallbacks = self
            .shared
            .state()
            .registry
            .fallbacks_from(&self.link.server.name);
        let mut refusal = None;
        for server in fallbacks {
            let verdict = self
                .shared
                .hooks
                .pre_connect(self.view(), server.name.clone(), ConnectCause::Fallback)
                .await;
            if verdict != Verdict::Allow {
                continue;
            }
            match self.try_open(&server).await {
                Ok(link) => {
                    self.relocate(server, link, notice).await?;
                    return Ok(Fallback::Moved);
                }
                Err(ProxyError::BackendRefused(reason)) => {
                    refusal = text::from_json(&reason.0).ok();
                }
                Err(_) => {}
            }
        }
        bump(&self.shared.metrics.switch_failures);
        Ok(Fallback::Failed(refusal))
    }

    async fn open(&self, server: &Server) -> Option<BackendLink> {
        self.try_open(server).await.ok()
    }

    async fn try_open(&self, server: &Server) -> Result<BackendLink, ProxyError> {
        let settings = self.shared.connection();
        let attempt = timeout(
            settings.connect_timeout,
            backend::login(
                &server.address,
                self.player,
                &settings.forwarding_secret,
                settings.compression_level,
                self.protocol,
            ),
        )
        .await
        .unwrap_or(Err(ProxyError::Timeout));
        if let Err(error) = &attempt {
            bump(&self.shared.metrics.backend_unreachable);
            tracing::info!(
                "{} cannot move to {}: {error}",
                self.player.name,
                server.name
            );
        }
        attempt
    }

    async fn relocate(
        &mut self,
        server: Server,
        link: BackendLink,
        notice: Option<Text>,
    ) -> Result<(), ProxyError> {
        if self.phase == Phase::Play {
            self.switch(server, link, notice).await
        } else {
            self.switch_in_configuration(server, link).await
        }
    }

    async fn switch_in_configuration(
        &mut self,
        server: Server,
        link: BackendLink,
    ) -> Result<(), ProxyError> {
        let previous = self.adopt(server, link)?;
        self.arrive(&previous).await
    }

    fn adopt(&mut self, server: Server, link: BackendLink) -> Result<String, ProxyError> {
        let BackendLink {
            reader,
            mut writer,
            finished: _,
        } = link;
        writer.set_write_timeout(Some(self.shared.connection().read_timeout));
        writer.queue_packet(&LoginAcknowledged)?;
        let previous = std::mem::replace(
            &mut self.link,
            Link {
                server,
                reader,
                writer,
            },
        )
        .server
        .name;
        self.tree = None;
        self.forwarded_in_configuration = false;
        self.passthrough = self.client_writer.threshold() == self.link.reader.threshold();
        Ok(previous)
    }

    async fn switch(
        &mut self,
        server: Server,
        link: BackendLink,
        notice: Option<Text>,
    ) -> Result<(), ProxyError> {
        if let Some(notice) = notice {
            self.client_writer.queue_packet(&SystemChat {
                content: notice,
                overlay: false,
            })?;
        }
        for packet in self.display.clear_packets(self.protocol)? {
            self.client_writer.queue(&packet)?;
        }
        self.client_writer.queue_packet(&StartConfiguration)?;
        self.client_writer.flush().await?;
        let previous = self.adopt(server, link)?;
        self.await_configuration().await?;
        self.phase = Phase::Configuration;
        if self.pack_pushed {
            self.pack_pushed = false;
            let mut pop = Vec::new();
            write_packet_with_id(
                self.protocol,
                wire_id(self.protocol, configuration::clientbound::RESOURCE_PACK_POP)?,
                &ResourcePackPop { id: None },
                &mut pop,
            );
            self.client_writer.queue(&pop)?;
            self.client_writer.flush().await?;
        }
        self.arrive(&previous).await
    }

    async fn arrive(&mut self, previous: &str) -> Result<(), ProxyError> {
        self.touch_client();
        self.touch_backend();
        if let Some(information) = &self.client_information {
            queue_with_id(
                &mut self.link.writer,
                configuration::serverbound::CLIENT_INFORMATION,
                information,
            )?;
        }
        if let Some(brand) = &self.brand {
            queue_with_id(
                &mut self.link.writer,
                configuration::serverbound::CUSTOM_PAYLOAD,
                brand,
            )?;
        }
        self.link.writer.flush().await?;
        self.replay_chat_session = self.chat_session.is_some();
        self.shared
            .state()
            .roster
            .connected(self.player.id, &self.link.server.name);
        bump(&self.shared.metrics.switches);
        tracing::info!("{} moved to {}", self.player.name, self.link.server.name);
        let server = self.link.server.name.clone();
        self.shared
            .hooks
            .connected(&self.view(), &server, Some(previous));
        Ok(())
    }

    async fn await_configuration(&mut self) -> Result<(), ProxyError> {
        let deadline = self.shared.connection().login_timeout;
        let protocol = self.protocol;
        timeout(deadline, async {
            loop {
                let packet = self.client_reader.next().await?;
                if split_packet_id(&packet).is_ok_and(|(id, _)| {
                    serverbound_kind(protocol, PacketState::Play, id)
                        == Some(play::serverbound::CONFIGURATION_ACKNOWLEDGED)
                }) {
                    return Ok(());
                }
            }
        })
        .await
        .map_err(|_| ProxyError::Timeout)?
    }
}

fn push_kind(phase: Phase) -> PacketKind {
    match phase {
        Phase::Play => play::clientbound::RESOURCE_PACK_PUSH,
        _ => configuration::clientbound::RESOURCE_PACK_PUSH,
    }
}

const MAX_CHANNEL_CHARS: usize = 32_767;

fn clientbound_payload_kind(phase: Phase) -> PacketKind {
    match phase {
        Phase::Play => play::clientbound::CUSTOM_PAYLOAD,
        Phase::Configuration => configuration::clientbound::CUSTOM_PAYLOAD,
    }
}

fn serverbound_payload_kind(phase: Phase) -> PacketKind {
    match phase {
        Phase::Play => play::serverbound::CUSTOM_PAYLOAD,
        Phase::Configuration => configuration::serverbound::CUSTOM_PAYLOAD,
    }
}

fn bungee_payload(body: &[u8]) -> Option<(String, &[u8])> {
    let mut input = body;
    let channel = decode_string(&mut input, MAX_CHANNEL_CHARS).ok()?;
    bungee::is_channel(&channel).then_some((channel, input))
}

fn inspected(protocol: Protocol, phase: Phase, id: i32) -> bool {
    clientbound_kind(protocol, phase.state(), id).is_some_and(|kind| {
        kind == phase.disconnect_kind()
            || kind == clientbound_payload_kind(phase)
            || kind == push_kind(phase)
            || (phase == Phase::Play
                && (kind == play::clientbound::COMMANDS || DisplayState::observes(kind)))
    })
}

fn queue_with_id(writer: &mut Writer, kind: PacketKind, body: &[u8]) -> Result<(), ProxyError> {
    let protocol = writer.protocol();
    let id = wire_id(protocol, kind)?;
    let mut packet = Vec::with_capacity(body.len() + 2);
    write_packet_with_id(protocol, id, &RawBody(body), &mut packet);
    writer.queue(&packet)
}

struct RawBody<'a>(&'a [u8]);

impl Encode for RawBody<'_> {
    fn encode(&self, _protocol: Protocol, out: &mut Vec<u8>) {
        out.extend_from_slice(self.0);
    }
}
