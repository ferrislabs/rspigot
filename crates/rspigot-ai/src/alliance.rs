use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use rspigot_domain::EntityId;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Alliances(HashMap<EntityId, u32>);

impl Alliances {
    pub fn insert(&mut self, id: EntityId, team: u32) {
        self.0.insert(id, team);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn same_team(&self, first: EntityId, second: EntityId) -> bool {
        match (self.0.get(&first), self.0.get(&second)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<Arc<Alliances>>> = const { RefCell::new(None) };
}

pub fn activate(table: Option<Arc<Alliances>>) {
    ACTIVE.with(|active| *active.borrow_mut() = table);
}

pub fn allied(first: EntityId, second: EntityId) -> bool {
    ACTIVE.with(|active| {
        active
            .borrow()
            .as_ref()
            .is_some_and(|table| table.same_team(first, second))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Arc<Alliances> {
        let mut table = Alliances::default();
        table.insert(EntityId(1), 0);
        table.insert(EntityId(2), 0);
        table.insert(EntityId(3), 1);
        Arc::new(table)
    }

    #[test]
    fn nothing_is_allied_while_no_table_is_active() {
        activate(None);
        assert!(!allied(EntityId(1), EntityId(2)));
    }

    #[test]
    fn members_of_the_same_team_are_allied_while_the_table_is_active() {
        activate(Some(table()));
        assert!(allied(EntityId(1), EntityId(2)));
        assert!(!allied(EntityId(1), EntityId(3)));
        assert!(!allied(EntityId(1), EntityId(9)));
        assert!(!allied(EntityId(8), EntityId(9)));
        activate(None);
        assert!(!allied(EntityId(1), EntityId(2)));
    }
}
