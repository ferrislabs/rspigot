use rspigot_domain::container_menu::MenuKind;
use rspigot_domain::crafting;
use rspigot_domain::menu::{InventoryMenu, RESULT_SLOT};
use rspigot_domain::player::PlayerId;

use crate::ports::ClientLink;
use crate::server::Server;

const TABLE_RESULT: usize = 0;
const TABLE_GRID: std::ops::RangeInclusive<usize> = 1..=9;

impl<L: ClientLink> Server<L> {
    fn recipe_is_locked(&self, id: PlayerId, found: Option<crafting::Recipe>) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        found.is_some_and(|recipe| {
            !crafting::unlocked(&recipe, true, |name| player.recipe_book.contains(name))
        })
    }

    pub(crate) fn gate_crafting_result(&mut self, id: PlayerId) {
        if !self.config.rules.limited_crafting {
            return;
        }
        self.gate_inventory_result(id);
        self.gate_table_result(id);
    }

    fn gate_inventory_result(&mut self, id: PlayerId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.inventory.get(RESULT_SLOT).is_none() {
            return;
        }
        let found = crafting::recipe(2, 2, &InventoryMenu::crafting_grid(&player.inventory));
        if !self.recipe_is_locked(id, found) {
            return;
        }
        if let Some(player) = self.players.get_mut(&id) {
            player.inventory.set(RESULT_SLOT, None);
        }
    }

    fn gate_table_result(&mut self, id: PlayerId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let Some(open) = player
            .open_menu
            .as_ref()
            .filter(|open| open.menu.kind() == MenuKind::Crafting)
        else {
            return;
        };
        let mut items = self.open_items(open);
        if items.get(TABLE_RESULT).is_none_or(Option::is_none) {
            return;
        }
        let found = items
            .get(TABLE_GRID)
            .and_then(|grid| crafting::recipe(3, 3, grid));
        if !self.recipe_is_locked(id, found) {
            return;
        }
        let before = items.clone();
        items[TABLE_RESULT] = None;
        self.store_open_items(id, &before, items);
    }
}
