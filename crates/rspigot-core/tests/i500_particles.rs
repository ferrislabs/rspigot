mod common;

use common::*;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::events::{ClientEvent, Inbound, Particle};
use rspigot_domain::particle::{ParticleData, VibrationTarget};
use rspigot_domain::{BlockPos, Vec3};

fn operator_scene() -> (Scene, Player) {
    let mut s = scene(&["Alice"]);
    s.server.handle(Inbound::Console("op Alice".to_owned()));
    s.server.deliver();
    let alice = s.players[0].clone();
    alice.link.take();
    (s, alice)
}

fn run(s: &mut Scene, alice: &Player, line: &str) -> (CommandOutcome, Vec<ClientEvent>) {
    let outcome = execute(&mut s.server, CommandSender::Player(alice.id), line);
    s.server.deliver();
    (outcome, alice.link.take())
}

fn shown(events: &[ClientEvent]) -> Vec<Particle> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::Particle(particle) => Some(*particle),
            _ => None,
        })
        .collect()
}

fn says(events: &[ClientEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::SystemChat { message, .. } => Some(message.plain_text()),
            _ => None,
        })
        .collect()
}

#[test]
fn dust_color_transition_command_emits_both_colors_and_scale() {
    let (mut s, alice) = operator_scene();
    let (outcome, events) = run(
        &mut s,
        &alice,
        "particle dust_color_transition{from_color:[1.0,0.0,0.0],to_color:[0.0,0.0,1.0],scale:2.0} ~ ~ ~",
    );
    assert_eq!(outcome, CommandOutcome::Success, "{:?}", says(&events));
    let particles = shown(&events);
    assert_eq!(particles.len(), 1);
    assert_eq!(particles[0].kind, "minecraft:dust_color_transition");
    assert_eq!(
        particles[0].data,
        ParticleData::DustTransition {
            from: 0xFF0000,
            to: 0x0000FF,
            scale: 2.0,
        }
    );
}

#[test]
fn every_option_particle_succeeds_with_a_full_snbt_and_carries_its_values() {
    let cases: [(&str, &str, ParticleData); 15] = [
        (
            "dust_color_transition",
            "{from_color:255,to_color:[0.0,1.0,0.0],scale:1.5}",
            ParticleData::DustTransition {
                from: 0xFF,
                to: 0x00FF00,
                scale: 1.5,
            },
        ),
        (
            "entity_effect",
            "{color:[1.0,0.0,0.0,1.0]}",
            ParticleData::Color(0xFFFF_0000),
        ),
        (
            "tinted_leaves",
            "{color:-16711936}",
            ParticleData::Color(0xFF00_FF00),
        ),
        (
            "flash",
            "{color:[0.0,0.0,1.0,0.0]}",
            ParticleData::Color(0x0000_00FF),
        ),
        (
            "effect",
            "{color:65280,power:0.5f}",
            ParticleData::Spell {
                color: 0x00FF00,
                power: 0.5,
            },
        ),
        (
            "instant_effect",
            "{color:[1.0,1.0,0.0],power:2.0f}",
            ParticleData::Spell {
                color: 0xFFFF00,
                power: 2.0,
            },
        ),
        ("dragon_breath", "{power:3.0f}", ParticleData::Power(3.0)),
        (
            "sculk_charge",
            "{roll:1.25f}",
            ParticleData::SculkCharge(1.25),
        ),
        ("shriek", "{delay:12}", ParticleData::Shriek(12)),
        (
            "vibration",
            "{destination:{type:\"minecraft:block\",pos:[4,5,6]},arrival_in_ticks:30}",
            ParticleData::Vibration {
                destination: VibrationTarget::Block(BlockPos::new(4, 5, 6)),
                arrival: 30,
            },
        ),
        (
            "trail",
            "{target:[1.0d,2.0d,3.0d],color:16711935,duration:60}",
            ParticleData::Trail {
                target: Vec3::new(1.0, 2.0, 3.0),
                color: 0xFF00FF,
                duration: 60,
            },
        ),
        (
            "geyser",
            "{water_blocks:2}",
            ParticleData::Geyser { water_blocks: 2 },
        ),
        (
            "geyser_plume",
            "{water_blocks:3}",
            ParticleData::Geyser { water_blocks: 3 },
        ),
        (
            "geyser_base",
            "{water_blocks:4,burst_impulse_base:0.5f}",
            ParticleData::GeyserBase {
                water_blocks: 4,
                burst_impulse_base: 0.5,
            },
        ),
        (
            "geyser_poof",
            "{water_blocks:5,burst_impulse_base:1.5f}",
            ParticleData::GeyserBase {
                water_blocks: 5,
                burst_impulse_base: 1.5,
            },
        ),
    ];
    let (mut s, alice) = operator_scene();
    for (kind, snbt, expected) in cases {
        let line = format!("particle {kind}{snbt} ~ ~ ~");
        let (outcome, events) = run(&mut s, &alice, &line);
        assert_eq!(
            outcome,
            CommandOutcome::Success,
            "{line}: {:?}",
            says(&events)
        );
        let particles = shown(&events);
        assert_eq!(particles.len(), 1, "{line}");
        assert_eq!(particles[0].data, expected, "{line}");
    }
}

#[test]
fn option_particle_without_snbt_fails_with_invalid_options() {
    let (mut s, alice) = operator_scene();
    for line in [
        "particle dust_color_transition",
        "particle minecraft:dust_color_transition ~ ~ ~",
        "particle sculk_charge{}",
        "particle geyser{water_blocks:0}",
    ] {
        let (outcome, events) = run(&mut s, &alice, line);
        assert_eq!(outcome, CommandOutcome::Failure, "{line}");
        assert!(shown(&events).is_empty(), "{line}");
        assert!(
            says(&events)
                .iter()
                .any(|text| text.starts_with("particle.invalidOptions")),
            "{line}: {:?}",
            says(&events)
        );
    }
}

#[test]
fn defaulted_option_particles_work_without_snbt() {
    let (mut s, alice) = operator_scene();
    let (outcome, events) = run(&mut s, &alice, "particle dragon_breath");
    assert_eq!(outcome, CommandOutcome::Success);
    assert_eq!(shown(&events)[0].data, ParticleData::Power(1.0));
    let (outcome, events) = run(&mut s, &alice, "particle effect");
    assert_eq!(outcome, CommandOutcome::Success);
    assert_eq!(
        shown(&events)[0].data,
        ParticleData::Spell {
            color: u32::MAX,
            power: 1.0,
        }
    );
}

#[test]
fn snbt_with_spaces_is_followed_by_the_remaining_arguments() {
    let (mut s, alice) = operator_scene();
    let (outcome, events) = run(
        &mut s,
        &alice,
        "particle shriek{ delay : 9 } 1 70 2 0.5 0.25 0.5 0.1 12 force",
    );
    assert_eq!(outcome, CommandOutcome::Success, "{:?}", says(&events));
    let particles = shown(&events);
    assert_eq!(particles[0].data, ParticleData::Shriek(9));
    assert_eq!(particles[0].count, 12);
    assert_eq!(particles[0].position, Vec3::new(1.5, 70.0, 2.5));
    assert_eq!(particles[0].spread, Vec3::new(0.5, 0.25, 0.5));
}

#[test]
fn vibration_to_an_unknown_entity_fails_with_invalid_options() {
    let (mut s, alice) = operator_scene();
    let (outcome, events) = run(
        &mut s,
        &alice,
        "particle vibration{destination:{type:\"minecraft:entity\",source_entity:[I;1,2,3,4]},arrival_in_ticks:10}",
    );
    assert_eq!(outcome, CommandOutcome::Failure);
    assert!(
        says(&events)
            .iter()
            .any(|text| text.starts_with("particle.invalidOptions"))
    );
}

#[test]
fn positional_block_item_and_dust_forms_still_work() {
    let (mut s, alice) = operator_scene();
    for line in [
        "particle block minecraft:stone",
        "particle item minecraft:stick",
        "particle dust 1 0 0 1 ~ ~ ~",
    ] {
        let (outcome, events) = run(&mut s, &alice, line);
        assert_eq!(outcome, CommandOutcome::Success, "{line}");
        assert_eq!(shown(&events).len(), 1, "{line}");
    }
}
