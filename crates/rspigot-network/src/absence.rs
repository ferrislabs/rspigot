use rspigot_protocol::PacketKind;
use rspigot_protocol::ids::{configuration, login, play};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Absence {
    NotSent,
    Equivalent(PacketKind),
}

pub(crate) fn absence(kind: PacketKind) -> Option<Absence> {
    match kind {
        login::clientbound::KEY => Some(Absence::Equivalent(login::clientbound::HELLO)),
        login::clientbound::HELLO => Some(Absence::Equivalent(login::clientbound::KEY)),
        login::clientbound::LOGIN_COMPRESSION => {
            Some(Absence::Equivalent(login::clientbound::SETUP_COMPRESSION))
        }
        login::clientbound::SETUP_COMPRESSION => {
            Some(Absence::Equivalent(login::clientbound::LOGIN_COMPRESSION))
        }
        play::clientbound::SWING_ANIMATION => Some(Absence::Equivalent(play::clientbound::ANIMATE)),
        login::clientbound::APPLY_OPTIONS
        | configuration::clientbound::COMMANDS
        | configuration::clientbound::POST_EFFECTS
        | play::clientbound::POST_EFFECTS
        | play::clientbound::ADD_TRANSIENT_BLOCK
        | play::clientbound::ADD_ENTITY_MOTION => Some(Absence::NotSent),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rspigot_protocol::ids::play;
    use rspigot_protocol::{Direction, Protocol, State};

    use super::*;

    const STATES: [State; 5] = [
        State::Handshake,
        State::Status,
        State::Login,
        State::Configuration,
        State::Play,
    ];

    fn clientbound_kinds() -> Vec<PacketKind> {
        let mut kinds = Vec::new();
        for &protocol in Protocol::ALL {
            for state in STATES {
                for id in 0.. {
                    match PacketKind::from_id(protocol, state, Direction::Clientbound, id) {
                        Some(kind) if !kinds.contains(&kind) => kinds.push(kind),
                        Some(_) => {}
                        None => break,
                    }
                }
            }
        }
        kinds
    }

    #[test]
    fn mv_33_every_kind_absent_from_a_protocol_has_a_policy() {
        let kinds = clientbound_kinds();
        for protocol in [Protocol::V26_1, Protocol::V26_2] {
            assert_eq!(play::clientbound::ADD_TRANSIENT_BLOCK.id(protocol), None);
        }
        assert!(kinds.contains(&play::clientbound::ADD_TRANSIENT_BLOCK));
        for &protocol in Protocol::ALL {
            for kind in kinds.iter().filter(|kind| kind.id(protocol).is_none()) {
                match absence(*kind) {
                    Some(Absence::NotSent) => {}
                    Some(Absence::Equivalent(other)) => {
                        assert!(other.id(protocol).is_some(), "{protocol:?} {}", kind.name());
                    }
                    None => panic!(
                        "no policy for {protocol:?} {} {:?}",
                        kind.name(),
                        kind.state()
                    ),
                }
            }
        }
    }
}
