use std::time::{SystemTime, UNIX_EPOCH};

use rspigot_nbt::Compound;

use crate::ports::ClientLink;
use crate::server::Server;

const DATA_NAME: &str = "minecraft:stopwatches";
const KEY: &str = "stopwatches";

pub(crate) fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn load_stopwatches(&mut self) {
        let Some(io) = &self.player_io else {
            return;
        };
        let data = match io.load_saved_data(DATA_NAME) {
            Ok(Some(data)) => data,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!("Failed to load stopwatches: {error}");
                return;
            }
        };
        let Some(all) = data.get_compound(KEY) else {
            return;
        };
        let now = now_millis();
        for (id, tag) in all.iter() {
            if let Some(elapsed) = tag.as_i64() {
                self.stopwatches.insert(id.to_owned(), now - elapsed);
            }
        }
    }

    pub(crate) fn save_stopwatches(&mut self) {
        if !std::mem::take(&mut self.stopwatches_dirty) && self.stopwatches.is_empty() {
            return;
        }
        let Some(io) = &self.player_io else {
            return;
        };
        let now = now_millis();
        let mut all = Compound::new();
        for (id, started) in &self.stopwatches {
            all.insert(id.as_str(), now - started);
        }
        io.save_saved_data(DATA_NAME, Compound::new().with(KEY, all));
    }
}
