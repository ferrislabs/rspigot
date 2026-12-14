use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rspigot_core::config::{GameRules, LevelData, RuleValue};
use rspigot_core::functions::DataPackLists;
use rspigot_core::ports::StoreError;
use rspigot_domain::BlockPos;
use rspigot_nbt::{Compound, Tag, read_named, write_named};

use crate::chunk::DATA_VERSION;
use crate::compression::Compression;
use crate::datafix::{self, DataKind};
use crate::error::AnvilError;

pub const GAME_VERSION_NAME: &str = "26.3";
pub const SERIES: &str = "main";

const FORCED_TICKETS_DATA: &str = "chunk_tickets";
const LEGACY_FORCED_DATA: &str = "chunks";
const LEVEL_FILE: &str = "level.dat";
const LEVEL_BACKUP: &str = "level.dat_old";
const STORAGE_VERSION: i32 = 19133;
const OVERWORLD_CLOCK: &str = "minecraft:overworld";
const END_CLOCK: &str = "minecraft:the_end";
const ADVANCE_TIME_RULE: &str = "minecraft:advance_time";
const PVP_RULE: &str = "minecraft:pvp";
const SPAWN_MOBS_RULE: &str = "minecraft:spawn_mobs";
const SPAWN_MONSTERS_RULE: &str = "minecraft:spawn_monsters";
const OVERWORLD: &str = "minecraft:overworld";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn read_level_data(world_root: &Path) -> Result<Option<LevelData>, StoreError> {
    read_level(world_root).map_err(AnvilError::into_store_io)
}

pub fn write_level_data(world_root: &Path, data: &LevelData) -> Result<(), StoreError> {
    write_level(world_root, data).map_err(AnvilError::into_store_io)
}

const UID_FILE: &str = "uid.dat";

pub fn read_or_create_world_uuid(world_root: &Path) -> Result<uuid::Uuid, StoreError> {
    let path = world_root.join(UID_FILE);
    match std::fs::read(&path) {
        Ok(bytes) if bytes.len() >= 16 => {
            let mut raw = [0u8; 16];
            raw.copy_from_slice(&bytes[..16]);
            return Ok(uuid::Uuid::from_bytes(raw));
        }
        Ok(_) => tracing::warn!("{} is truncated, writing a new world uuid", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(StoreError::Io(error)),
    }
    let uuid = uuid::Uuid::new_v4();
    std::fs::create_dir_all(world_root)?;
    std::fs::write(&path, uuid.as_bytes())?;
    Ok(uuid)
}

pub(crate) fn saved_data_path(world_root: &Path, name: &str) -> PathBuf {
    let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
    world_root
        .join("data")
        .join(namespace)
        .join(format!("{path}.dat"))
}

pub(crate) fn saved_data_namespaces(world_root: &Path, leaf: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(world_root.join("data")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.path().join(format!("{leaf}.dat")).is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

pub(crate) fn read_gzip_nbt(path: &Path) -> Result<Option<Compound>, AnvilError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let raw = if bytes.starts_with(&[0x1f, 0x8b]) {
        Compression::Gzip.decompress(&bytes)?
    } else {
        bytes
    };
    let mut input = raw.as_slice();
    let (_, root) = read_named(&mut input)?;
    Ok(Some(root))
}

pub(crate) fn write_gzip_nbt(
    path: &Path,
    root: &Compound,
    backup: Option<&Path>,
) -> Result<(), AnvilError> {
    let mut root = root.clone();
    rspigot_domain::bundle::strip_runtime_selection(&mut root);
    let mut raw = Vec::new();
    write_named(&mut raw, "", &root);
    let packed = Compression::Gzip.compress(&raw)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(
        ".{}.{}-{unique}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("data"),
        std::process::id()
    ));
    let result = std::fs::write(&temporary, &packed).and_then(|()| {
        if let Some(backup) = backup
            && path.exists()
        {
            std::fs::rename(path, backup)?;
        }
        std::fs::rename(&temporary, path)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    Ok(result?)
}

fn check_data_version(root: &Compound, what: &str) -> Result<(), AnvilError> {
    match root.get_i64("DataVersion") {
        Some(version) if version > i64::from(DATA_VERSION) => Err(AnvilError::corrupt(format!(
            "{what} has data version {version}, newer than the supported {DATA_VERSION}"
        ))),
        _ => Ok(()),
    }
}

fn load_level_root(world_root: &Path) -> Result<Option<(Compound, bool)>, AnvilError> {
    let current = world_root.join(LEVEL_FILE);
    let backup = world_root.join(LEVEL_BACKUP);
    match read_gzip_nbt(&current) {
        Ok(Some(root)) => Ok(Some((root, true))),
        Ok(None) => Ok(read_gzip_nbt(&backup)?.map(|root| (root, false))),
        Err(error) => {
            tracing::warn!(path = %current.display(), %error, "failed to load world data, trying the previous copy");
            match read_gzip_nbt(&backup) {
                Ok(Some(root)) => Ok(Some((root, false))),
                _ => Err(error),
            }
        }
    }
}

pub(crate) fn optional_saved_data(world_root: &Path, name: &str) -> Option<Compound> {
    let file = match read_gzip_nbt(&saved_data_path(world_root, name)) {
        Ok(Some(file)) => file,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(name, %error, "ignoring unreadable world data file");
            return None;
        }
    };
    match datafix::upgrade_checked(DataKind::SavedData, file) {
        Ok(upgraded) => upgraded.compound.get_compound("data").cloned(),
        Err(error) => {
            tracing::warn!(name, %error, "ignoring world data file with an unsupported version");
            None
        }
    }
}

const LEVEL_SAVED_DATA: [(&str, &str); 9] = [
    ("dragon_fight", "ender_dragon_fight"),
    ("wandering_trader_migration_data", "wandering_trader"),
    ("CustomBossEvents", "custom_boss_events"),
    ("weather_data", "weather"),
    ("scheduled_events", "scheduled_events"),
    ("world_border", "world_border"),
    ("game_rules", "game_rules"),
    ("world_gen_settings", "world_gen_settings"),
    ("world_clocks", "world_clocks"),
];

fn upgrade_level_root(root: Compound) -> Result<Compound, AnvilError> {
    Ok(datafix::upgrade_checked(DataKind::Level, root)?.compound)
}

fn migrate_level_root(world_root: &Path, root: Compound) -> Result<Compound, AnvilError> {
    let old = datafix::stored_version(DataKind::Level, &root).is_some_and(|v| v < DATA_VERSION);
    let mut root = upgrade_level_root(root)?;
    if !old {
        return Ok(root);
    }
    let Some(data) = compound_mut(&mut root, "Data") else {
        return Ok(root);
    };
    for (key, file) in LEVEL_SAVED_DATA {
        let Some(Tag::Compound(extracted)) = data.remove(key) else {
            continue;
        };
        if !saved_data_path(world_root, file).exists() {
            update_saved_data(world_root, file, |stored| {
                *stored = extracted;
                true
            })?;
        }
    }
    Ok(root)
}

fn compound_mut<'a>(root: &'a mut Compound, key: &str) -> Option<&'a mut Compound> {
    root.get_mut(key).and_then(Tag::as_compound_mut)
}

fn read_level(world_root: &Path) -> Result<Option<LevelData>, AnvilError> {
    let Some((root, _)) = load_level_root(world_root)? else {
        return Ok(None);
    };
    check_data_version(
        root.get_compound("Data")
            .ok_or_else(|| AnvilError::corrupt("level.dat has no Data compound"))?,
        "level.dat",
    )?;
    let root = upgrade_level_root(root)?;
    let data = root
        .get_compound("Data")
        .ok_or_else(|| AnvilError::corrupt("level.dat has no Data compound"))?;
    let saved = |name: &str, key: &str| {
        optional_saved_data(world_root, name).or_else(|| data.get_compound(key).cloned())
    };
    let mut level = LevelData::default();
    if let Some(name) = data.get_str("LevelName") {
        name.clone_into(&mut level.name);
    }
    let (spawn, angle, pitch) = read_spawn(data);
    level.spawn = if data.get_bool("initialized").unwrap_or(true) {
        spawn
    } else {
        None
    };
    level.spawn_angle = angle.unwrap_or(level.spawn_angle);
    level.spawn_pitch = pitch.unwrap_or(level.spawn_pitch);
    level.difficulty_locked = data
        .get_compound("difficulty_settings")
        .and_then(|settings| settings.get("locked"))
        .and_then(flag)
        .unwrap_or(false);
    level.game_time = data.get_i64("Time").unwrap_or(level.game_time);
    level.day_time = data.get_i64("DayTime").unwrap_or(level.day_time);
    level.raining = data.get_bool("raining").unwrap_or(level.raining);
    level.thundering = data.get_bool("thundering").unwrap_or(level.thundering);
    level.clear_weather_time = data
        .get_i32("clearWeatherTime")
        .unwrap_or(level.clear_weather_time);
    level.rain_time = data.get_i32("rainTime").unwrap_or(level.rain_time);
    level.thunder_time = data.get_i32("thunderTime").unwrap_or(level.thunder_time);
    if let Some(rule) = data
        .get_compound("GameRules")
        .and_then(|rules| rules.get("doDaylightCycle"))
    {
        level.daylight_cycle = flag(rule).unwrap_or(level.daylight_cycle);
    }
    if let Some(seed) = data
        .get_compound("WorldGenSettings")
        .and_then(|settings| settings.get_i64("seed"))
    {
        level.seed = seed;
    }
    if let Some(settings) = saved("world_gen_settings", "world_gen_settings")
        && let Some(seed) = settings.get_i64("seed")
    {
        level.seed = seed;
    }
    if let Some(rules) = saved("game_rules", "game_rules") {
        let rule = |key: &str, current: bool| rules.get(key).and_then(flag).unwrap_or(current);
        level.daylight_cycle = rule(ADVANCE_TIME_RULE, level.daylight_cycle);
        level.spawn_mobs = rule(SPAWN_MOBS_RULE, level.spawn_mobs);
        level.spawn_monsters = rule(SPAWN_MONSTERS_RULE, level.spawn_monsters);
        let mut stored = GameRules::default();
        for (name, current) in GameRules::default().values() {
            let key = format!("minecraft:{name}");
            let value = match current {
                RuleValue::Flag(_) => rules.get(&key).and_then(flag).map(RuleValue::Flag),
                RuleValue::Number(_) => rules.get_i32(&key).map(RuleValue::Number),
            };
            if let Some(value) = value {
                stored.assign(name, value);
            }
        }
        level.rules = Some(stored);
        level.pvp = rules.get(PVP_RULE).and_then(flag);
    }
    if let Some(weather) = saved("weather", "weather_data") {
        level.raining = weather.get_bool("raining").unwrap_or(level.raining);
        level.thundering = weather.get_bool("thundering").unwrap_or(level.thundering);
        level.clear_weather_time = weather
            .get_i32("clear_weather_time")
            .unwrap_or(level.clear_weather_time);
        level.rain_time = weather.get_i32("rain_time").unwrap_or(level.rain_time);
        level.thunder_time = weather
            .get_i32("thunder_time")
            .unwrap_or(level.thunder_time);
    }
    if let Some(clocks) = saved("world_clocks", "world_clocks")
        && let Some(ticks) = clocks
            .get_compound(OVERWORLD_CLOCK)
            .and_then(|clock| clock.get_i64("total_ticks"))
    {
        level.day_time = ticks;
    }
    if let Some(clock) = saved("world_clocks", "world_clocks")
        .as_ref()
        .and_then(|clocks| clocks.get_compound(OVERWORLD_CLOCK))
    {
        level.clock.rate = clock
            .get_f64("rate")
            .map_or(level.clock.rate, |rate| rate as f32);
        level.clock.partial_tick = clock
            .get_f64("partial_tick")
            .map_or(level.clock.partial_tick, |partial| partial as f32);
        level.clock.paused = clock.get_bool("paused").unwrap_or(level.clock.paused);
    }
    if let Some(clock) = saved("world_clocks", "world_clocks")
        .as_ref()
        .and_then(|clocks| clocks.get_compound(END_CLOCK))
    {
        let mut runtime = rspigot_domain::world_clock::ClockRuntime::default();
        runtime.rate = clock
            .get_f64("rate")
            .map_or(runtime.rate, |rate| rate as f32);
        runtime.partial_tick = clock
            .get_f64("partial_tick")
            .map_or(runtime.partial_tick, |partial| partial as f32);
        runtime.paused = clock.get_bool("paused").unwrap_or(runtime.paused);
        level.end_clock = Some((clock.get_i64("total_ticks").unwrap_or(0), runtime));
    }
    level.raids = optional_saved_data(world_root, "raids");
    level.plugin_data = optional_saved_data(world_root, "rspigot_plugin_data");
    level.scoreboard = optional_saved_data(world_root, "scoreboard");
    level.dragon_fight = saved("ender_dragon_fight", "dragon_fight");
    level.custom_boss_events = saved("custom_boss_events", "CustomBossEvents");
    level.forced_chunks = optional_saved_data(world_root, FORCED_TICKETS_DATA)
        .or_else(|| optional_saved_data(world_root, LEGACY_FORCED_DATA));
    level.world_border = saved("world_border", "world_border");
    level.scheduled_events = saved("scheduled_events", "scheduled_events");
    level.data_packs = read_data_packs(data);
    Ok(Some(level))
}

fn read_data_packs(data: &Compound) -> Option<DataPackLists> {
    let packs = data.get_compound("DataPacks")?;
    let names = |key: &str| -> Vec<String> {
        packs
            .get_list(key)
            .unwrap_or_default()
            .iter()
            .filter_map(|tag| tag.as_str().map(str::to_owned))
            .collect()
    };
    Some(DataPackLists {
        enabled: names("Enabled"),
        disabled: names("Disabled"),
    })
}

fn write_data_packs(data: &mut Compound, lists: &DataPackLists) {
    let mut packs = match data.remove("DataPacks") {
        Some(Tag::Compound(packs)) => packs,
        _ => Compound::new(),
    };
    let names = |values: &[String]| {
        Tag::List(
            values
                .iter()
                .map(|name| Tag::String(name.clone()))
                .collect(),
        )
    };
    packs.insert("Enabled", names(&lists.enabled));
    packs.insert("Disabled", names(&lists.disabled));
    data.insert("DataPacks", packs);
}

fn flag(tag: &Tag) -> Option<bool> {
    match tag {
        Tag::String(text) => match text.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        other => other.as_i64().map(|value| value != 0),
    }
}

type SpawnFields = (Option<BlockPos>, Option<f32>, Option<f32>);

fn read_spawn(data: &Compound) -> SpawnFields {
    if let Some(spawn) = data.get_compound("spawn") {
        let pos = match spawn.get_int_array("pos") {
            Some([x, y, z]) => Some(BlockPos::new(*x, *y, *z)),
            _ => None,
        };
        return (
            pos,
            spawn.get_f64("yaw").map(|yaw| yaw as f32),
            spawn.get_f64("pitch").map(|pitch| pitch as f32),
        );
    }
    let legacy = match (
        data.get_i32("SpawnX"),
        data.get_i32("SpawnY"),
        data.get_i32("SpawnZ"),
    ) {
        (Some(x), Some(y), Some(z)) => Some(BlockPos::new(x, y, z)),
        _ => None,
    };
    (
        legacy,
        data.get_f64("SpawnAngle").map(|angle| angle as f32),
        None,
    )
}

fn write_level(world_root: &Path, level: &LevelData) -> Result<(), AnvilError> {
    let loaded = load_level_root(world_root)?;
    let fresh = loaded.is_none();
    let rotate_backup = loaded
        .as_ref()
        .is_some_and(|(_, from_current)| *from_current);
    let existing = match loaded {
        Some((root, _)) => {
            check_data_version(
                root.get_compound("Data")
                    .ok_or_else(|| AnvilError::corrupt("level.dat has no Data compound"))?,
                "level.dat",
            )?;
            Some(migrate_level_root(world_root, root)?)
        }
        None => None,
    };
    update_saved_data(world_root, "world_gen_settings", |data| {
        let mut changed = data.get("seed") != Some(&Tag::Long(level.seed));
        data.insert("seed", level.seed);
        for (key, value) in [("generate_structures", true), ("bonus_chest", false)] {
            if !data.contains_key(key) {
                data.insert(key, value);
                changed = true;
            }
        }
        if !data.contains_key("dimensions") {
            data.insert("dimensions", Compound::new());
            changed = true;
        }
        changed
    })?;
    update_saved_data(world_root, "game_rules", |data| {
        let mut changed = false;
        for (key, value) in [
            (ADVANCE_TIME_RULE, level.daylight_cycle),
            (SPAWN_MOBS_RULE, level.spawn_mobs),
            (SPAWN_MONSTERS_RULE, level.spawn_monsters),
        ] {
            changed |= data.get_bool(key) != Some(value);
            data.insert(key, value);
        }
        if let Some(pvp) = level.pvp {
            changed |= data.get_bool(PVP_RULE) != Some(pvp);
            data.insert(PVP_RULE, pvp);
        }
        if let Some(rules) = &level.rules {
            for (name, value) in rules.values() {
                let key = format!("minecraft:{name}");
                match value {
                    RuleValue::Flag(value) => {
                        changed |= data.get_bool(&key) != Some(value);
                        data.insert(key, value);
                    }
                    RuleValue::Number(value) => {
                        changed |= data.get_i32(&key) != Some(value);
                        data.insert(key, value);
                    }
                }
            }
        }
        changed
    })?;
    update_saved_data(world_root, "weather", |data| {
        let mut changed = data.get_bool("raining") != Some(level.raining)
            || data.get_bool("thundering") != Some(level.thundering);
        data.insert("raining", level.raining);
        data.insert("thundering", level.thundering);
        for (key, value) in [
            ("clear_weather_time", level.clear_weather_time),
            ("rain_time", level.rain_time),
            ("thunder_time", level.thunder_time),
        ] {
            changed |= data.get_i32(key) != Some(value);
            data.insert(key, value);
        }
        changed
    })?;
    update_saved_data(world_root, "world_clocks", |data| {
        let mut clock = match data.remove(OVERWORLD_CLOCK) {
            Some(Tag::Compound(clock)) => clock,
            _ => Compound::new()
                .with("partial_tick", 0.0f32)
                .with("rate", 1.0f32)
                .with("paused", false),
        };
        let changed = clock.get("total_ticks") != Some(&Tag::Long(level.day_time))
            || clock.get("rate") != Some(&Tag::Float(level.clock.rate))
            || clock.get("partial_tick") != Some(&Tag::Float(level.clock.partial_tick))
            || clock.get_bool("paused") != Some(level.clock.paused);
        clock.insert("total_ticks", level.day_time);
        clock.insert("rate", level.clock.rate);
        clock.insert("partial_tick", level.clock.partial_tick);
        clock.insert("paused", level.clock.paused);
        data.insert(OVERWORLD_CLOCK, clock);
        let mut changed = changed;
        if let Some((ticks, runtime)) = level.end_clock {
            let mut end = match data.remove(END_CLOCK) {
                Some(Tag::Compound(end)) => end,
                _ => Compound::new(),
            };
            changed |= end.get("total_ticks") != Some(&Tag::Long(ticks))
                || end.get("rate") != Some(&Tag::Float(runtime.rate))
                || end.get("partial_tick") != Some(&Tag::Float(runtime.partial_tick))
                || end.get_bool("paused") != Some(runtime.paused);
            end.insert("total_ticks", ticks);
            end.insert("rate", runtime.rate);
            end.insert("partial_tick", runtime.partial_tick);
            end.insert("paused", runtime.paused);
            data.insert(END_CLOCK, end);
        }
        changed
    })?;
    if let Some(fight) = &level.dragon_fight {
        update_saved_data(world_root, "ender_dragon_fight", |data| {
            let changed = data != fight;
            data.clone_from(fight);
            changed
        })?;
    }
    if let Some(held) = &level.plugin_data {
        update_saved_data(world_root, "rspigot_plugin_data", |data| {
            let changed = data != held;
            data.clone_from(held);
            changed
        })?;
    }
    if let Some(raids) = &level.raids {
        update_saved_data(world_root, "raids", |data| {
            let changed = data != raids;
            data.clone_from(raids);
            changed
        })?;
    }
    if let Some(events) = &level.custom_boss_events {
        update_saved_data(world_root, "custom_boss_events", |data| {
            let changed = data != events;
            data.clone_from(events);
            changed
        })?;
    }
    if let Some(forced) = &level.forced_chunks {
        update_saved_data(world_root, FORCED_TICKETS_DATA, |data| {
            let changed = data != forced;
            data.clone_from(forced);
            changed
        })?;
    }
    if let Some(border) = &level.world_border {
        update_saved_data(world_root, "world_border", |data| {
            let changed = data != border;
            data.clone_from(border);
            changed
        })?;
    }
    if let Some(events) = &level.scheduled_events {
        update_saved_data(world_root, "scheduled_events", |data| {
            let changed = data != events;
            data.clone_from(events);
            changed
        })?;
    }
    if let Some(scoreboard) = &level.scoreboard {
        update_saved_data(world_root, "scoreboard", |data| {
            let changed = data != scoreboard;
            data.clone_from(scoreboard);
            changed
        })?;
    }
    let mut root = existing.unwrap_or_default();
    let mut data = match root.remove("Data") {
        Some(Tag::Compound(data)) => data,
        _ => Compound::new(),
    };
    apply_level_fields(&mut data, level, fresh);
    if let Some(lists) = &level.data_packs {
        write_data_packs(&mut data, lists);
    }
    root.insert("Data", data);
    let backup = world_root.join(LEVEL_BACKUP);
    write_gzip_nbt(
        &world_root.join(LEVEL_FILE),
        &root,
        rotate_backup.then_some(backup.as_path()),
    )
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn apply_level_fields(data: &mut Compound, level: &LevelData, fresh: bool) {
    if fresh {
        data.insert(
            "ServerBrands",
            Tag::List(vec![Tag::String("rspigot".to_owned())]),
        );
        data.insert("WasModded", false);
        data.insert("GameType", 0);
        data.insert("allowCommands", false);
        data.insert(
            "difficulty_settings",
            Compound::new()
                .with("difficulty", "easy")
                .with("hardcore", false)
                .with("locked", level.difficulty_locked),
        );
        data.insert(
            "DataPacks",
            Compound::new()
                .with(
                    "Enabled",
                    Tag::List(vec![Tag::String("vanilla".to_owned())]),
                )
                .with("Disabled", Tag::List(Vec::new())),
        );
        data.insert(
            "enabled_features",
            Tag::List(vec![Tag::String("minecraft:vanilla".to_owned())]),
        );
    }
    data.insert(
        "Version",
        Compound::new()
            .with("Name", GAME_VERSION_NAME)
            .with("Id", DATA_VERSION)
            .with("Snapshot", false)
            .with("Series", SERIES),
    );
    let mut history = match data.remove("version_history") {
        Some(Tag::List(history)) => history,
        _ => Vec::new(),
    };
    if history.last().and_then(Tag::as_i64) != Some(i64::from(DATA_VERSION)) {
        history.push(Tag::Int(DATA_VERSION));
    }
    data.insert("version_history", Tag::List(history));
    data.insert("DataVersion", DATA_VERSION);
    let mut spawn = match data.remove("spawn") {
        Some(Tag::Compound(spawn)) => spawn,
        _ => Compound::new(),
    };
    if !spawn.contains_key("dimension") {
        spawn.insert("dimension", OVERWORLD);
    }
    match level.spawn {
        Some(pos) => {
            spawn.insert("pos", Tag::IntArray(vec![pos.x, pos.y, pos.z]));
        }
        None if !spawn.contains_key("pos") => {
            spawn.insert("pos", Tag::IntArray(vec![0, 0, 0]));
        }
        None => {}
    }
    spawn.insert("yaw", level.spawn_angle);
    spawn.insert("pitch", level.spawn_pitch);
    data.insert("spawn", spawn);
    if !fresh {
        match data.get_mut("difficulty_settings") {
            Some(Tag::Compound(settings)) => {
                settings.insert("locked", level.difficulty_locked);
            }
            _ => {
                data.insert(
                    "difficulty_settings",
                    Compound::new()
                        .with("difficulty", "easy")
                        .with("hardcore", false)
                        .with("locked", level.difficulty_locked),
                );
            }
        }
    }
    data.insert("Time", level.game_time);
    data.insert("LastPlayed", now_millis());
    data.insert("LevelName", level.name.as_str());
    data.insert("version", STORAGE_VERSION);
    data.insert("initialized", level.spawn.is_some());
}

pub(crate) fn update_saved_data(
    world_root: &Path,
    name: &str,
    update: impl FnOnce(&mut Compound) -> bool,
) -> Result<bool, AnvilError> {
    let path = saved_data_path(world_root, name);
    let existing = match read_gzip_nbt(&path) {
        Ok(existing) => existing,
        Err(AnvilError::Io(error)) => return Err(error.into()),
        Err(error) => {
            tracing::warn!(name, %error, "replacing an unreadable world data file");
            None
        }
    };
    let existed = existing.is_some();
    let mut root = existing.unwrap_or_default();
    if root.contains_key("DataVersion") {
        root = datafix::upgrade_checked(DataKind::SavedData, root)?.compound;
    }
    let mut data = match root.remove("data") {
        Some(Tag::Compound(data)) => data,
        _ => Compound::new(),
    };
    let changed = update(&mut data);
    if existed && !changed {
        return Ok(false);
    }
    root.insert("data", data);
    if !root.contains_key("DataVersion") {
        root.insert("DataVersion", DATA_VERSION);
    }
    write_gzip_nbt(&path, &root, None)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use rspigot_domain::BlockPos;
    use rspigot_nbt::Tag;

    fn sample() -> LevelData {
        LevelData {
            name: "Test World".to_owned(),
            seed: -1_234_567_890_123,
            spawn: Some(BlockPos::new(10, 70, -20)),
            spawn_angle: 90.5,
            spawn_pitch: -12.25,
            game_time: 123_456,
            day_time: 6000,
            clock: Default::default(),
            end_clock: None,
            daylight_cycle: false,
            raining: true,
            thundering: true,
            rain_level: 0.0,
            thunder_level: 0.0,
            clear_weather_time: 0,
            rain_time: 0,
            thunder_time: 0,
            spawn_mobs: true,
            spawn_monsters: false,
            rules: Some(GameRules::default()),
            pvp: None,
            uuid: None,
            raids: None,
            scoreboard: None,
            dragon_fight: None,
            custom_boss_events: None,
            forced_chunks: None,
            world_border: None,
            scheduled_events: None,
            plugin_data: None,
            difficulty_locked: false,
            data_packs: Some(DataPackLists {
                enabled: vec!["vanilla".to_owned()],
                disabled: Vec::new(),
            }),
        }
    }

    fn read_file(root: &Path, relative: &str) -> Compound {
        read_gzip_nbt(&root.join(relative)).unwrap().unwrap()
    }

    fn write_file(root: &Path, relative: &str, compound: &Compound) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut raw = Vec::new();
        rspigot_nbt::write_named(&mut raw, "", compound);
        let packed = crate::Compression::Gzip.compress(&raw).unwrap();
        std::fs::write(path, packed).unwrap();
    }

    #[test]
    fn every_game_rule_is_saved_in_the_game_rules_data_and_read_back() {
        let dir = TempDir::new("level-rules");
        let root = dir.path().join("world");
        let rules = GameRules {
            water_source_conversion: false,
            lava_source_conversion: true,
            respawn_radius: 3,
            max_entity_cramming: 0,
            keep_inventory: true,
            random_tick_speed: 9,
            ..GameRules::default()
        };
        let level = LevelData {
            rules: Some(rules),
            pvp: Some(false),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let saved = read_file(&root, "data/minecraft/game_rules.dat");
        let data = saved.get_compound("data").unwrap();
        assert_eq!(
            data.get_bool("minecraft:water_source_conversion"),
            Some(false)
        );
        assert_eq!(
            data.get_bool("minecraft:lava_source_conversion"),
            Some(true)
        );
        assert_eq!(data.get_i32("minecraft:respawn_radius"), Some(3));
        assert_eq!(data.get_i32("minecraft:max_entity_cramming"), Some(0));
        assert_eq!(data.get_bool("minecraft:pvp"), Some(false));
        assert_eq!(data.get_bool("minecraft:spawn_monsters"), Some(false));
        let read = read_level_data(&root).unwrap().unwrap();
        assert_eq!(read.rules, Some(rules));
        assert_eq!(read.pvp, Some(false));
        assert!(!read.spawn_monsters);
    }

    #[test]
    fn game_rules_missing_from_the_data_keep_their_vanilla_defaults() {
        let dir = TempDir::new("level-rules-partial");
        let root = dir.path().join("world");
        write_level_data(&root, &sample()).unwrap();
        let mut saved = read_file(&root, "data/minecraft/game_rules.dat");
        let mut data = saved.get_compound("data").unwrap().clone();
        data.insert("minecraft:respawn_radius", 4);
        saved.insert("data", data);
        write_file(&root, "data/minecraft/game_rules.dat", &saved);
        let read = read_level_data(&root).unwrap().unwrap();
        let rules = read.rules.unwrap();
        assert_eq!(rules.respawn_radius, 4);
        assert!(rules.water_source_conversion);
        assert_eq!(rules.players_nether_portal_default_delay, 80);
    }

    #[test]
    fn the_data_pack_lists_are_written_read_and_kept() {
        let dir = TempDir::new("level-packs");
        let root = dir.path().join("world");
        let lists = DataPackLists {
            enabled: vec![
                "vanilla".to_owned(),
                "file/b".to_owned(),
                "file/a".to_owned(),
            ],
            disabled: vec!["file/c".to_owned()],
        };
        let level = LevelData {
            data_packs: Some(lists.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let data = read_file(&root, "level.dat");
        let packs = data
            .get_compound("Data")
            .and_then(|data| data.get_compound("DataPacks"))
            .unwrap();
        let names = |key: &str| -> Vec<String> {
            packs
                .get_list(key)
                .unwrap()
                .iter()
                .map(|tag| tag.as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(names("Enabled"), lists.enabled);
        assert_eq!(names("Disabled"), lists.disabled);
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
        let untouched = LevelData {
            data_packs: None,
            game_time: 5,
            ..sample()
        };
        write_level_data(&root, &untouched).unwrap();
        let kept = read_level_data(&root).unwrap().unwrap();
        assert_eq!(kept.data_packs, Some(lists));
    }

    #[test]
    fn scheduled_events_are_saved_in_their_own_data_file_and_read_back() {
        let dir = TempDir::new("level-scheduled");
        let root = dir.path().join("world");
        let events = Compound::new().with(
            "events",
            Tag::List(vec![Tag::Compound(
                Compound::new()
                    .with("id", "t:later")
                    .with("trigger_time", 200i64)
                    .with(
                        "callback",
                        Compound::new()
                            .with("type", "minecraft:function")
                            .with("id", "t:later"),
                    ),
            )]),
        );
        let level = LevelData {
            scheduled_events: Some(events.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/scheduled_events.dat");
        assert_eq!(file.get_compound("data"), Some(&events));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
    }

    #[test]
    fn missing_world_reads_as_none() {
        let dir = TempDir::new("level-none");
        assert!(read_level_data(dir.path()).unwrap().is_none());
        assert!(
            read_level_data(&dir.path().join("absent"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_locked_difficulty_is_written_as_one_and_read_back() {
        let dir = TempDir::new("level-locked");
        let root = dir.path().join("world");
        let locked = LevelData {
            difficulty_locked: true,
            ..sample()
        };
        write_level_data(&root, &locked).unwrap();
        let settings = read_file(&root, "level.dat")
            .get_compound("Data")
            .unwrap()
            .get_compound("difficulty_settings")
            .unwrap()
            .clone();
        assert_eq!(settings.get_i64("locked"), Some(1));
        assert_eq!(settings.get_str("difficulty"), Some("easy"));
        assert!(read_level_data(&root).unwrap().unwrap().difficulty_locked);
    }

    #[test]
    fn rewriting_a_level_keeps_difficulty_and_hardcore_while_updating_locked() {
        let dir = TempDir::new("level-locked-merge");
        let root = dir.path().join("world");
        write_file(&root, "level.dat", &vanilla_level());
        let unlocked = LevelData {
            difficulty_locked: false,
            ..sample()
        };
        write_level_data(&root, &unlocked).unwrap();
        let data = read_file(&root, "level.dat");
        let settings = data
            .get_compound("Data")
            .unwrap()
            .get_compound("difficulty_settings")
            .unwrap();
        assert_eq!(settings.get_str("difficulty"), Some("hard"));
        assert_eq!(settings.get_bool("hardcore"), Some(false));
        assert_eq!(settings.get_i64("locked"), Some(0));
        assert!(!read_level_data(&root).unwrap().unwrap().difficulty_locked);
    }

    #[test]
    fn a_level_without_locked_reads_as_unlocked() {
        let dir = TempDir::new("level-no-locked");
        let root = dir.path().join("world");
        let mut level = vanilla_level();
        let data = compound_mut(&mut level, "Data").unwrap();
        data.insert(
            "difficulty_settings",
            Compound::new().with("difficulty", "hard"),
        );
        write_file(&root, "level.dat", &level);
        assert!(!read_level_data(&root).unwrap().unwrap().difficulty_locked);
    }

    #[test]
    fn fresh_world_round_trips() {
        let dir = TempDir::new("level-fresh");
        let root = dir.path().join("world");
        write_level_data(&root, &sample()).unwrap();
        assert_eq!(read_level_data(&root).unwrap(), Some(sample()));
        let again = LevelData {
            game_time: 999,
            raining: false,
            ..sample()
        };
        write_level_data(&root, &again).unwrap();
        assert_eq!(read_level_data(&root).unwrap(), Some(again));
    }

    #[test]
    fn raids_are_saved_in_their_own_data_file_and_read_back() {
        let dir = TempDir::new("level-raids");
        let root = dir.path().join("world");
        let raids = Compound::new()
            .with(
                "raids",
                Tag::List(vec![Tag::Compound(
                    Compound::new()
                        .with("id", 2)
                        .with("status", "ongoing")
                        .with("center", Tag::IntArray(vec![8, 64, 8])),
                )]),
            )
            .with("next_id", 2)
            .with("tick", 400);
        let level = LevelData {
            raids: Some(raids.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/raids.dat");
        assert_eq!(file.get_compound("data"), Some(&raids));
        assert_eq!(file.get_i32("DataVersion"), Some(5023));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
        let without = LevelData {
            raids: None,
            dragon_fight: None,
            ..sample()
        };
        write_level_data(&root, &without).unwrap();
        let kept = read_level_data(&root).unwrap().unwrap();
        assert_eq!(kept.raids, Some(raids));
    }

    #[test]
    fn plugin_data_is_saved_in_its_own_data_file_and_read_back() {
        let dir = TempDir::new("level-plugin-data");
        let root = dir.path().join("world");
        let held = Compound::new().with("plugin:mode", "arena");
        let level = LevelData {
            plugin_data: Some(held.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/rspigot_plugin_data.dat");
        assert_eq!(file.get_compound("data"), Some(&held));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
    }

    #[test]
    fn the_scoreboard_is_saved_in_its_own_data_file_and_read_back() {
        let dir = TempDir::new("level-scoreboard");
        let root = dir.path().join("world");
        let scoreboard = Compound::new()
            .with("Objectives", Tag::List(Vec::new()))
            .with("PlayerScores", Tag::List(Vec::new()))
            .with("DisplaySlots", Compound::new())
            .with("Teams", Tag::List(Vec::new()));
        let level = LevelData {
            scoreboard: Some(scoreboard.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/scoreboard.dat");
        assert_eq!(file.get_compound("data"), Some(&scoreboard));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
    }

    #[test]
    fn custom_boss_events_are_saved_in_their_own_data_file_and_read_back() {
        let dir = TempDir::new("level-boss-events");
        let root = dir.path().join("world");
        let events = Compound::new().with(
            "minecraft:raid",
            Compound::new().with("Name", "Raid").with("Max", 10),
        );
        let level = LevelData {
            custom_boss_events: Some(events.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/custom_boss_events.dat");
        assert_eq!(file.get_compound("data"), Some(&events));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
    }

    #[test]
    fn forced_chunks_are_saved_in_the_chunk_tickets_data_file_and_read_back() {
        let dir = TempDir::new("level-forced-chunks");
        let root = dir.path().join("world");
        let forced = Compound::new().with(
            "tickets",
            Tag::List(vec![Tag::Compound(
                Compound::new()
                    .with("type", "minecraft:forced")
                    .with("level", 31)
                    .with("ticks_left", 0_i64)
                    .with("chunk_pos", Tag::IntArray(vec![1, 1])),
            )]),
        );
        let level = LevelData {
            forced_chunks: Some(forced.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/chunk_tickets.dat");
        assert_eq!(file.get_compound("data"), Some(&forced));
        assert!(!root.join("data/minecraft/chunks.dat").exists());
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
    }

    #[test]
    fn forced_chunks_of_the_legacy_chunks_file_are_read_when_there_is_no_ticket_file() {
        let dir = TempDir::new("level-legacy-forced-chunks");
        let root = dir.path().join("world");
        write_level_data(&root, &sample()).unwrap();
        let legacy = Compound::new().with("Forced", Tag::LongArray(vec![4_294_967_297]));
        update_saved_data(&root, "chunks", |data| {
            data.clone_from(&legacy);
            true
        })
        .unwrap();
        let read = read_level_data(&root).unwrap().unwrap();
        assert_eq!(read.forced_chunks, Some(legacy));
    }

    #[test]
    fn the_weather_timers_are_saved_and_read_back() {
        let dir = TempDir::new("level-weather-timers");
        let root = dir.path().join("world");
        let level = LevelData {
            clear_weather_time: 11,
            rain_time: 22,
            thunder_time: 33,
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/weather.dat");
        let weather = file.get_compound("data").unwrap();
        assert_eq!(weather.get_i32("clear_weather_time"), Some(11));
        assert_eq!(weather.get_i32("rain_time"), Some(22));
        assert_eq!(weather.get_i32("thunder_time"), Some(33));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
    }

    #[test]
    fn the_weather_timers_are_read_from_a_legacy_level_file() {
        let dir = TempDir::new("level-weather-legacy");
        let root = dir.path();
        write_file(
            root,
            "level.dat",
            &Compound::new().with("DataVersion", 5023).with(
                "Data",
                Compound::new()
                    .with("LevelName", "Old")
                    .with("clearWeatherTime", 5)
                    .with("rainTime", 6)
                    .with("thunderTime", 7),
            ),
        );
        let level = read_level_data(root).unwrap().unwrap();
        assert_eq!(
            (
                level.clear_weather_time,
                level.rain_time,
                level.thunder_time
            ),
            (5, 6, 7)
        );
    }

    #[test]
    fn the_world_border_is_saved_in_its_own_data_file_and_read_back() {
        let dir = TempDir::new("level-world-border");
        let root = dir.path().join("world");
        let border = Compound::new()
            .with("center_x", 1.5f64)
            .with("size", 100.0f64)
            .with("lerp_time", 0i64);
        let level = LevelData {
            world_border: Some(border.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/world_border.dat");
        assert_eq!(file.get_compound("data"), Some(&border));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
    }

    #[test]
    fn the_dragon_fight_is_saved_in_its_own_data_file_and_read_back() {
        let dir = TempDir::new("level-fight");
        let root = dir.path().join("world");
        let fight = Compound::new()
            .with("needs_state_scanning", false)
            .with("dragon_killed", true)
            .with("previously_killed", true)
            .with("respawn_time", 0)
            .with("exit_portal_location", Tag::IntArray(vec![0, 63, 0]))
            .with("gateways", Tag::List(vec![Tag::Int(3), Tag::Int(9)]));
        let level = LevelData {
            dragon_fight: Some(fight.clone()),
            ..sample()
        };
        write_level_data(&root, &level).unwrap();
        let file = read_file(&root, "data/minecraft/ender_dragon_fight.dat");
        assert_eq!(file.get_compound("data"), Some(&fight));
        assert_eq!(file.get_i32("DataVersion"), Some(5023));
        assert_eq!(read_level_data(&root).unwrap(), Some(level));
        let without = LevelData {
            dragon_fight: None,
            ..sample()
        };
        write_level_data(&root, &without).unwrap();
        let kept = read_level_data(&root).unwrap().unwrap();
        assert_eq!(kept.dragon_fight, Some(fight));
    }

    #[test]
    fn the_end_clock_is_written_and_read_back() {
        let dir = TempDir::new("level-end-clock");
        let root = dir.path();
        let mut data = sample();
        let runtime = rspigot_domain::world_clock::ClockRuntime {
            rate: 0.5,
            paused: true,
            ..Default::default()
        };
        data.end_clock = Some((321, runtime));
        write_level_data(root, &data).unwrap();
        let back = read_level_data(root).unwrap().unwrap();
        assert_eq!(back.end_clock, Some((321, runtime)));
        let clocks = read_file(root, "data/minecraft/world_clocks.dat");
        let end = clocks
            .get_compound("data")
            .unwrap()
            .get_compound("minecraft:the_end")
            .unwrap();
        assert_eq!(end.get("total_ticks"), Some(&Tag::Long(321)));
    }

    #[test]
    fn the_overworld_clock_keeps_its_rate_and_pause_across_a_restart() {
        let dir = TempDir::new("level-clock-state");
        let root = dir.path();
        let mut data = sample();
        data.clock.rate = 2.5;
        data.clock.paused = true;
        data.clock.partial_tick = 0.25;
        write_level_data(root, &data).unwrap();
        let clocks = read_file(root, "data/minecraft/world_clocks.dat");
        let overworld = clocks
            .get_compound("data")
            .unwrap()
            .get_compound("minecraft:overworld")
            .unwrap();
        assert_eq!(overworld.get("rate"), Some(&Tag::Float(2.5)));
        assert_eq!(overworld.get("paused"), Some(&Tag::Byte(1)));
        let back = read_level_data(root).unwrap().unwrap();
        assert_eq!(back.clock, data.clock);
    }

    #[test]
    fn files_follow_the_26_3_layout() {
        let dir = TempDir::new("level-layout");
        let root = dir.path();
        write_level_data(root, &sample()).unwrap();

        let level = read_file(root, "level.dat");
        let data = level.get_compound("Data").unwrap();
        assert_eq!(data.get_str("LevelName"), Some("Test World"));
        assert_eq!(data.get_i32("DataVersion"), Some(5023));
        assert_eq!(data.get_i64("Time"), Some(123_456));
        assert_eq!(data.get_bool("initialized"), Some(true));
        assert_eq!(data.get_i32("version"), Some(19133));
        assert!(data.get_i64("LastPlayed").unwrap() > 1_600_000_000_000);
        let version = data.get_compound("Version").unwrap();
        assert_eq!(version.get_str("Name"), Some("26.3"));
        assert_eq!(version.get_i32("Id"), Some(5023));
        assert_eq!(version.get_bool("Snapshot"), Some(false));
        assert_eq!(version.get_str("Series"), Some("main"));
        let spawn = data.get_compound("spawn").unwrap();
        assert_eq!(spawn.get_str("dimension"), Some("minecraft:overworld"));
        assert_eq!(spawn.get_int_array("pos"), Some(&[10, 70, -20][..]));
        assert_eq!(spawn.get("yaw"), Some(&Tag::Float(90.5)));
        assert_eq!(spawn.get("pitch"), Some(&Tag::Float(-12.25)));
        assert_eq!(
            data.get_list("version_history"),
            Some(&[Tag::Int(5023)][..])
        );
        assert!(data.get("SpawnX").is_none());
        assert!(data.get("DayTime").is_none());
        assert!(data.get("WorldGenSettings").is_none());

        let settings = read_file(root, "data/minecraft/world_gen_settings.dat");
        assert_eq!(settings.get_i32("DataVersion"), Some(5023));
        let settings = settings.get_compound("data").unwrap();
        assert_eq!(settings.get("seed"), Some(&Tag::Long(-1_234_567_890_123)));
        assert!(settings.get_compound("dimensions").is_some());
        assert!(settings.contains_key("generate_structures"));
        assert!(settings.contains_key("bonus_chest"));

        let weather = read_file(root, "data/minecraft/weather.dat");
        let weather = weather.get_compound("data").unwrap();
        assert_eq!(weather.get_bool("raining"), Some(true));
        assert_eq!(weather.get_bool("thundering"), Some(true));
        assert_eq!(weather.get_i32("rain_time"), Some(0));
        assert_eq!(weather.get_i32("thunder_time"), Some(0));
        assert_eq!(weather.get_i32("clear_weather_time"), Some(0));

        let clocks = read_file(root, "data/minecraft/world_clocks.dat");
        let overworld = clocks
            .get_compound("data")
            .unwrap()
            .get_compound("minecraft:overworld")
            .unwrap();
        assert_eq!(overworld.get("total_ticks"), Some(&Tag::Long(6000)));

        let rules = read_file(root, "data/minecraft/game_rules.dat");
        let rules = rules.get_compound("data").unwrap();
        assert_eq!(rules.get_bool("minecraft:advance_time"), Some(false));
        assert_eq!(rules.get_bool("minecraft:spawn_mobs"), Some(true));
        assert_eq!(rules.get_bool("minecraft:spawn_monsters"), Some(false));
    }

    #[test]
    fn a_level_file_without_a_spawn_pitch_loads_with_the_default() {
        let dir = TempDir::new("level-pitch");
        write_level_data(dir.path(), &sample()).unwrap();
        let mut file = read_file(dir.path(), "level.dat");
        let Some(Tag::Compound(data)) = file.get_mut("Data") else {
            panic!("level data");
        };
        let Some(Tag::Compound(spawn)) = data.get_mut("spawn") else {
            panic!("spawn");
        };
        spawn.remove("pitch");
        write_file(dir.path(), "level.dat", &file);
        let read = read_level_data(dir.path()).unwrap().unwrap();
        assert_eq!(read.spawn_pitch, 0.0);
        assert_eq!(read.spawn_angle, 90.5);
    }

    #[test]
    fn unset_spawn_marks_the_world_uninitialized() {
        let dir = TempDir::new("level-spawn");
        let level = LevelData {
            spawn: None,
            ..sample()
        };
        write_level_data(dir.path(), &level).unwrap();
        let file = read_file(dir.path(), "level.dat");
        let data = file.get_compound("Data").unwrap();
        assert_eq!(data.get_bool("initialized"), Some(false));
        assert!(data.get_compound("spawn").is_some());
        assert_eq!(read_level_data(dir.path()).unwrap(), Some(level));
        write_level_data(dir.path(), &sample()).unwrap();
        assert_eq!(read_level_data(dir.path()).unwrap(), Some(sample()));
    }

    fn vanilla_level() -> Compound {
        Compound::new().with(
            "Data",
            Compound::new()
                .with(
                    "ServerBrands",
                    Tag::List(vec![Tag::String("spigot".into())]),
                )
                .with("WasModded", false)
                .with(
                    "Version",
                    Compound::new()
                        .with("Name", "26.2")
                        .with("Id", 5000)
                        .with("Snapshot", true)
                        .with("Series", "snapshot"),
                )
                .with(
                    "version_history",
                    Tag::List(vec![Tag::Int(4900), Tag::Int(5000)]),
                )
                .with("DataVersion", 5023)
                .with("GameType", 1)
                .with(
                    "spawn",
                    Compound::new()
                        .with("dimension", "minecraft:the_nether")
                        .with("pos", Tag::IntArray(vec![1, 2, 3]))
                        .with("yaw", 12.0f32)
                        .with("pitch", 3.0f32),
                )
                .with("Time", 5i64)
                .with("LastPlayed", 1i64)
                .with("LevelName", "Old Name")
                .with("version", 19133)
                .with("allowCommands", true)
                .with("initialized", true)
                .with(
                    "difficulty_settings",
                    Compound::new()
                        .with("difficulty", "hard")
                        .with("hardcore", false)
                        .with("locked", true),
                )
                .with("Bukkit.Version", "26.3-R0.1-SNAPSHOT")
                .with("BukkitValues", Compound::new().with("plugin:k", 1))
                .with("FutureKey", Tag::LongArray(vec![9, 8])),
        )
    }

    #[test]
    fn rewriting_preserves_unknown_keys_and_files() {
        let dir = TempDir::new("level-preserve");
        let root = dir.path();
        write_file(root, "level.dat", &vanilla_level());
        write_file(
            root,
            "data/minecraft/world_gen_settings.dat",
            &Compound::new().with("DataVersion", 5023).with(
                "data",
                Compound::new()
                    .with("seed", 5i64)
                    .with("generate_structures", false)
                    .with("bonus_chest", true)
                    .with(
                        "dimensions",
                        Compound::new().with(
                            "minecraft:overworld",
                            Compound::new().with("type", "minecraft:overworld"),
                        ),
                    ),
            ),
        );
        write_file(
            root,
            "data/minecraft/game_rules.dat",
            &Compound::new().with("DataVersion", 5023).with(
                "data",
                Compound::new()
                    .with("minecraft:keep_inventory", true)
                    .with("minecraft:advance_time", true)
                    .with("minecraft:random_tick_speed", 7),
            ),
        );
        write_file(
            root,
            "data/minecraft/weather.dat",
            &Compound::new().with("DataVersion", 5023).with(
                "data",
                Compound::new()
                    .with("clear_weather_time", 11)
                    .with("rain_time", 22)
                    .with("thunder_time", 33)
                    .with("raining", false)
                    .with("thundering", false),
            ),
        );
        write_file(
            root,
            "data/minecraft/world_clocks.dat",
            &Compound::new().with("DataVersion", 5023).with(
                "data",
                Compound::new()
                    .with(
                        "minecraft:overworld",
                        Compound::new()
                            .with("total_ticks", 77i64)
                            .with("partial_tick", 0.5f32)
                            .with("rate", 2.0f32)
                            .with("paused", true),
                    )
                    .with(
                        "minecraft:the_end",
                        Compound::new().with("total_ticks", 3i64),
                    ),
            ),
        );

        let before = read_level_data(root).unwrap().unwrap();
        assert_eq!(before.name, "Old Name");
        assert_eq!(before.seed, 5);
        assert_eq!(before.spawn, Some(BlockPos::new(1, 2, 3)));
        assert_eq!(before.spawn_angle, 12.0);
        assert_eq!(before.spawn_pitch, 3.0);
        assert_eq!(before.game_time, 5);
        assert_eq!(before.day_time, 77);
        assert!(before.daylight_cycle);
        assert!(!before.raining);

        let untouched_rules = LevelData {
            rules: None,
            clock: before.clock,
            spawn_pitch: before.spawn_pitch,
            ..sample()
        };
        write_level_data(root, &untouched_rules).unwrap();

        let level = read_file(root, "level.dat");
        let data = level.get_compound("Data").unwrap();
        assert_eq!(data.get_str("LevelName"), Some("Test World"));
        assert_eq!(data.get_i64("Time"), Some(123_456));
        assert_eq!(data.get_i32("GameType"), Some(1));
        assert_eq!(data.get_bool("allowCommands"), Some(true));
        assert_eq!(data.get_str("Bukkit.Version"), Some("26.3-R0.1-SNAPSHOT"));
        assert_eq!(
            data.get_compound("BukkitValues"),
            Some(&Compound::new().with("plugin:k", 1))
        );
        assert_eq!(data.get("FutureKey"), Some(&Tag::LongArray(vec![9, 8])));
        assert_eq!(
            data.get_compound("difficulty_settings")
                .unwrap()
                .get_str("difficulty"),
            Some("hard")
        );
        assert_eq!(
            data.get_list("ServerBrands"),
            Some(&[Tag::String("spigot".into())][..])
        );
        let spawn = data.get_compound("spawn").unwrap();
        assert_eq!(spawn.get_str("dimension"), Some("minecraft:the_nether"));
        assert_eq!(spawn.get_int_array("pos"), Some(&[10, 70, -20][..]));
        assert_eq!(spawn.get("pitch"), Some(&Tag::Float(3.0)));
        let version = data.get_compound("Version").unwrap();
        assert_eq!(version.get_str("Name"), Some("26.3"));
        assert_eq!(version.get_i32("Id"), Some(5023));
        assert_eq!(version.get_bool("Snapshot"), Some(false));
        assert_eq!(
            data.get_list("version_history"),
            Some(&[Tag::Int(4900), Tag::Int(5000), Tag::Int(5023)][..])
        );

        let settings = read_file(root, "data/minecraft/world_gen_settings.dat");
        let settings = settings.get_compound("data").unwrap();
        assert_eq!(settings.get("seed"), Some(&Tag::Long(-1_234_567_890_123)));
        assert_eq!(settings.get_bool("generate_structures"), Some(false));
        assert_eq!(settings.get_bool("bonus_chest"), Some(true));
        assert!(
            settings
                .get_compound("dimensions")
                .unwrap()
                .contains_key("minecraft:overworld")
        );

        let rules = read_file(root, "data/minecraft/game_rules.dat");
        let rules = rules.get_compound("data").unwrap();
        assert_eq!(rules.get_bool("minecraft:advance_time"), Some(false));
        assert_eq!(rules.get_bool("minecraft:keep_inventory"), Some(true));
        assert_eq!(rules.get_i32("minecraft:random_tick_speed"), Some(7));

        let weather = read_file(root, "data/minecraft/weather.dat");
        let weather = weather.get_compound("data").unwrap();
        assert_eq!(weather.get_i32("clear_weather_time"), Some(0));
        assert_eq!(weather.get_i32("rain_time"), Some(0));
        assert_eq!(weather.get_i32("thunder_time"), Some(0));
        assert_eq!(weather.get_bool("raining"), Some(true));
        assert_eq!(weather.get_bool("thundering"), Some(true));

        let clocks = read_file(root, "data/minecraft/world_clocks.dat");
        let clocks = clocks.get_compound("data").unwrap();
        let overworld = clocks.get_compound("minecraft:overworld").unwrap();
        assert_eq!(overworld.get("total_ticks"), Some(&Tag::Long(6000)));
        assert_eq!(overworld.get("partial_tick"), Some(&Tag::Float(0.5)));
        assert_eq!(overworld.get("rate"), Some(&Tag::Float(2.0)));
        assert_eq!(overworld.get_bool("paused"), Some(true));
        assert_eq!(
            clocks
                .get_compound("minecraft:the_end")
                .unwrap()
                .get("total_ticks"),
            Some(&Tag::Long(3))
        );
    }

    #[test]
    fn saved_data_is_only_rewritten_when_it_changes() {
        let dir = TempDir::new("level-skip");
        let changed = update_saved_data(dir.path(), "weather", |data| {
            data.insert("raining", true);
            true
        })
        .unwrap();
        assert!(changed);
        let changed = update_saved_data(dir.path(), "weather", |_| false).unwrap();
        assert!(!changed);
        assert_eq!(
            read_file(dir.path(), "data/minecraft/weather.dat")
                .get_compound("data")
                .unwrap()
                .get_bool("raining"),
            Some(true)
        );
        write_level_data(dir.path(), &sample()).unwrap();
        let before = std::fs::read(saved_data_path(dir.path(), "weather")).unwrap();
        write_level_data(dir.path(), &sample()).unwrap();
        assert_eq!(
            std::fs::read(saved_data_path(dir.path(), "weather")).unwrap(),
            before
        );
    }

    #[test]
    fn pre_26_1_level_dat_reads_best_effort() {
        let dir = TempDir::new("level-legacy");
        write_file(
            dir.path(),
            "level.dat",
            &Compound::new().with(
                "Data",
                Compound::new()
                    .with("DataVersion", 3953)
                    .with("LevelName", "Legacy")
                    .with("SpawnX", 100)
                    .with("SpawnY", 64)
                    .with("SpawnZ", -100)
                    .with("SpawnAngle", 45.0f32)
                    .with("Time", 1000i64)
                    .with("DayTime", 18_000i64)
                    .with("raining", true)
                    .with("thundering", false)
                    .with(
                        "GameRules",
                        Compound::new()
                            .with("doDaylightCycle", "false")
                            .with("keepInventory", "true"),
                    )
                    .with("WorldGenSettings", Compound::new().with("seed", 4242i64)),
            ),
        );
        let level = read_level_data(dir.path()).unwrap().unwrap();
        assert_eq!(level.name, "Legacy");
        assert_eq!(level.seed, 4242);
        assert_eq!(level.spawn, Some(BlockPos::new(100, 64, -100)));
        assert_eq!(level.spawn_angle, 45.0);
        assert_eq!(level.game_time, 1000);
        assert_eq!(level.day_time, 18_000);
        assert!(!level.daylight_cycle);
        assert!(level.raining);
        assert!(!level.thundering);
        assert!(
            level
                .rules
                .as_ref()
                .unwrap()
                .values()
                .iter()
                .any(|(name, value)| *name == "keep_inventory"
                    && matches!(value, RuleValue::Flag(true)))
        );
        write_level_data(dir.path(), &sample()).unwrap();
        let file = read_file(dir.path(), "level.dat");
        let data = file.get_compound("Data").unwrap();
        assert_eq!(data.get_i32("DataVersion"), Some(5023));
        assert!(!data.contains_key("GameRules") && !data.contains_key("SpawnX"));
        assert!(dir.path().join("level.dat_old").exists());
        let rules = read_file(dir.path(), "data/minecraft/game_rules.dat");
        assert!(
            rules
                .get_compound("data")
                .unwrap()
                .contains_key("minecraft:advance_time")
        );
    }

    #[test]
    fn newer_world_versions_are_refused() {
        let dir = TempDir::new("level-newer");
        let mut level = vanilla_level();
        if let Some(Tag::Compound(data)) = level.get_mut("Data") {
            data.insert("DataVersion", 5024);
        }
        write_file(dir.path(), "level.dat", &level);
        assert!(read_level_data(dir.path()).is_err());
        assert!(write_level_data(dir.path(), &sample()).is_err());
    }

    #[test]
    fn the_previous_level_dat_is_kept_and_used_as_fallback() {
        let dir = TempDir::new("level-backup");
        let first = LevelData {
            game_time: 1,
            ..sample()
        };
        let second = LevelData {
            game_time: 2,
            ..sample()
        };
        write_level_data(dir.path(), &first).unwrap();
        assert!(!dir.path().join("level.dat_old").exists());
        write_level_data(dir.path(), &second).unwrap();
        assert!(dir.path().join("level.dat_old").is_file());
        assert_eq!(
            read_file(dir.path(), "level.dat_old")
                .get_compound("Data")
                .unwrap()
                .get_i64("Time"),
            Some(1)
        );
        std::fs::write(dir.path().join("level.dat"), b"garbage").unwrap();
        assert_eq!(read_level_data(dir.path()).unwrap().unwrap().game_time, 1);
        let third = LevelData {
            game_time: 3,
            ..sample()
        };
        write_level_data(dir.path(), &third).unwrap();
        assert_eq!(
            read_file(dir.path(), "level.dat_old")
                .get_compound("Data")
                .unwrap()
                .get_i64("Time"),
            Some(1)
        );
        assert_eq!(read_level_data(dir.path()).unwrap().unwrap().game_time, 3);
        std::fs::write(dir.path().join("level.dat"), b"garbage").unwrap();
        std::fs::remove_file(dir.path().join("level.dat_old")).unwrap();
        assert!(read_level_data(dir.path()).is_err());
        std::fs::remove_file(dir.path().join("level.dat")).unwrap();
        assert!(read_level_data(dir.path()).unwrap().is_none());
    }

    #[test]
    fn no_temporary_files_are_left_behind() {
        let dir = TempDir::new("level-tmp");
        write_level_data(dir.path(), &sample()).unwrap();
        write_level_data(dir.path(), &sample()).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .chain(std::fs::read_dir(dir.path().join("data/minecraft")).unwrap())
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert!(names.iter().all(|n| !n.contains("tmp")), "{names:?}");
    }
}
