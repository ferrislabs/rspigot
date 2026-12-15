use crate::flat::{FlatLayer, FlatSettings, StructureOverrides};

pub(crate) struct VanillaPreset {
    pub(crate) id: &'static str,
    biome: &'static str,
    features: bool,
    lakes: bool,
    layers: &'static [(&'static str, u32)],
    overrides: &'static [&'static str],
}

impl VanillaPreset {
    pub(crate) fn settings(&self) -> FlatSettings {
        FlatSettings {
            biome: self.biome.to_owned(),
            layers: self
                .layers
                .iter()
                .map(|(block, height)| FlatLayer {
                    block: (*block).to_owned(),
                    height: *height,
                })
                .collect(),
            structure_overrides: Some(match self.overrides {
                [one] => StructureOverrides::One((*one).to_owned()),
                many => {
                    StructureOverrides::Many(many.iter().map(|name| (*name).to_owned()).collect())
                }
            }),
            features: self.features,
            lakes: self.lakes,
        }
    }
}

pub(crate) const VANILLA_PRESETS: [VanillaPreset; 9] = [
    VanillaPreset {
        id: "minecraft:bottomless_pit",
        biome: "minecraft:plains",
        features: false,
        lakes: false,
        layers: &[
            ("minecraft:cobblestone", 2),
            ("minecraft:dirt", 3),
            ("minecraft:grass_block", 1),
        ],
        overrides: &["minecraft:villages"],
    },
    VanillaPreset {
        id: "minecraft:classic_flat",
        biome: "minecraft:plains",
        features: false,
        lakes: false,
        layers: &[
            ("minecraft:bedrock", 1),
            ("minecraft:dirt", 2),
            ("minecraft:grass_block", 1),
        ],
        overrides: &["minecraft:villages"],
    },
    VanillaPreset {
        id: "minecraft:desert",
        biome: "minecraft:desert",
        features: true,
        lakes: false,
        layers: &[
            ("minecraft:bedrock", 1),
            ("minecraft:stone", 3),
            ("minecraft:sandstone", 52),
            ("minecraft:sand", 8),
        ],
        overrides: &[
            "minecraft:villages",
            "minecraft:desert_pyramids",
            "minecraft:mineshafts",
            "minecraft:strongholds",
        ],
    },
    VanillaPreset {
        id: "minecraft:overworld",
        biome: "minecraft:plains",
        features: true,
        lakes: true,
        layers: &[
            ("minecraft:bedrock", 1),
            ("minecraft:stone", 59),
            ("minecraft:dirt", 3),
            ("minecraft:grass_block", 1),
        ],
        overrides: &[
            "minecraft:villages",
            "minecraft:mineshafts",
            "minecraft:pillager_outposts",
            "minecraft:ruined_portals",
            "minecraft:strongholds",
        ],
    },
    VanillaPreset {
        id: "minecraft:redstone_ready",
        biome: "minecraft:desert",
        features: false,
        lakes: false,
        layers: &[
            ("minecraft:bedrock", 1),
            ("minecraft:stone", 3),
            ("minecraft:sandstone", 116),
        ],
        overrides: &[],
    },
    VanillaPreset {
        id: "minecraft:snowy_kingdom",
        biome: "minecraft:snowy_plains",
        features: false,
        lakes: false,
        layers: &[
            ("minecraft:bedrock", 1),
            ("minecraft:stone", 59),
            ("minecraft:dirt", 3),
            ("minecraft:grass_block", 1),
            ("minecraft:snow", 1),
        ],
        overrides: &["minecraft:villages", "minecraft:igloos"],
    },
    VanillaPreset {
        id: "minecraft:the_void",
        biome: "minecraft:the_void",
        features: true,
        lakes: false,
        layers: &[("minecraft:air", 1)],
        overrides: &[],
    },
    VanillaPreset {
        id: "minecraft:tunnelers_dream",
        biome: "minecraft:windswept_hills",
        features: true,
        lakes: false,
        layers: &[
            ("minecraft:bedrock", 1),
            ("minecraft:stone", 230),
            ("minecraft:dirt", 5),
            ("minecraft:grass_block", 1),
        ],
        overrides: &["minecraft:mineshafts", "minecraft:strongholds"],
    },
    VanillaPreset {
        id: "minecraft:water_world",
        biome: "minecraft:deep_ocean",
        features: false,
        lakes: false,
        layers: &[
            ("minecraft:bedrock", 1),
            ("minecraft:deepslate", 64),
            ("minecraft:stone", 5),
            ("minecraft:dirt", 5),
            ("minecraft:gravel", 5),
            ("minecraft:water", 90),
        ],
        overrides: &[
            "minecraft:ocean_ruins",
            "minecraft:shipwrecks",
            "minecraft:ocean_monuments",
        ],
    },
];
