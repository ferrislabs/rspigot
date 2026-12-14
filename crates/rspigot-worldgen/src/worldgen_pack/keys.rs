pub(crate) struct Keys {
    pub(crate) read: &'static [&'static str],
    pub(crate) client_only: &'static [&'static str],
    pub(crate) deferred: &'static [&'static str],
}

impl Keys {
    pub(crate) fn knows(&self, key: &str) -> bool {
        self.read.contains(&key) || self.client_only.contains(&key) || self.deferred.contains(&key)
    }
}

pub(crate) const BIOME: Keys = Keys {
    read: &[
        "temperature",
        "downfall",
        "has_precipitation",
        "temperature_modifier",
        "features",
        "carvers",
        "attributes",
        "effects",
    ],
    client_only: &[],
    deferred: &[],
};

pub(crate) const BIOME_EFFECTS: Keys = Keys {
    read: &[],
    client_only: &[
        "water_color",
        "foliage_color",
        "dry_foliage_color",
        "grass_color",
        "grass_color_modifier",
    ],
    deferred: &[],
};

pub(crate) const BIOME_ATTRIBUTES: Keys = Keys {
    read: &[
        "minecraft:gameplay/natural_mob_spawns",
        "minecraft:gameplay/creature_world_gen_spawn_probability",
    ],
    client_only: &[
        "minecraft:visual/sky_color",
        "minecraft:visual/fog_color",
        "minecraft:visual/water_fog_color",
        "minecraft:visual/water_fog_end_distance",
        "minecraft:visual/ambient_particles",
        "minecraft:audio/background_music",
        "minecraft:audio/ambient_sounds",
        "minecraft:audio/music_volume",
        "minecraft:gameplay/increased_fire_burnout",
        "minecraft:gameplay/snow_golem_melts",
        "minecraft:gameplay/can_pillager_patrol_spawn",
    ],
    deferred: &[],
};

pub(crate) const NATURAL_MOB_SPAWNS: Keys = Keys {
    read: &["modifier", "argument"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const SPAWN_ARGUMENT: Keys = Keys {
    read: &["spawn_costs", "spawns_by_category"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const SPAWNER: Keys = Keys {
    read: &["type", "count", "weight"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const DIMENSION_TYPE: Keys = Keys {
    read: &[
        "has_skylight",
        "has_ceiling",
        "has_fixed_time",
        "has_ender_dragon_fight",
        "coordinate_scale",
        "min_y",
        "height",
        "logical_height",
        "infiniburn",
        "default_clock",
        "ambient_light",
        "monster_spawn_block_light_limit",
        "monster_spawn_light_level",
        "attributes",
    ],
    client_only: &["skybox", "cardinal_light"],
    deferred: &["timelines"],
};

pub(crate) const DIMENSION_TYPE_ATTRIBUTES: Keys = Keys {
    read: &[
        "minecraft:gameplay/bed_rule",
        "minecraft:gameplay/straw_bed_rule",
        "minecraft:gameplay/can_start_raid",
        "minecraft:gameplay/fast_lava",
        "minecraft:gameplay/water_evaporates",
        "minecraft:gameplay/respawn_anchor_works",
        "minecraft:gameplay/piglins_zombify",
    ],
    client_only: &[
        "minecraft:audio/ambient_sounds",
        "minecraft:audio/background_music",
        "minecraft:visual/ambient_light_color",
        "minecraft:visual/cloud_color",
        "minecraft:visual/cloud_height",
        "minecraft:visual/default_dripstone_particle",
        "minecraft:visual/fog_color",
        "minecraft:visual/fog_end_distance",
        "minecraft:visual/fog_start_distance",
        "minecraft:visual/sky_color",
        "minecraft:visual/sky_light_color",
        "minecraft:visual/sky_light_factor",
    ],
    deferred: &[
        "minecraft:gameplay/nether_portal_spawns_piglin",
        "minecraft:gameplay/sky_light_level",
        "minecraft:gameplay/snow_golem_melts",
    ],
};

pub(crate) const TIMELINE: Keys = Keys {
    read: &["clock", "period_ticks", "time_markers", "tracks"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const TIME_MARKER: Keys = Keys {
    read: &["ticks", "show_in_commands"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const TRACK: Keys = Keys {
    read: &["keyframes"],
    client_only: &["ease", "modifier"],
    deferred: &[],
};

pub(crate) const KEYFRAME: Keys = Keys {
    read: &["ticks", "value"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const WORLD_CLOCK: Keys = Keys {
    read: &[],
    client_only: &[],
    deferred: &[],
};

pub(crate) const FLAT_PRESET: Keys = Keys {
    read: &["settings"],
    client_only: &["display"],
    deferred: &[],
};

pub(crate) const FLAT_SETTINGS: Keys = Keys {
    read: &[
        "biome",
        "features",
        "lakes",
        "layers",
        "structure_overrides",
    ],
    client_only: &[],
    deferred: &[],
};

pub(crate) const FLAT_LAYER: Keys = Keys {
    read: &["block", "height"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const WORLD_PRESET: Keys = Keys {
    read: &["dimensions"],
    client_only: &[],
    deferred: &[],
};

pub(crate) const WORLD_PRESET_DIMENSION: Keys = Keys {
    read: &["type", "generator"],
    client_only: &[],
    deferred: &[],
};
