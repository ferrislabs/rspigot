use rspigot_blocks::BlockKind;
use rspigot_data::block_sounds::{self, SoundType};
use rspigot_entities::EntityKind;

use super::physics::has_tag;
use crate::{BlockStateId, Vec3};

pub const STEP_VOLUME: f32 = 0.15;
pub const MUFFLED_VOLUME: f32 = 0.05;
pub const MUFFLED_PITCH: f32 = 0.8;
pub const SWIM_SELF: f32 = 0.35;
pub const SWIM_RIDDEN: f32 = 0.4;
pub const SPLASH_SELF: f32 = 0.2;
pub const SPLASH_RIDDEN: f32 = 0.9;
pub const HEAVY_SPLASH_VOLUME: f32 = 0.25;
pub const PITCH_SPREAD: f32 = 0.4;
pub const HORIZONTAL_WEIGHT: f64 = 0.2;
pub const CRYSTAL_SPACING: i32 = 20;
pub const CRYSTAL_DECAY: f64 = 0.997;
pub const CRYSTAL_GAIN: f32 = 0.07;
pub const CRYSTAL_BASE_PITCH: f32 = 0.5;
pub const CRYSTAL_PITCH_RANGE: f32 = 1.2;
pub const CRYSTAL_BASE_VOLUME: f32 = 0.1;
pub const CRYSTAL_VOLUME_RANGE: f32 = 1.2;
const INSIDE_STEP_TAG: &str = "minecraft:inside_step_sound_blocks";
const COMBINATION_STEP_TAG: &str = "minecraft:combination_step_sound_blocks";
const CRYSTAL_TAG: &str = "minecraft:crystal_sound_blocks";
const CRYSTAL_CHIME: &str = "minecraft:block.amethyst_block.chime";
const SNOW_LAYER: BlockKind = BlockKind::Snow;
const WOODEN_SOUND_TYPES: [&str; 5] = ["WOOD", "NETHER_WOOD", "STEM", "CHERRY_WOOD", "BAMBOO_WOOD"];
const GENERIC_SWIM: &str = "minecraft:entity.generic.swim";
const GENERIC_SPLASH: &str = "minecraft:entity.generic.splash";
const HOSTILE_SWIM: &str = "minecraft:entity.hostile.swim";
const HOSTILE_SPLASH: &str = "minecraft:entity.hostile.splash";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cue {
    pub sound: &'static str,
    pub volume: f32,
    pub pitch: f32,
}

pub fn sound_type_of(state: BlockStateId) -> Option<&'static SoundType> {
    let kind = state.kind()?;
    if state.property("cracked") == Some("true")
        && let Some(cracked) = block_sounds::cracked_sound_type(kind.name())
    {
        return Some(cracked);
    }
    block_sounds::sound_type(kind.name())
}

pub fn step_cue(state: BlockStateId) -> Option<Cue> {
    let sound_type = sound_type_of(state)?;
    Some(Cue {
        sound: sound_type.step_sound,
        volume: sound_type.volume * STEP_VOLUME,
        pitch: sound_type.pitch,
    })
}

pub fn muffled_cue(state: BlockStateId) -> Option<Cue> {
    let sound_type = sound_type_of(state)?;
    Some(Cue {
        sound: sound_type.step_sound,
        volume: sound_type.volume * MUFFLED_VOLUME,
        pitch: sound_type.pitch * MUFFLED_PITCH,
    })
}

pub fn uses_block_above(above: BlockStateId) -> bool {
    has_tag(above, INSIDE_STEP_TAG) || has_tag(above, COMBINATION_STEP_TAG)
}

pub fn player_step_cues(on: BlockStateId, above: BlockStateId) -> [Option<Cue>; 2] {
    if !uses_block_above(above) {
        return [step_cue(on), None];
    }
    if has_tag(above, COMBINATION_STEP_TAG) {
        [step_cue(on), muffled_cue(above)]
    } else {
        [step_cue(above), None]
    }
}

pub fn horse_cue(on: BlockStateId, above: BlockStateId, baby: bool) -> Option<Cue> {
    if matches!(on.kind(), Some(BlockKind::Water | BlockKind::Lava)) {
        return None;
    }
    let mut sound_type = sound_type_of(on)?;
    if above.kind() == Some(SNOW_LAYER) {
        sound_type = sound_type_of(above)?;
    }
    let sound = if WOODEN_SOUND_TYPES.contains(&sound_type.name) {
        "minecraft:entity.horse.step_wood"
    } else if baby {
        "minecraft:entity.baby_horse.step"
    } else {
        "minecraft:entity.horse.step"
    };
    Some(Cue {
        sound,
        volume: sound_type.volume * STEP_VOLUME,
        pitch: sound_type.pitch,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Voice {
    Block,
    Silent,
    Horse,
    Own { sound: &'static str, volume: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StepContext {
    pub baby: bool,
    pub in_lava: bool,
    pub on_sand: bool,
    pub variant_step: Option<&'static str>,
}

const fn own(sound: &'static str) -> Voice {
    Voice::Own {
        sound,
        volume: STEP_VOLUME,
    }
}

const fn loud(sound: &'static str, volume: f32) -> Voice {
    Voice::Own { sound, volume }
}

pub fn voice(kind: EntityKind, context: &StepContext) -> Voice {
    match kind {
        EntityKind::Ravager => own("minecraft:entity.ravager.step"),
        EntityKind::Strider if context.in_lava => loud("minecraft:entity.strider.step_lava", 1.0),
        EntityKind::Strider => loud("minecraft:entity.strider.step", 1.0),
        EntityKind::Zoglin => own("minecraft:entity.zoglin.step"),
        EntityKind::Endermite => own("minecraft:entity.endermite.step"),
        EntityKind::Silverfish => own("minecraft:entity.silverfish.step"),
        EntityKind::PolarBear => own("minecraft:entity.polar_bear.step"),
        EntityKind::Frog => own("minecraft:entity.frog.step"),
        EntityKind::IronGolem => loud("minecraft:entity.iron_golem.step", 1.0),
        EntityKind::CopperGolem => loud("minecraft:entity.copper_golem.step", 1.0),
        EntityKind::Armadillo => own("minecraft:entity.armadillo.step"),
        EntityKind::Creaking => own("minecraft:entity.creaking.step"),
        EntityKind::Piglin => own("minecraft:entity.piglin.step"),
        EntityKind::PiglinBrute => own("minecraft:entity.piglin_brute.step"),
        EntityKind::Hoglin => own("minecraft:entity.hoglin.step"),
        EntityKind::Warden => loud("minecraft:entity.warden.step", 10.0),
        EntityKind::Sniffer => own("minecraft:entity.sniffer.step"),
        EntityKind::Turtle if context.baby => own("minecraft:entity.turtle.shamble_baby"),
        EntityKind::Turtle => own("minecraft:entity.turtle.shamble"),
        EntityKind::Sheep => own("minecraft:entity.sheep.step"),
        EntityKind::Panda => own("minecraft:entity.panda.step"),
        EntityKind::Camel if context.on_sand => loud("minecraft:entity.camel.step_sand", 1.0),
        EntityKind::Camel => loud("minecraft:entity.camel.step", 1.0),
        EntityKind::CamelHusk if context.on_sand => {
            loud("minecraft:entity.camel_husk.step_sand", 0.4)
        }
        EntityKind::CamelHusk => loud("minecraft:entity.camel_husk.step", 0.4),
        EntityKind::Llama | EntityKind::TraderLlama => own("minecraft:entity.llama.step"),
        EntityKind::Goat => own("minecraft:entity.goat.step"),
        EntityKind::Parrot => own("minecraft:entity.parrot.step"),
        EntityKind::Husk => own("minecraft:entity.husk.step"),
        EntityKind::Drowned => own("minecraft:entity.drowned.step"),
        EntityKind::ZombieVillager => own("minecraft:entity.zombie_villager.step"),
        EntityKind::Skeleton => own("minecraft:entity.skeleton.step"),
        EntityKind::Stray => own("minecraft:entity.stray.step"),
        EntityKind::Bogged => own("minecraft:entity.bogged.step"),
        EntityKind::WitherSkeleton => own("minecraft:entity.wither_skeleton.step"),
        EntityKind::Parched => own("minecraft:entity.parched.step"),
        EntityKind::Pig
        | EntityKind::Cow
        | EntityKind::Mooshroom
        | EntityKind::Chicken
        | EntityKind::Wolf => context.variant_step.map_or(Voice::Silent, own),
        EntityKind::Bee | EntityKind::Allay | EntityKind::HappyGhast => Voice::Silent,
        _ => voice_by_class(kind),
    }
}

fn voice_by_class(kind: EntityKind) -> Voice {
    if kind.extends("Zombie") {
        own("minecraft:entity.zombie.step")
    } else if kind.extends("Spider") {
        own("minecraft:entity.spider.step")
    } else if kind.extends("AbstractFish") || kind.extends("AbstractNautilus") {
        Voice::Silent
    } else if kind.extends("AbstractHorse") {
        Voice::Horse
    } else {
        Voice::Block
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwimSounds {
    pub swim: &'static str,
    pub splash: &'static str,
    pub high_speed_splash: &'static str,
    pub volume_scale: f32,
}

impl SwimSounds {
    const fn generic() -> Self {
        Self {
            swim: GENERIC_SWIM,
            splash: GENERIC_SPLASH,
            high_speed_splash: GENERIC_SPLASH,
            volume_scale: 1.0,
        }
    }
}

pub fn swim_sounds(kind: EntityKind, baby: bool) -> SwimSounds {
    let generic = SwimSounds::generic();
    match kind {
        EntityKind::Player => SwimSounds {
            swim: "minecraft:entity.player.swim",
            splash: "minecraft:entity.player.splash",
            high_speed_splash: "minecraft:entity.player.splash.high_speed",
            ..generic
        },
        EntityKind::Axolotl => SwimSounds {
            swim: "minecraft:entity.axolotl.swim",
            splash: "minecraft:entity.axolotl.splash",
            ..generic
        },
        EntityKind::Dolphin => SwimSounds {
            swim: "minecraft:entity.dolphin.swim",
            splash: "minecraft:entity.dolphin.splash",
            ..generic
        },
        EntityKind::Turtle => SwimSounds {
            swim: "minecraft:entity.turtle.swim",
            volume_scale: 1.5,
            ..generic
        },
        EntityKind::Drowned => SwimSounds {
            swim: "minecraft:entity.drowned.swim",
            splash: HOSTILE_SPLASH,
            ..generic
        },
        EntityKind::Nautilus if baby => SwimSounds {
            swim: "minecraft:entity.baby_nautilus.swim",
            ..generic
        },
        EntityKind::Nautilus => SwimSounds {
            swim: "minecraft:entity.nautilus.swim",
            ..generic
        },
        EntityKind::ZombieNautilus => SwimSounds {
            swim: "minecraft:entity.zombie_nautilus.swim",
            ..generic
        },
        EntityKind::Hoglin => SwimSounds {
            swim: HOSTILE_SWIM,
            splash: HOSTILE_SPLASH,
            ..generic
        },
        _ if kind.extends("Monster") => SwimSounds {
            swim: HOSTILE_SWIM,
            splash: HOSTILE_SPLASH,
            ..generic
        },
        _ if kind.extends("AbstractFish") => SwimSounds {
            swim: "minecraft:entity.fish.swim",
            ..generic
        },
        _ => generic,
    }
}

fn speed(delta: Vec3, factor: f32) -> f32 {
    let weighted = delta.x * delta.x * HORIZONTAL_WEIGHT
        + delta.y * delta.y
        + delta.z * delta.z * HORIZONTAL_WEIGHT;
    (weighted.sqrt() as f32 * factor).min(1.0)
}

pub fn swim_volume(delta: Vec3, ridden: bool) -> f32 {
    speed(delta, if ridden { SWIM_RIDDEN } else { SWIM_SELF })
}

pub fn swim_pitch(first: f32, second: f32) -> f32 {
    1.0 + (first - second) * PITCH_SPREAD
}

pub fn swim_cue(
    kind: EntityKind,
    baby: bool,
    delta: Vec3,
    ridden: bool,
    first: f32,
    second: f32,
) -> Cue {
    let sounds = swim_sounds(kind, baby);
    Cue {
        sound: sounds.swim,
        volume: swim_volume(delta, ridden) * sounds.volume_scale,
        pitch: swim_pitch(first, second),
    }
}

pub fn splash_cue(kind: EntityKind, delta: Vec3, ridden: bool, first: f32, second: f32) -> Cue {
    let sounds = swim_sounds(kind, false);
    let volume = speed(delta, if ridden { SPLASH_RIDDEN } else { SPLASH_SELF });
    Cue {
        sound: if volume < HEAVY_SPLASH_VOLUME {
            sounds.splash
        } else {
            sounds.high_speed_splash
        },
        volume,
        pitch: swim_pitch(first, second),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CrystalChime {
    pub intensity: f32,
    pub last_tick: i32,
}

impl CrystalChime {
    pub const fn new() -> Self {
        Self {
            intensity: 0.0,
            last_tick: 0,
        }
    }

    pub fn step(
        &mut self,
        tick_count: i32,
        state: BlockStateId,
        roll: impl FnOnce() -> f32,
    ) -> Option<Cue> {
        if !has_tag(state, CRYSTAL_TAG) || tick_count < self.last_tick.wrapping_add(CRYSTAL_SPACING)
        {
            return None;
        }
        let elapsed = f64::from(tick_count.wrapping_sub(self.last_tick));
        self.intensity *= CRYSTAL_DECAY.powf(elapsed) as f32;
        self.intensity = (self.intensity + CRYSTAL_GAIN).min(1.0);
        let pitch = CRYSTAL_BASE_PITCH + self.intensity * roll() * CRYSTAL_PITCH_RANGE;
        let volume = CRYSTAL_BASE_VOLUME + self.intensity * CRYSTAL_VOLUME_RANGE;
        self.last_tick = tick_count;
        Some(Cue {
            sound: CRYSTAL_CHIME,
            volume,
            pitch,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rspigot_blocks::BlockKind;
    use rspigot_entities::EntityKind;

    fn state(kind: BlockKind) -> BlockStateId {
        kind.default_state()
    }

    #[test]
    fn a_block_step_is_a_sixth_of_the_volume_at_the_block_pitch() {
        let cue = step_cue(state(BlockKind::Stone)).unwrap();
        assert_eq!(cue.sound, "minecraft:block.stone.step");
        assert_eq!(cue.volume, 0.15);
        assert_eq!(cue.pitch, 1.0);
    }

    #[test]
    fn a_muffled_step_is_quieter_and_lower() {
        let cue = muffled_cue(state(BlockKind::Stone)).unwrap();
        assert_eq!(cue.volume, 1.0 * 0.05);
        assert_eq!(cue.pitch, 1.0 * 0.8);
    }

    #[test]
    fn carpet_above_adds_a_muffled_step_to_the_one_below() {
        let cues = player_step_cues(state(BlockKind::Stone), state(BlockKind::WhiteCarpet));
        assert_eq!(cues[0].unwrap().sound, "minecraft:block.stone.step");
        assert_eq!(cues[1].unwrap().sound, "minecraft:block.wool.step");
        assert_eq!(cues[1].unwrap().volume, 0.05);
    }

    #[test]
    fn a_lily_pad_above_replaces_the_step_below() {
        let cues = player_step_cues(state(BlockKind::Stone), state(BlockKind::LilyPad));
        assert_eq!(cues[0].unwrap().sound, "minecraft:block.big_dripleaf.step");
        assert!(cues[1].is_none());
    }

    #[test]
    fn plain_air_above_leaves_one_step() {
        let cues = player_step_cues(state(BlockKind::Dirt), state(BlockKind::Air));
        assert_eq!(cues[0].unwrap().sound, "minecraft:block.gravel.step");
        assert!(cues[1].is_none());
    }

    #[test]
    fn mobs_with_their_own_feet_use_them() {
        let context = StepContext::default();
        assert_eq!(
            voice(EntityKind::Spider, &context),
            Voice::Own {
                sound: "minecraft:entity.spider.step",
                volume: 0.15
            }
        );
        assert_eq!(
            voice(EntityKind::CaveSpider, &context),
            Voice::Own {
                sound: "minecraft:entity.spider.step",
                volume: 0.15
            }
        );
        assert_eq!(
            voice(EntityKind::Warden, &context),
            Voice::Own {
                sound: "minecraft:entity.warden.step",
                volume: 10.0
            }
        );
        assert_eq!(voice(EntityKind::Cat, &context), Voice::Block);
    }

    #[test]
    fn some_mobs_walk_silently() {
        let context = StepContext::default();
        assert_eq!(voice(EntityKind::Cod, &context), Voice::Silent);
        assert_eq!(voice(EntityKind::Bee, &context), Voice::Silent);
        assert_eq!(voice(EntityKind::Allay, &context), Voice::Silent);
    }

    #[test]
    fn the_zombie_family_and_skeletons_have_their_own_steps() {
        let context = StepContext::default();
        let Voice::Own { sound, .. } = voice(EntityKind::Husk, &context) else {
            panic!("husk");
        };
        assert_eq!(sound, "minecraft:entity.husk.step");
        let Voice::Own { sound, .. } = voice(EntityKind::ZombifiedPiglin, &context) else {
            panic!("zombified piglin");
        };
        assert_eq!(sound, "minecraft:entity.zombie.step");
        let Voice::Own { sound, .. } = voice(EntityKind::Stray, &context) else {
            panic!("stray");
        };
        assert_eq!(sound, "minecraft:entity.stray.step");
    }

    #[test]
    fn the_step_of_a_few_species_depends_on_their_state() {
        let lava = StepContext {
            in_lava: true,
            ..StepContext::default()
        };
        let Voice::Own { sound, volume } = voice(EntityKind::Strider, &lava) else {
            panic!("strider");
        };
        assert_eq!(sound, "minecraft:entity.strider.step_lava");
        assert_eq!(volume, 1.0);
        let baby = StepContext {
            baby: true,
            ..StepContext::default()
        };
        let Voice::Own { sound, .. } = voice(EntityKind::Turtle, &baby) else {
            panic!("turtle");
        };
        assert_eq!(sound, "minecraft:entity.turtle.shamble_baby");
        let sand = StepContext {
            on_sand: true,
            ..StepContext::default()
        };
        let Voice::Own { sound, volume } = voice(EntityKind::CamelHusk, &sand) else {
            panic!("camel husk");
        };
        assert_eq!(sound, "minecraft:entity.camel_husk.step_sand");
        assert_eq!(volume, 0.4);
    }

    #[test]
    fn variant_species_follow_the_sound_set_they_carry() {
        let carried = StepContext {
            variant_step: Some("minecraft:entity.baby_pig.step"),
            ..StepContext::default()
        };
        assert_eq!(
            voice(EntityKind::Pig, &carried),
            Voice::Own {
                sound: "minecraft:entity.baby_pig.step",
                volume: 0.15
            }
        );
        assert_eq!(
            voice(EntityKind::Pig, &StepContext::default()),
            Voice::Silent
        );
    }

    #[test]
    fn horses_play_wood_on_wood_and_the_baby_sound_for_foals() {
        let wood = horse_cue(state(BlockKind::OakPlanks), state(BlockKind::Air), false).unwrap();
        assert_eq!(wood.sound, "minecraft:entity.horse.step_wood");
        assert_eq!(wood.volume, 0.15);
        let foal = horse_cue(state(BlockKind::Stone), state(BlockKind::Air), true).unwrap();
        assert_eq!(foal.sound, "minecraft:entity.baby_horse.step");
        assert!(horse_cue(state(BlockKind::Water), state(BlockKind::Air), false).is_none());
    }

    #[test]
    fn splash_and_swim_sounds_follow_the_species() {
        assert_eq!(
            swim_sounds(EntityKind::Player, false).swim,
            "minecraft:entity.player.swim"
        );
        assert_eq!(
            swim_sounds(EntityKind::Zombie, false).swim,
            "minecraft:entity.hostile.swim"
        );
        assert_eq!(
            swim_sounds(EntityKind::Zombie, false).splash,
            "minecraft:entity.hostile.splash"
        );
        assert_eq!(
            swim_sounds(EntityKind::Drowned, false).swim,
            "minecraft:entity.drowned.swim"
        );
        assert_eq!(
            swim_sounds(EntityKind::Cow, false).swim,
            "minecraft:entity.generic.swim"
        );
        assert_eq!(
            swim_sounds(EntityKind::Cod, false).swim,
            "minecraft:entity.fish.swim"
        );
        assert_eq!(
            swim_sounds(EntityKind::Axolotl, false).high_speed_splash,
            "minecraft:entity.generic.splash"
        );
        assert_eq!(
            swim_sounds(EntityKind::Nautilus, true).swim,
            "minecraft:entity.baby_nautilus.swim"
        );
    }

    #[test]
    fn the_swim_volume_scales_with_speed_and_is_capped() {
        let slow = swim_volume(Vec3::new(0.0, 0.1, 0.0), false);
        assert!((slow - 0.035).abs() < 1e-6);
        let ridden = swim_volume(Vec3::new(0.0, 0.1, 0.0), true);
        assert!((ridden - 0.04).abs() < 1e-6);
        assert_eq!(swim_volume(Vec3::new(0.0, 10.0, 0.0), false), 1.0);
    }

    #[test]
    fn a_hard_landing_in_water_is_loud_and_a_soft_one_is_a_light_splash() {
        let soft = splash_cue(
            EntityKind::Player,
            Vec3::new(0.0, -0.5, 0.0),
            false,
            0.5,
            0.5,
        );
        assert_eq!(soft.sound, "minecraft:entity.player.splash");
        assert!((soft.volume - 0.1).abs() < 1e-6);
        let hard = splash_cue(
            EntityKind::Player,
            Vec3::new(0.0, -2.0, 0.0),
            false,
            0.5,
            0.5,
        );
        assert_eq!(hard.sound, "minecraft:entity.player.splash.high_speed");
        assert!((hard.volume - 0.4).abs() < 1e-6);
        assert_eq!(hard.pitch, 1.0);
    }

    #[test]
    fn the_turtle_swims_louder() {
        assert_eq!(swim_sounds(EntityKind::Turtle, false).volume_scale, 1.5);
        assert_eq!(swim_sounds(EntityKind::Cow, false).volume_scale, 1.0);
    }

    #[test]
    fn crystal_chimes_are_spaced_by_twenty_ticks_and_build_up() {
        let mut chime = CrystalChime::default();
        let first = chime
            .step(25, state(BlockKind::AmethystBlock), || 0.5)
            .unwrap();
        assert_eq!(first.sound, "minecraft:block.amethyst_block.chime");
        assert!((chime.intensity - 0.07).abs() < 1e-6);
        assert!(
            chime
                .step(30, state(BlockKind::AmethystBlock), || 0.5)
                .is_none()
        );
        assert!(chime.step(45, state(BlockKind::Stone), || 0.5).is_none());
        let second = chime
            .step(45, state(BlockKind::AmethystBlock), || 0.5)
            .unwrap();
        assert!(second.volume > first.volume);
    }

    #[test]
    fn every_vanilla_block_has_a_sound_type() {
        for kind in BlockKind::ALL {
            assert!(
                block_sounds::sound_type(kind.name()).is_some(),
                "{}",
                kind.name()
            );
        }
    }

    #[test]
    fn the_cracked_pot_changes_the_sound_of_its_state() {
        let pot = BlockKind::DecoratedPot;
        let whole = pot.state_with(&[("cracked", "false")]).unwrap();
        let cracked = pot.state_with(&[("cracked", "true")]).unwrap();
        assert_eq!(sound_type_of(whole).unwrap().name, "DECORATED_POT");
        assert_eq!(
            sound_type_of(cracked).unwrap().name,
            "DECORATED_POT_CRACKED"
        );
    }
}
