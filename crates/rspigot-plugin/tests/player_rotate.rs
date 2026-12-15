mod fake_host;

use fake_host::*;
use rspigot_plugin::{Location, PlayerRotate, Plugin, Rotation, listeners, run_with};
use rspigot_plugin_protocol::v1::{self, event, from_plugin, patch};
use tokio::sync::mpsc;

const WATCH_ID: u32 = 1;
const DECIDE_ID: u32 = 2;

#[derive(Debug, PartialEq)]
enum Turn {
    Watched { from: f32, to: f32 },
    Decided { from: f32, to: f32 },
}

#[derive(Plugin)]
#[plugin(name = "lookout", version = "1.0.0")]
struct Lookout {
    turns: mpsc::UnboundedSender<Turn>,
}

#[listeners]
impl Lookout {
    async fn on_player_rotate_seen(&self, event: &PlayerRotate) {
        let _ = self.turns.send(Turn::Watched {
            from: event.from().rotation.yaw,
            to: event.to().map_or(0.0, |to| to.rotation.yaw),
        });
    }

    async fn on_player_rotate(&self, event: &mut PlayerRotate) {
        let Some(to) = event.to().cloned() else {
            return;
        };
        let _ = self.turns.send(Turn::Decided {
            from: event.from().rotation.yaw,
            to: to.rotation.yaw,
        });
        if to.rotation.yaw > 180.0 {
            event.cancel();
        } else if to.rotation.yaw > 90.0 {
            event.set_to(Location {
                rotation: Rotation {
                    yaw: 90.0,
                    ..to.rotation
                },
                ..to
            });
        }
    }
}

fn at(yaw: f32) -> v1::Location {
    v1::Location {
        world: "minecraft:overworld".to_owned(),
        position: Some(v1::Vec3 {
            x: 1.0,
            y: 64.0,
            z: -3.5,
        }),
        rotation: Some(v1::Rotation { yaw, pitch: 0.0 }),
    }
}

fn turning_to(yaw: f32) -> event::Payload {
    event::Payload::PlayerRotate(v1::PlayerRotate {
        player: Some(steve()),
        from: Some(at(0.0)),
        to: Some(at(yaw)),
    })
}

fn verdict(cancel: bool, yaw: Option<f32>) -> v1::Verdict {
    v1::Verdict {
        handler: DECIDE_ID,
        cancel,
        patch: yaw.map(|yaw| v1::Patch {
            change: Some(patch::Change::PlayerRotate(v1::PlayerRotatePatch {
                to: Some(at(yaw)),
            })),
        }),
    }
}

fn decision(event: u64, verdict: v1::Verdict) -> from_plugin::Body {
    from_plugin::Body::Decision(v1::Decision {
        event,
        verdicts: vec![verdict],
    })
}

#[tokio::test]
async fn a_plugin_subscribes_to_rotate_events_and_decides_them() {
    let mut host = Host::start().await;
    let (turns, mut heard) = mpsc::unbounded_channel();
    let _running = tokio::spawn(run_with(Lookout { turns }, host.url.clone(), None));
    let knock = host.knock().await;
    let handlers: Vec<(u32, i32, i32)> = knock
        .hello
        .handlers
        .iter()
        .map(|handler| (handler.id, handler.event, handler.access))
        .collect();
    assert_eq!(
        handlers,
        vec![
            (
                WATCH_ID,
                v1::EventKind::PlayerRotate as i32,
                v1::Access::Observe as i32
            ),
            (
                DECIDE_ID,
                v1::EventKind::PlayerRotate as i32,
                v1::Access::Decide as i32
            ),
        ]
    );
    let mut session = knock.accept();

    session.say(event(
        1,
        &[WATCH_ID],
        v1::Phase::Settled,
        false,
        turning_to(30.0),
    ));
    session.say(event(
        2,
        &[DECIDE_ID],
        v1::Phase::Decide,
        false,
        turning_to(45.0),
    ));
    assert_eq!(session.hear().await, decision(2, verdict(false, None)));
    session.say(event(
        3,
        &[DECIDE_ID],
        v1::Phase::Decide,
        false,
        turning_to(120.0),
    ));
    assert_eq!(
        session.hear().await,
        decision(3, verdict(false, Some(90.0)))
    );
    session.say(event(
        4,
        &[DECIDE_ID],
        v1::Phase::Decide,
        false,
        turning_to(200.0),
    ));
    assert_eq!(session.hear().await, decision(4, verdict(true, None)));

    let marks: Vec<Turn> = std::iter::from_fn(|| heard.try_recv().ok()).collect();
    assert_eq!(
        marks,
        [
            Turn::Watched {
                from: 0.0,
                to: 30.0
            },
            Turn::Decided {
                from: 0.0,
                to: 45.0
            },
            Turn::Decided {
                from: 0.0,
                to: 120.0
            },
            Turn::Decided {
                from: 0.0,
                to: 200.0
            },
        ]
    );
}
