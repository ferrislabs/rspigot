use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use rspigot_domain::player::PlayerId;
use rspigot_protocol::codec::{Decode, Encode, decode_exact};
use rspigot_protocol::common::{
    ChatVisibility, ClientInformation, KeepAlive, MainHand, ParticleStatus, Ping, Pong,
};
use rspigot_protocol::configuration::{
    ServerboundFinishConfiguration, ServerboundSelectKnownPacks,
};
use rspigot_protocol::frame::{Compression, FrameDecoder, FrameEncoder};
use rspigot_protocol::handshake::{ClientIntent, Intention};
use rspigot_protocol::ids::{Direction, State};
use rspigot_protocol::login::{
    LoginAcknowledged, LoginCompression, LoginFinished, OPTION_COMPRESSION, ServerboundHello,
    SetupCompression,
};
use rspigot_protocol::play::serverbound::AcceptTeleportation;
use rspigot_protocol::types::{KnownPack, Text};
use rspigot_protocol::{
    AbsentPacket, PacketKind, Protocol, VarInt, ids, split_packet_id, write_packet_with_id,
};

const DEFAULT_PROTOCOL: Protocol = Protocol::V26_3;

fn clientbound(protocol: Protocol, state: State, id: i32) -> Option<PacketKind> {
    PacketKind::from_id(protocol, state, Direction::Clientbound, id)
}

struct Options {
    address: String,
    name: String,
    view_distance: i8,
    target_chunks: usize,
    walk_blocks: f64,
    speed: f64,
    timeout: Duration,
    rate: f32,
    command: Option<String>,
    protocol: Protocol,
}

fn parse_protocol(value: &str) -> anyhow::Result<Protocol> {
    value
        .parse()
        .ok()
        .and_then(Protocol::from_number)
        .filter(|protocol| protocol.number().to_string() == value)
        .with_context(|| format!("unknown protocol {value}"))
}

fn options(mut args: impl Iterator<Item = String>) -> anyhow::Result<Options> {
    let mut options = Options {
        address: "127.0.0.1:25565".to_owned(),
        name: "Probe".to_owned(),
        view_distance: 10,
        target_chunks: 0,
        walk_blocks: 0.0,
        speed: 1.0,
        timeout: Duration::from_secs(120),
        rate: 64.0,
        command: None,
        protocol: DEFAULT_PROTOCOL,
    };
    while let Some(arg) = args.next() {
        let value = args.next().unwrap_or_default();
        match arg.as_str() {
            "--address" => options.address = value,
            "--name" => options.name = value,
            "--view" => options.view_distance = value.parse().unwrap_or(10),
            "--chunks" => options.target_chunks = value.parse().unwrap_or(0),
            "--walk" => options.walk_blocks = value.parse().unwrap_or(0.0),
            "--speed" => options.speed = value.parse().unwrap_or(1.0),
            "--timeout" => options.timeout = Duration::from_secs(value.parse().unwrap_or(120)),
            "--rate" => options.rate = value.parse().unwrap_or(64.0),
            "--command" => options.command = Some(value),
            "--protocol" => options.protocol = parse_protocol(&value)?,
            _ => {}
        }
    }
    if options.target_chunks == 0 {
        let v = i32::from(options.view_distance);
        options.target_chunks = (-v - 1..=v + 1)
            .flat_map(|x| (-v - 1..=v + 1).map(move |z| (x, z)))
            .filter(|(x, z)| within_view(*x, *z, v))
            .count();
    }
    Ok(options)
}

fn intention(options: &Options) -> Intention {
    let (host, port) = options
        .address
        .rsplit_once(':')
        .unwrap_or(("127.0.0.1", "25565"));
    Intention {
        protocol_version: options.protocol.number(),
        host: host.to_owned(),
        port: port.parse().unwrap_or(25565),
        intent: ClientIntent::Login,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LoginStep {
    Compress(Option<usize>),
    Announce(Option<usize>),
    Acknowledge { compress: bool },
    Ignore,
}

fn login_step(
    protocol: Protocol,
    kind: Option<PacketKind>,
    body: &[u8],
) -> anyhow::Result<LoginStep> {
    Ok(match kind {
        Some(ids::login::clientbound::LOGIN_COMPRESSION) => {
            let LoginCompression { threshold } = decode_exact(protocol, body)?;
            LoginStep::Compress(usize::try_from(threshold).ok())
        }
        Some(ids::login::clientbound::SETUP_COMPRESSION) => {
            let SetupCompression { threshold } = decode_exact(protocol, body)?;
            LoginStep::Announce(usize::try_from(threshold).ok())
        }
        Some(ids::login::clientbound::LOGIN_FINISHED) => {
            let LoginFinished { options, .. } = decode_exact(protocol, body)?;
            LoginStep::Acknowledge {
                compress: options & OPTION_COMPRESSION != 0,
            }
        }
        Some(ids::login::clientbound::HELLO | ids::login::clientbound::KEY) => {
            bail!("server is in online mode; the probe only supports offline mode")
        }
        Some(ids::login::clientbound::LOGIN_DISCONNECT) => bail!(
            "disconnected during login: {}",
            String::from_utf8_lossy(body)
        ),
        _ => LoginStep::Ignore,
    })
}

fn compression(threshold: Option<usize>) -> Option<Compression> {
    threshold.map(|threshold| Compression {
        threshold,
        level: 6,
    })
}

fn core_pack(protocol: Protocol) -> KnownPack {
    let core = rspigot_data::KNOWN_PACK;
    let version = protocol.game_versions().first().copied();
    KnownPack {
        namespace: core.namespace.to_owned(),
        id: core.id.to_owned(),
        version: version.unwrap_or(core.version).to_owned(),
    }
}

fn accept_teleport(teleport_id: i32, (x, y, z): (f64, f64, f64)) -> AcceptTeleportation {
    AcceptTeleportation {
        teleport_id,
        x,
        y,
        z,
        y_rot: 0.0,
        x_rot: 0.0,
    }
}

fn within_view(dx: i32, dz: i32, view: i32) -> bool {
    let a = i64::from((dx.abs() - 1).max(0));
    let b = i64::from((dz.abs() - 1).max(0));
    let far = (a.max(b) - 1).max(0);
    let near = a.min(b);
    near * near + far * far < i64::from(view) * i64::from(view)
}

struct Client {
    stream: TcpStream,
    encoder: FrameEncoder,
    decoder: FrameDecoder,
    buffer: Vec<u8>,
    protocol: Protocol,
}

impl Client {
    fn send<P: Encode + ?Sized>(&mut self, kind: PacketKind, packet: &P) -> anyhow::Result<()> {
        let protocol = self.protocol;
        let id = kind.id(protocol).ok_or(AbsentPacket { kind, protocol })?;
        let mut body = Vec::new();
        write_packet_with_id(protocol, id, packet, &mut body);
        let mut frame = Vec::new();
        self.encoder.encode_packet(&body, &mut frame)?;
        self.stream.write_all(&frame)?;
        Ok(())
    }

    fn next(&mut self) -> anyhow::Result<Vec<u8>> {
        loop {
            if let Some(packet) = self.poll()? {
                return Ok(packet);
            }
        }
    }

    fn poll(&mut self) -> anyhow::Result<Option<Vec<u8>>> {
        if let Some(packet) = self.decoder.next_packet()? {
            return Ok(Some(packet));
        }
        match self.stream.read(&mut self.buffer) {
            Ok(0) => bail!("connection closed by server"),
            Ok(read) => {
                self.decoder.feed(&self.buffer[..read]);
                Ok(self.decoder.next_packet()?)
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }
}

struct Empty;

impl Encode for Empty {
    fn encode(&self, _protocol: Protocol, _: &mut Vec<u8>) {}
}

struct Raw(Vec<u8>);

impl Encode for Raw {
    fn encode(&self, _protocol: Protocol, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.0);
    }
}

fn reason(protocol: Protocol, body: &[u8]) -> String {
    let mut input = body;
    Text::decode(protocol, &mut input)
        .map_or_else(|_| "<undecodable>".to_owned(), |t| format!("{:?}", t.0))
}

fn main() -> anyhow::Result<()> {
    let options = options(std::env::args().skip(1))?;
    let started = Instant::now();
    let stream = TcpStream::connect(&options.address)
        .with_context(|| format!("connecting to {}", options.address))?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(options.timeout))?;
    let mut client = Client {
        stream,
        encoder: FrameEncoder::new(),
        decoder: FrameDecoder::new(),
        buffer: vec![0u8; 64 * 1024],
        protocol: options.protocol,
    };
    let protocol = client.protocol;
    client.send(ids::handshake::serverbound::INTENTION, &intention(&options))?;
    client.send(
        ids::login::serverbound::HELLO,
        &ServerboundHello {
            name: options.name.clone(),
            profile_id: PlayerId::offline(&options.name).0,
        },
    )?;
    let mut announced = None;
    loop {
        let packet = client.next()?;
        let (id, body) = split_packet_id(&packet)?;
        match login_step(protocol, clientbound(protocol, State::Login, id), body)? {
            LoginStep::Compress(threshold) => {
                client.encoder.set_compression(compression(threshold));
                client.decoder.set_compression(threshold);
            }
            LoginStep::Announce(threshold) => announced = threshold,
            LoginStep::Acknowledge { compress } => {
                if compress {
                    client.decoder.set_compression(announced);
                }
                client.send(
                    ids::login::serverbound::LOGIN_ACKNOWLEDGED,
                    &LoginAcknowledged,
                )?;
                if compress {
                    client.encoder.set_compression(compression(announced));
                }
                break;
            }
            LoginStep::Ignore => {}
        }
    }
    let login_done = started.elapsed();
    client.send(
        ids::configuration::serverbound::CLIENT_INFORMATION,
        &ClientInformation {
            language: "en_us".to_owned(),
            view_distance: options.view_distance,
            chat_visibility: ChatVisibility::Full,
            chat_colors: true,
            model_customisation: 0x7F,
            main_hand: MainHand::Right,
            text_filtering_enabled: false,
            allows_listing: true,
            particle_status: ParticleStatus::All,
        },
    )?;
    let mut registries = 0usize;
    loop {
        let packet = client.next()?;
        let (id, body) = split_packet_id(&packet)?;
        match clientbound(protocol, State::Configuration, id) {
            Some(ids::configuration::clientbound::SELECT_KNOWN_PACKS) => {
                client.send(
                    ids::configuration::serverbound::SELECT_KNOWN_PACKS,
                    &ServerboundSelectKnownPacks {
                        packs: vec![core_pack(protocol)],
                    },
                )?;
            }
            Some(ids::configuration::clientbound::REGISTRY_DATA) => registries += 1,
            Some(ids::configuration::clientbound::KEEP_ALIVE) => {
                let keep_alive: KeepAlive = decode_exact(protocol, body)?;
                client.send(ids::configuration::serverbound::KEEP_ALIVE, &keep_alive)?;
            }
            Some(ids::configuration::clientbound::PING) => {
                let Ping { id } = decode_exact(protocol, body)?;
                client.send(ids::configuration::serverbound::PONG, &Pong { id })?;
            }
            Some(ids::configuration::clientbound::CODE_OF_CONDUCT) => client.send(
                ids::configuration::serverbound::ACCEPT_CODE_OF_CONDUCT,
                &Empty,
            )?,
            Some(ids::configuration::clientbound::FINISH_CONFIGURATION) => {
                client.send(
                    ids::configuration::serverbound::FINISH_CONFIGURATION,
                    &ServerboundFinishConfiguration,
                )?;
                break;
            }
            Some(ids::configuration::clientbound::DISCONNECT) => {
                bail!(
                    "disconnected during configuration: {}",
                    reason(protocol, body)
                )
            }
            _ => {}
        }
    }
    let configuration_done = started.elapsed();
    let mut chunks = HashSet::new();
    let mut duplicates = 0usize;
    let mut first_chunk = None;
    let mut position = (0.0f64, 0.0f64, 0.0f64);
    let mut joined = false;
    let mut target_reached = None;
    let mut walked = 0.0f64;
    let mut last_step = Instant::now();
    let mut walk_started = None;
    let mut walk_chunks = 0usize;
    let mut missing_samples = Vec::new();
    let mut command_sent: Option<Instant> = None;
    let mut command_log: Vec<String> = Vec::new();
    client
        .stream
        .set_read_timeout(Some(Duration::from_millis(5)))?;
    loop {
        if started.elapsed() > options.timeout {
            bail!("timed out with {} chunks", chunks.len());
        }
        let packet = client.poll()?;
        if packet.is_none() && target_reached.is_none() {
            continue;
        }
        let packet = packet.unwrap_or_default();
        let (kind, body) = if packet.is_empty() {
            (None, &packet[..])
        } else {
            let (id, body) = split_packet_id(&packet)?;
            (clientbound(protocol, State::Play, id), body)
        };
        match kind {
            Some(ids::play::clientbound::LOGIN) => joined = true,
            Some(ids::play::clientbound::KEEP_ALIVE) => {
                let keep_alive: KeepAlive = decode_exact(protocol, body)?;
                client.send(ids::play::serverbound::KEEP_ALIVE, &keep_alive)?;
            }
            Some(ids::play::clientbound::PING) => {
                let Ping { id } = decode_exact(protocol, body)?;
                client.send(ids::play::serverbound::PONG, &Pong { id })?;
            }
            Some(ids::play::clientbound::PLAYER_POSITION) => {
                let mut input = body;
                let teleport = VarInt::decode(protocol, &mut input)?;
                let x = f64::decode(protocol, &mut input)?;
                let y = f64::decode(protocol, &mut input)?;
                let z = f64::decode(protocol, &mut input)?;
                position = (x, y, z);
                client.send(
                    ids::play::serverbound::ACCEPT_TELEPORTATION,
                    &accept_teleport(teleport.0, position),
                )?;
            }
            Some(ids::play::clientbound::CHUNK_BATCH_FINISHED) => {
                client.send(ids::play::serverbound::CHUNK_BATCH_RECEIVED, &options.rate)?
            }
            Some(ids::play::clientbound::LEVEL_CHUNK_WITH_LIGHT) => {
                let mut input = body;
                let x = i32::decode(protocol, &mut input)?;
                let z = i32::decode(protocol, &mut input)?;
                if !chunks.insert((x, z)) {
                    duplicates += 1;
                }
                if walk_started.is_some() {
                    walk_chunks += 1;
                }
                first_chunk.get_or_insert_with(|| started.elapsed());
            }
            Some(ids::play::clientbound::FORGET_LEVEL_CHUNK) => {
                let mut input = body;
                let packed = i64::decode(protocol, &mut input)?;
                let z = (packed >> 32) as i32;
                let x = packed as i32;
                chunks.remove(&(x, z));
            }
            Some(ids::play::clientbound::DISCONNECT) => {
                bail!("disconnected: {}", reason(protocol, body))
            }
            _ => {}
        }
        if command_sent.is_some() {
            match kind {
                Some(ids::play::clientbound::UPDATE_MOB_EFFECT) => {
                    let mut input = body;
                    let entity = VarInt::decode(protocol, &mut input)?.0;
                    let effect = VarInt::decode(protocol, &mut input)?.0;
                    let amplifier = VarInt::decode(protocol, &mut input)?.0;
                    let duration = VarInt::decode(protocol, &mut input)?.0;
                    let flags = u8::decode(protocol, &mut input)?;
                    command_log.push(format!("{{\"packet\":\"update_mob_effect\",\"entity\":{entity},\"effect\":{effect},\"amplifier\":{amplifier},\"duration\":{duration},\"flags\":{flags},\"trailing\":{}}}", input.len()));
                }
                Some(ids::play::clientbound::UPDATE_ATTRIBUTES) => {
                    let mut input = body;
                    let entity = VarInt::decode(protocol, &mut input)?.0;
                    let count = VarInt::decode(protocol, &mut input)?.0;
                    let mut parts = Vec::new();
                    for _ in 0..count {
                        let attribute = VarInt::decode(protocol, &mut input)?.0;
                        let base = f64::decode(protocol, &mut input)?;
                        let modifiers = VarInt::decode(protocol, &mut input)?.0;
                        for _ in 0..modifiers {
                            let modifier = String::decode(protocol, &mut input)?;
                            let amount = f64::decode(protocol, &mut input)?;
                            let operation = VarInt::decode(protocol, &mut input)?.0;
                            parts.push(format!("{{\"attribute\":{attribute},\"base\":{base},\"modifier\":\"{modifier}\",\"amount\":{amount},\"operation\":{operation}}}"));
                        }
                    }
                    command_log.push(format!("{{\"packet\":\"update_attributes\",\"entity\":{entity},\"modifiers\":[{}],\"trailing\":{}}}", parts.join(","), input.len()));
                }
                Some(ids::play::clientbound::SYSTEM_CHAT) => command_log.push(format!(
                    "{{\"packet\":\"system_chat\",\"text\":\"{}\"}}",
                    reason(protocol, &body[..body.len().saturating_sub(1)]).replace('"', "'")
                )),
                _ => {}
            }
            if command_sent.is_some_and(|at: Instant| at.elapsed() > Duration::from_millis(500)) {
                break;
            }
        }
        if joined && target_reached.is_none() && chunks.len() >= options.target_chunks {
            target_reached = Some(started.elapsed());
            client.send(ids::play::serverbound::PLAYER_LOADED, &Empty)?;
            if let Some(command) = &options.command {
                client.send(ids::play::serverbound::CHAT_COMMAND, command)?;
                command_sent = Some(Instant::now());
                continue;
            }
            if options.walk_blocks <= 0.0 {
                break;
            }
        }
        if target_reached.is_some()
            && options.walk_blocks > 0.0
            && last_step.elapsed() >= Duration::from_millis(50)
        {
            last_step = Instant::now();
            walk_started.get_or_insert_with(Instant::now);
            position.0 += options.speed;
            walked += options.speed;
            let cx = (position.0.floor() as i32) >> 4;
            let cz = (position.2.floor() as i32) >> 4;
            let inner = i32::from(options.view_distance) - 2;
            let missing = (-inner..=inner)
                .flat_map(|dx| (-inner..=inner).map(move |dz| (dx, dz)))
                .filter(|(dx, dz)| {
                    within_view(*dx, *dz, inner) && !chunks.contains(&(cx + dx, cz + dz))
                })
                .count();
            missing_samples.push(missing);
            let mut raw = Vec::new();
            position.0.encode(protocol, &mut raw);
            position.1.encode(protocol, &mut raw);
            position.2.encode(protocol, &mut raw);
            raw.push(0);
            client.send(ids::play::serverbound::MOVE_PLAYER_POS, &Raw(raw))?;
            if walked >= options.walk_blocks {
                break;
            }
        }
    }
    for line in &command_log {
        println!("{line}");
    }
    let total = started.elapsed();
    let walk_seconds = walk_started.map_or(0.0, |w| w.elapsed().as_secs_f64());
    let max_missing = missing_samples.iter().copied().max().unwrap_or(0);
    let mean_missing = if missing_samples.is_empty() {
        0.0
    } else {
        missing_samples.iter().sum::<usize>() as f64 / missing_samples.len() as f64
    };
    let ready = target_reached.unwrap_or(total);
    let since_first = ready
        .saturating_sub(first_chunk.unwrap_or(ready))
        .as_secs_f64()
        .max(f64::EPSILON);
    println!(
        "{{\"address\":\"{}\",\"view\":{},\"target\":{},\"registries\":{},\"login_ms\":{},\"config_ms\":{},\"first_chunk_ms\":{},\"ready_ms\":{},\"chunks\":{},\"duplicates\":{},\"chunks_per_s\":{:.1},\"walked\":{},\"walk_s\":{:.1},\"walk_chunks\":{},\"walk_missing_max\":{},\"walk_missing_mean\":{:.2},\"total_ms\":{}}}",
        options.address,
        options.view_distance,
        options.target_chunks,
        registries,
        login_done.as_millis(),
        configuration_done.as_millis(),
        first_chunk.map_or(0, |d| d.as_millis()),
        ready.as_millis(),
        chunks.len(),
        duplicates,
        options.target_chunks as f64 / since_first,
        walked,
        walk_seconds,
        walk_chunks,
        max_missing,
        mean_missing,
        total.as_millis()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rspigot_protocol::types::GameProfile;

    const HANDSHAKE: [u8; 16] = [
        0x00, 0x89, 0x06, 0x09, b'1', b'2', b'7', b'.', b'0', b'.', b'0', b'.', b'1', 0x63, 0xDD,
        0x02,
    ];

    fn parsed(arguments: &[&str]) -> anyhow::Result<Options> {
        options(arguments.iter().map(|argument| (*argument).to_owned()))
    }

    fn error(arguments: &[&str]) -> String {
        match parsed(arguments) {
            Ok(options) => panic!("accepted protocol {}", options.protocol.number()),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn the_protocol_defaults_to_777() {
        assert_eq!(parsed(&[]).unwrap().protocol.number(), 777);
    }

    #[test]
    fn the_protocol_option_accepts_777() {
        assert_eq!(
            parsed(&["--protocol", "777"]).unwrap().protocol,
            parsed(&[]).unwrap().protocol
        );
    }

    #[test]
    fn an_unknown_protocol_is_an_error() {
        for text in ["0", "9999", "-1", "abc", "", "777 "] {
            assert_eq!(
                error(&["--protocol", text]),
                format!("unknown protocol {text}")
            );
        }
    }

    #[test]
    fn every_protocol_value_is_checked() {
        assert_eq!(
            error(&["--protocol", "0", "--protocol", "777"]),
            "unknown protocol 0"
        );
        let twice = parsed(&["--protocol", "777", "--protocol", "777"]).unwrap();
        assert_eq!(twice.protocol.number(), 777);
        assert_eq!(error(&["--protocol"]), "unknown protocol ");
    }

    #[test]
    fn the_other_options_are_unchanged() {
        let options = parsed(&[
            "--address",
            "h:1",
            "--name",
            "N",
            "--view",
            "4",
            "--chunks",
            "9",
            "--walk",
            "2.5",
            "--speed",
            "3",
            "--timeout",
            "7",
            "--rate",
            "12",
            "--command",
            "say",
        ])
        .unwrap();
        assert_eq!(options.address, "h:1");
        assert_eq!(options.name, "N");
        assert_eq!(options.view_distance, 4);
        assert_eq!(options.target_chunks, 9);
        assert_eq!(options.walk_blocks, 2.5);
        assert_eq!(options.speed, 3.0);
        assert_eq!(options.timeout, Duration::from_secs(7));
        assert_eq!(options.rate, 12.0);
        assert_eq!(options.command.as_deref(), Some("say"));
        assert_eq!(parsed(&["--view", "x"]).unwrap().view_distance, 10);
        assert_eq!(parsed(&["--nope", "1", "--name", "M"]).unwrap().name, "M");
    }

    #[test]
    fn the_handshake_carries_the_protocol_number() {
        let packet = intention(&parsed(&["--address", "h:1"]).unwrap());
        assert_eq!(packet.protocol_version, 777);
        assert_eq!(packet.intent, ClientIntent::Login);
        assert_eq!(packet.host, "h");
        assert_eq!(packet.port, 1);
    }

    #[test]
    fn mv_handshake_bytes_are_unchanged() {
        let options = parsed(&[]).unwrap();
        let id = ids::handshake::serverbound::INTENTION
            .id(options.protocol)
            .unwrap();
        let mut body = Vec::new();
        write_packet_with_id(options.protocol, id, &intention(&options), &mut body);
        assert_eq!(body, HANDSHAKE);
    }

    fn finished(protocol: Protocol, options: u8) -> Vec<u8> {
        let mut body = Vec::new();
        LoginFinished {
            profile: GameProfile {
                id: PlayerId::offline("Probe").0,
                name: "Probe".to_owned(),
                properties: Vec::new(),
            },
            session_id: PlayerId::offline("Session").0,
            options,
        }
        .encode(protocol, &mut body);
        body
    }

    fn step(protocol: Protocol, kind: PacketKind, body: &[u8]) -> LoginStep {
        login_step(protocol, Some(kind), body).unwrap()
    }

    fn refusal(protocol: Protocol, kind: PacketKind, body: &[u8]) -> String {
        match login_step(protocol, Some(kind), body) {
            Ok(step) => panic!("not refused: {step:?}"),
            Err(error) => error.to_string(),
        }
    }

    const NEWER: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

    #[test]
    fn the_protocol_option_accepts_the_26_4_protocols() {
        assert_eq!(
            parsed(&["--protocol", "778"]).unwrap().protocol,
            Protocol::V26_4
        );
        assert_eq!(
            parsed(&["--protocol", "779"]).unwrap().protocol,
            Protocol::V26_4_1
        );
    }

    #[test]
    fn the_handshake_carries_the_chosen_protocol() {
        let packet = intention(&parsed(&["--protocol", "779"]).unwrap());
        assert_eq!(packet.protocol_version, 779);
    }

    #[test]
    fn a_777_server_turns_compression_on_at_once() {
        let kind = ids::login::clientbound::LOGIN_COMPRESSION;
        assert_eq!(
            step(Protocol::V26_3, kind, &[0x80, 0x02]),
            LoginStep::Compress(Some(256))
        );
        assert_eq!(
            step(Protocol::V26_3, kind, &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]),
            LoginStep::Compress(None)
        );
    }

    #[test]
    fn a_777_login_is_acknowledged_without_touching_compression() {
        assert_eq!(
            step(
                Protocol::V26_3,
                ids::login::clientbound::LOGIN_FINISHED,
                &finished(Protocol::V26_3, 0)
            ),
            LoginStep::Acknowledge { compress: false }
        );
    }

    #[test]
    fn a_26_4_server_announces_compression_and_asks_for_it_in_the_login_options() {
        for protocol in NEWER {
            assert_eq!(
                step(
                    protocol,
                    ids::login::clientbound::SETUP_COMPRESSION,
                    &[0x80, 0x02]
                ),
                LoginStep::Announce(Some(256))
            );
            let finish = ids::login::clientbound::LOGIN_FINISHED;
            assert_eq!(
                step(protocol, finish, &finished(protocol, OPTION_COMPRESSION)),
                LoginStep::Acknowledge { compress: true }
            );
            assert_eq!(
                step(protocol, finish, &finished(protocol, 0)),
                LoginStep::Acknowledge { compress: false }
            );
        }
    }

    #[test]
    fn an_online_server_is_refused_for_every_protocol() {
        let text = "server is in online mode; the probe only supports offline mode";
        assert_eq!(
            refusal(Protocol::V26_3, ids::login::clientbound::HELLO, &[]),
            text
        );
        assert_eq!(
            refusal(Protocol::V26_2, ids::login::clientbound::HELLO, &[]),
            text
        );
        for protocol in NEWER {
            assert_eq!(refusal(protocol, ids::login::clientbound::KEY, &[]), text);
        }
    }

    #[test]
    fn a_login_disconnect_is_reported_with_its_reason() {
        for protocol in [Protocol::V26_3, Protocol::V26_4_1] {
            assert_eq!(
                refusal(protocol, ids::login::clientbound::LOGIN_DISCONNECT, b"no"),
                "disconnected during login: no"
            );
        }
    }

    #[test]
    fn any_other_login_packet_is_ignored() {
        for protocol in [Protocol::V26_3, Protocol::V26_4, Protocol::V26_4_1] {
            assert_eq!(login_step(protocol, None, &[]).unwrap(), LoginStep::Ignore);
            assert_eq!(
                step(protocol, ids::login::clientbound::CUSTOM_QUERY, &[]),
                LoginStep::Ignore
            );
        }
    }

    #[test]
    fn mv_2_the_protocol_option_accepts_776() {
        let options = parsed(&["--protocol", "776"]).unwrap();
        assert_eq!(options.protocol, Protocol::V26_2);
        assert_eq!(intention(&options).protocol_version, 776);
    }

    #[test]
    fn mv_2_a_776_teleport_is_accepted_by_its_id_alone() {
        let accept = accept_teleport(5, (1.5, 64.0, -2.5));
        let mut old = Vec::new();
        accept.encode(Protocol::V26_2, &mut old);
        assert_eq!(old, [5]);
        let mut reference = Vec::new();
        accept.encode(Protocol::V26_3, &mut reference);
        let mut expected = vec![5];
        for value in [1.5f64, 64.0, -2.5] {
            expected.extend_from_slice(&value.to_be_bytes());
        }
        expected.extend_from_slice(&[0; 8]);
        assert_eq!(reference, expected);
    }

    #[test]
    fn mv_2_a_776_login_is_the_login_of_777() {
        let compression = ids::login::clientbound::LOGIN_COMPRESSION;
        assert_eq!(
            step(Protocol::V26_2, compression, &[0x80, 0x02]),
            LoginStep::Compress(Some(256))
        );
        assert_eq!(
            step(
                Protocol::V26_2,
                ids::login::clientbound::LOGIN_FINISHED,
                &finished(Protocol::V26_2, 0)
            ),
            LoginStep::Acknowledge { compress: false }
        );
        assert!(
            ids::login::clientbound::SETUP_COMPRESSION
                .id(Protocol::V26_2)
                .is_none()
        );
    }

    #[test]
    fn the_core_pack_carries_the_version_of_the_protocol() {
        let versions = [
            (Protocol::V26_2, "26.2"),
            (Protocol::V26_3, "26.3"),
            (Protocol::V26_4, "26.4"),
            (Protocol::V26_4_1, "26.4.1"),
        ];
        for (protocol, version) in versions {
            assert_eq!(
                core_pack(protocol),
                KnownPack {
                    namespace: "minecraft".to_owned(),
                    id: "core".to_owned(),
                    version: version.to_owned(),
                }
            );
        }
    }

    #[test]
    fn mv_3_the_protocol_option_accepts_775() {
        let options = parsed(&["--protocol", "775"]).unwrap();
        assert_eq!(options.protocol, Protocol::V26_1);
        assert_eq!(intention(&options).protocol_version, 775);
    }

    #[test]
    fn mv_3_a_775_teleport_is_accepted_by_its_id_alone() {
        let accept = accept_teleport(5, (1.5, 64.0, -2.5));
        let mut old = Vec::new();
        accept.encode(Protocol::V26_1, &mut old);
        assert_eq!(old, [5]);
    }

    #[test]
    fn mv_3_a_775_login_is_the_login_of_777() {
        let compression = ids::login::clientbound::LOGIN_COMPRESSION;
        assert_eq!(
            step(Protocol::V26_1, compression, &[0x80, 0x02]),
            LoginStep::Compress(Some(256))
        );
        let body = finished(Protocol::V26_1, 0);
        assert_eq!(body.len() + 16, finished(Protocol::V26_2, 0).len());
        assert_eq!(
            step(
                Protocol::V26_1,
                ids::login::clientbound::LOGIN_FINISHED,
                &body
            ),
            LoginStep::Acknowledge { compress: false }
        );
        assert!(
            ids::login::clientbound::SETUP_COMPRESSION
                .id(Protocol::V26_1)
                .is_none()
        );
    }

    #[test]
    fn mv_3_the_core_pack_of_775_carries_its_first_game_version() {
        assert_eq!(
            core_pack(Protocol::V26_1),
            KnownPack {
                namespace: "minecraft".to_owned(),
                id: "core".to_owned(),
                version: "26.1".to_owned(),
            }
        );
    }
}
