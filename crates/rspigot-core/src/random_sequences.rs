use rspigot_domain::random_sequence::RandomSequences;

use crate::ports::ClientLink;
use crate::server::Server;

const DATA_NAME: &str = "minecraft:random_sequences";

impl<L: ClientLink> Server<L> {
    pub(crate) fn load_random_sequences(&mut self) {
        let Some(io) = &self.player_io else {
            return;
        };
        match io.load_saved_data(DATA_NAME) {
            Ok(Some(data)) => self.random_sequences = RandomSequences::from_nbt(&data),
            Ok(None) => {}
            Err(error) => tracing::warn!("Failed to load random sequences: {error}"),
        }
    }

    pub(crate) fn save_random_sequences(&mut self) {
        if !self.random_sequences.take_dirty() {
            return;
        }
        let Some(io) = &self.player_io else {
            return;
        };
        io.save_saved_data(DATA_NAME, self.random_sequences.to_nbt());
    }
}
