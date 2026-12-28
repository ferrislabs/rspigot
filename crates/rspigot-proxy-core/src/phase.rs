use rspigot_protocol::{PacketKind, State, ids};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Configuration,
    Play,
}

impl Phase {
    pub const fn state(self) -> State {
        match self {
            Self::Configuration => State::Configuration,
            Self::Play => State::Play,
        }
    }

    pub const fn after_serverbound(self, kind: PacketKind) -> Self {
        match (self, kind) {
            (Self::Configuration, ids::configuration::serverbound::FINISH_CONFIGURATION) => {
                Self::Play
            }
            (Self::Play, ids::play::serverbound::CONFIGURATION_ACKNOWLEDGED) => Self::Configuration,
            (phase, _) => phase,
        }
    }

    pub const fn disconnect_kind(self) -> PacketKind {
        match self {
            Self::Configuration => ids::configuration::clientbound::DISCONNECT,
            Self::Play => ids::play::clientbound::DISCONNECT,
        }
    }

    pub const fn transfer_kind(self) -> PacketKind {
        match self {
            Self::Configuration => ids::configuration::clientbound::TRANSFER,
            Self::Play => ids::play::clientbound::TRANSFER,
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Configuration => 0,
            Self::Play => 1,
        }
    }

    pub const fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Configuration,
            _ => Self::Play,
        }
    }
}

#[cfg(test)]
mod tests {
    use rspigot_protocol::Protocol;

    use super::*;

    #[test]
    fn finishing_the_configuration_enters_play() {
        let phase = Phase::Configuration
            .after_serverbound(ids::configuration::serverbound::FINISH_CONFIGURATION);
        assert_eq!(phase, Phase::Play);
    }

    #[test]
    fn acknowledging_a_reconfiguration_goes_back_to_configuration() {
        let phase =
            Phase::Play.after_serverbound(ids::play::serverbound::CONFIGURATION_ACKNOWLEDGED);
        assert_eq!(phase, Phase::Configuration);
    }

    #[test]
    fn other_packets_keep_the_phase() {
        assert_eq!(
            Phase::Configuration.after_serverbound(ids::configuration::serverbound::CUSTOM_PAYLOAD),
            Phase::Configuration
        );
        assert_eq!(
            Phase::Play.after_serverbound(ids::configuration::serverbound::FINISH_CONFIGURATION),
            Phase::Play
        );
    }

    #[test]
    fn the_transfer_packet_follows_the_phase() {
        let wire = |phase: Phase| phase.transfer_kind().id(Protocol::V26_3);
        assert_eq!(wire(Phase::Configuration), Some(12));
        assert_eq!(wire(Phase::Play), Some(132));
    }

    #[test]
    fn the_disconnect_packet_follows_the_phase() {
        assert_eq!(
            Phase::Configuration.disconnect_kind(),
            ids::configuration::clientbound::DISCONNECT
        );
        assert_eq!(
            Phase::Play.disconnect_kind(),
            ids::play::clientbound::DISCONNECT
        );
        for phase in [Phase::Configuration, Phase::Play] {
            assert_eq!(Phase::from_u8(phase.as_u8()), phase);
        }
    }
}
