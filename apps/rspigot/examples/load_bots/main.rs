#[allow(dead_code)]
mod bot;
mod link;
mod scenario;

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Context;
use rspigot_anvil::{AnvilStore, DimensionLayout};
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::Inbound;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::BlockPos;
use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};
use rspigot_worldgen::WorldGenerator;

use bot::{Bot, Rng, join_inputs};
use link::BotLink;
use scenario::Scenario;

const WARMUP_TICKS: usize = 40;

struct Arguments {
    world: PathBuf,
    scenario: Scenario,
    radius: i32,
    ticks: usize,
}

fn arguments() -> anyhow::Result<Arguments> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: load_bots <world> <walk|sheepwars> <radius> <ticks>";
    let world = PathBuf::from(args.next().context(usage)?);
    let name = args.next().context(usage)?;
    let scenario = Scenario::parse(&name).with_context(|| format!("unknown scenario {name}"))?;
    let radius = args.next().context("missing radius")?.parse()?;
    let ticks = args.next().context("missing ticks")?.parse()?;
    Ok(Arguments {
        world,
        scenario,
        radius,
        ticks,
    })
}

fn seed_from(value: Option<&str>) -> (u64, Option<String>) {
    match value {
        None => (1, None),
        Some(text) => match text.trim().parse() {
            Ok(seed) => (seed, None),
            Err(_) => (
                1,
                Some(format!("RSPIGOT_SEED={text} is not a number, using 1")),
            ),
        },
    }
}

fn rss_kib() -> Option<u64> {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8(output.stdout).ok()?.trim().parse().ok()
}

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn percentile(sorted: &[Duration], fraction: f64) -> Duration {
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index]
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

struct Runner {
    id: PlayerId,
    bot: Bot,
    link: BotLink,
}

fn console(server: &mut Server<BotLink>, command: &str) {
    server.handle(Inbound::Console(command.to_owned()));
    server.deliver();
}

fn feed(server: &mut Server<BotLink>, runners: &mut [Runner]) -> u64 {
    let mut moves = 0;
    for runner in runners.iter_mut() {
        let inputs = runner
            .bot
            .inputs(runner.link.take_teleport(), runner.link.take_batches());
        for input in inputs {
            if matches!(input, rspigot_core::events::PlayerInput::Move { .. }) {
                moves += 1;
            }
            server.handle(Inbound::Input {
                player: runner.id,
                input,
            });
        }
    }
    server.deliver();
    moves
}

#[derive(Default)]
struct Issued {
    sheep: u64,
    tnt: u64,
    wool: u64,
}

impl Issued {
    fn note(&mut self, command: &str) {
        if scenario::is_sheep(command) {
            self.sheep += 1;
        } else if scenario::is_tnt(command) {
            self.tnt += 1;
        } else if scenario::is_wool(command) {
            self.wool += 1;
        }
    }
}

fn main() -> anyhow::Result<std::process::ExitCode> {
    let args = arguments()?;
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();
    let (seed, seed_note) = seed_from(std::env::var("RSPIGOT_SEED").ok().as_deref());
    if let Some(note) = seed_note {
        eprintln!("{note}");
    }
    let players: usize = std::env::var("RSPIGOT_PLAYERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2);
    let level = rspigot_anvil::read_level_data(&args.world)?.unwrap_or_else(|| LevelData {
        seed: 20_261_124,
        ..LevelData::default()
    });
    let spawn = level.spawn.unwrap_or(BlockPos { x: 0, y: 64, z: 0 });
    let store =
        Arc::new(AnvilStore::open(&args.world, DimensionLayout::Spigot).context("opening world")?);
    for issue in rspigot_worldgen::install_datapacks(&args.world.join("datapacks")) {
        eprintln!("datapack problem in {issue}");
    }
    let generator = Arc::new(WorldGenerator::from_level_type("default", level.seed, ""));
    let mut config = GameConfig {
        spawn_chunk_radius: args.radius,
        max_players: u32::try_from(players)
            .unwrap_or(u32::MAX)
            .max(GameConfig::default().max_players),
        ..GameConfig::default()
    };
    if let Some(workers) = std::env::var("RSPIGOT_WORKERS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        config.chunk_workers = workers;
    }
    let before = rss_kib();
    let mut server: Server<BotLink> =
        Server::new(config, level, store, generator, StatusBoard::new(0)).with_rng_seed(seed);
    let loaded = server.start(Duration::from_secs(240));
    let after_load = rss_kib();

    let mut issued = Issued::default();
    for command in args.scenario.setup(spawn, seed) {
        issued.note(&command);
        console(&mut server, &command);
    }
    server.tick();

    let areas = args.scenario.areas(spawn);
    let mut runners = Vec::with_capacity(players);
    for index in 0..players {
        let name = format!("bot{index}");
        let id = PlayerId::offline(&name);
        let link = BotLink::default();
        let area = areas[args.scenario.team(index).min(areas.len() - 1)];
        let bot = Bot::new(index, seed, area);
        server.handle(Inbound::Join {
            profile: GameProfile {
                id,
                name: name.clone(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: link.clone(),
            address: IpAddr::from([127, 0, 0, 1]),
            session: index as u64 + 1,
        });
        server.deliver();
        for input in join_inputs() {
            server.handle(Inbound::Input { player: id, input });
        }
        server.deliver();
        let p = bot.position;
        console(&mut server, &format!("tp {name} {} {} {}", p.x, p.y, p.z));
        runners.push(Runner { id, bot, link });
    }
    anyhow::ensure!(
        server.players_online() == players,
        "RSPIGOT_PLAYERS={players} but {} joined",
        server.players_online()
    );
    for _ in 0..WARMUP_TICKS {
        feed(&mut server, &mut runners);
        server.tick();
    }
    for runner in &runners {
        runner.link.counters.reset();
    }
    let mut rng = Rng::new(seed ^ 0xA5A5_A5A5);
    let profile_before = server.tick_profile();
    let mut tick_samples = Vec::with_capacity(args.ticks);
    let mut input_samples = Vec::with_capacity(args.ticks);
    let mut moves_sent = 0u64;
    for tick in 0..args.ticks {
        let started = Instant::now();
        moves_sent += feed(&mut server, &mut runners);
        input_samples.push(started.elapsed());
        for command in args.scenario.periodic(spawn, tick as u64, &mut rng) {
            issued.note(&command);
            console(&mut server, &command);
        }
        let started = Instant::now();
        server.tick();
        tick_samples.push(started.elapsed());
    }
    let after_ticks = rss_kib();
    let profile = server.tick_profile().since(&profile_before);
    tick_samples.sort_unstable();
    input_samples.sort_unstable();
    let stats = server.chunk_stats();
    let sum = |pick: fn(&link::Counters) -> &std::sync::atomic::AtomicU64| -> u64 {
        runners
            .iter()
            .map(|r| pick(&r.link.counters).load(Ordering::Relaxed))
            .sum()
    };
    let kicked = sum(|c| &c.disconnects) + (players.saturating_sub(server.players_online())) as u64;
    let ticks = tick_samples.len() as f64;
    let kib = |value: Option<u64>| {
        value.map_or("n/a".to_owned(), |v| format!("{:.0}", v as f64 / 1024.0))
    };
    println!("scenario: {}", args.scenario.name());
    println!("players: {players}");
    println!("spawn: {} {} {}", spawn.x, spawn.y, spawn.z);
    println!("seed: {seed}");
    println!("determinism: bots only (server uses unseeded rand::rng and threaded chunk workers)");
    println!("chunks_loaded: {loaded}");
    println!("players_online: {}", server.players_online());
    println!("kicked: {kicked}");
    println!("rubber_bands: {}", sum(|c| &c.teleports));
    println!("moves_sent: {moves_sent}");
    if ticks > 0.0 {
        println!("events_per_tick: {:.1}", sum(|c| &c.events) as f64 / ticks);
        println!(
            "shared_events_per_tick: {:.1}",
            sum(|c| &c.shared) as f64 / ticks
        );
        println!(
            "entity_moves_per_tick: {:.1}",
            sum(|c| &c.entity_moves) as f64 / ticks
        );
    }
    println!("explosions: {}", sum(|c| &c.explosions));
    println!("sheep_summoned: {}", issued.sheep);
    println!("tnt_summoned: {}", issued.tnt);
    println!("wool_placed: {}", issued.wool);
    println!("chunks_pending: {}", stats.pending);
    println!("rss_mib_start: {}", kib(before));
    println!("rss_mib_after_load: {}", kib(after_load));
    println!("rss_mib_after_ticks: {}", kib(after_ticks));
    println!("ticks: {}", tick_samples.len());
    if !tick_samples.is_empty() {
        let total: Duration = tick_samples.iter().sum();
        println!("tick_ms_min: {:.3}", millis(tick_samples[0]));
        println!("tick_ms_p50: {:.3}", millis(percentile(&tick_samples, 0.5)));
        println!(
            "tick_ms_p99: {:.3}",
            millis(percentile(&tick_samples, 0.99))
        );
        println!(
            "tick_ms_max: {:.3}",
            millis(tick_samples[tick_samples.len() - 1])
        );
        println!("tick_ms_mean: {:.3}", millis(total) / ticks);
        let input_total: Duration = input_samples.iter().sum();
        println!(
            "input_ms_p50: {:.3}",
            millis(percentile(&input_samples, 0.5))
        );
        println!(
            "input_ms_p99: {:.3}",
            millis(percentile(&input_samples, 0.99))
        );
        println!("input_ms_mean: {:.3}", millis(input_total) / ticks);
    }
    println!("passes_per_tick_us (top 15):");
    for line in profile.lines().iter().take(15) {
        println!("  {line}");
    }
    Ok(if kicked > 0 {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_defaults_to_one_when_absent() {
        assert_eq!(seed_from(None), (1, None));
    }

    #[test]
    fn seed_defaults_to_one_with_a_message_when_invalid() {
        let (seed, message) = seed_from(Some("abc"));
        assert_eq!(seed, 1);
        assert!(message.expect("message").contains("abc"));
    }

    #[test]
    fn seed_uses_the_given_number() {
        assert_eq!(seed_from(Some("42")), (42, None));
    }
}
