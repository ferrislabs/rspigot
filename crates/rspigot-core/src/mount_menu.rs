use rspigot_blocks::BlockKind;
use rspigot_domain::container_menu::{ContainerMenu, MenuKind};
use rspigot_domain::entity::Entity;
use rspigot_domain::entity::living;
use rspigot_domain::entity::species::equine;
use rspigot_domain::entity::tamable;
use rspigot_domain::item::Slot;
use rspigot_domain::player::PlayerId;
use rspigot_domain::{EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_items::EquipmentSlot;

use crate::containers::{Backing, Lid, OpenMenu, next_window, sync_menu_view};
use crate::entities::wire_slot;
use crate::events::ClientEvent;
use crate::kinds::{CAN_WEAR_NAUTILUS_ARMOR, mount_can_use_slot};
use crate::mob_life::type_in_tag;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

const SADDLE: usize = equine::SADDLE_SLOT;
const BODY: usize = equine::BODY_SLOT;
fn is_tame_mount(entity: &Entity) -> bool {
    if matches!(entity.base.kind, Kind::Nautilus | Kind::ZombieNautilus) {
        tamable::is_tame(&entity.base)
    } else {
        equine::is_tamed(&entity.base)
    }
}

const INTERACTION_RANGE_SQUARED: f64 = 16.0;

impl<L: ClientLink> Server<L> {
    pub(crate) fn open_mount_inventory(&mut self, player: PlayerId, mount: EntityId) {
        let Some(rider) = self.players.get(&player).map(|p| p.entity_id) else {
            return;
        };
        let Some(entity) = self.entities.store.get(mount) else {
            return;
        };
        let vehicle = self.entities.rides.is_vehicle(mount);
        if (vehicle && !self.entities.rides.has_passenger(mount, rider)) || !is_tame_mount(entity) {
            return;
        }
        let position = entity.base.position.block();
        let menu = self.mount_menu_kind(mount);
        self.close_open_menu(player, true);
        let inventory = self.next_inventory_id();
        let open = OpenMenu {
            window: 0,
            inventory,
            title: "",
            menu: ContainerMenu::new(menu),
            backing: Backing {
                pos: position,
                second: None,
                entity: None,
                ender: false,
                block: BlockKind::Air,
                lid: Lid::None,
            },
            state_id: 0,
            local: Vec::new(),
            data: Vec::new(),
            trader: None,
            mount: Some(mount),
        };
        self.ask_open(player, position, open);
    }

    pub(crate) fn mount_menu_kind(&self, mount: EntityId) -> MenuKind {
        let Some(entity) = self.entities.store.get(mount) else {
            return MenuKind::Mount {
                columns: 0,
                saddle: false,
                armor: false,
                carpet: false,
            };
        };
        let columns =
            crate::kinds::mount_of(entity).map_or(0, |state| state.inventory_columns(&entity.base));
        MenuKind::Mount {
            columns: u8::try_from(columns).unwrap_or(0),
            saddle: mount_can_use_slot(entity, EquipmentSlot::Saddle)
                && rspigot_data::tags::tag("minecraft:entity_type", "minecraft:can_equip_saddle")
                    .is_some_and(|ids| {
                        ids.binary_search(&u32::from(entity.base.kind.id().0))
                            .is_ok()
                    }),
            carpet: entity.base.kind.extends("Llama"),
            armor: mount_can_use_slot(entity, EquipmentSlot::Body)
                && (entity.base.kind.extends("Llama")
                    || type_in_tag(entity.base.kind, "minecraft:can_wear_horse_armor")
                    || type_in_tag(entity.base.kind, CAN_WEAR_NAUTILUS_ARMOR)),
        }
    }

    pub(crate) fn mount_menu_items(&self, mount: EntityId, size: usize) -> Vec<Slot> {
        let mut items: Vec<Slot> = vec![None; size];
        let Some(entity) = self.entities.store.get(mount) else {
            return items;
        };
        if let Some(cargo) = crate::vehicles::cargo_of(entity) {
            for (slot, stack) in items.iter_mut().zip(&cargo.items) {
                slot.clone_from(stack);
            }
            return items;
        }
        if let Some(living) = entity.living() {
            if size > SADDLE {
                items[SADDLE] = living.equipment(EquipmentSlot::Saddle).cloned();
            }
            if size > BODY {
                items[BODY] = living.equipment(EquipmentSlot::Body).cloned();
            }
        }
        if let Some(state) = crate::kinds::mount_of(entity) {
            for (index, stack) in state.inventory.iter().enumerate() {
                if let Some(slot) = items.get_mut(equine::BODY_SLOT + 1 + index) {
                    slot.clone_from(stack);
                }
            }
        }
        items
    }

    pub(crate) fn write_mount_items(&mut self, mount: EntityId, items: &[Slot]) {
        if let Some(cargo) = self
            .entities
            .store
            .get_mut(mount)
            .and_then(crate::vehicles::cargo_mut)
        {
            for (slot, stack) in cargo.items.iter_mut().zip(items) {
                slot.clone_from(stack);
            }
            return;
        }
        let mut changed = Vec::new();
        if let Some(entity) = self.entities.store.get_mut(mount) {
            if let Some(living) = entity.living_mut() {
                for (slot, index) in [(EquipmentSlot::Saddle, SADDLE), (EquipmentSlot::Body, BODY)]
                {
                    let stack = items.get(index).cloned().flatten();
                    if living.equipment[living::slot_index(slot)] != stack {
                        living.equipment[living::slot_index(slot)] = stack.clone();
                        changed.push((wire_slot(slot), stack));
                    }
                }
            }
            if let Some(mount) = entity
                .living_mut()
                .and_then(|living| living.mob.as_mut())
                .and_then(|mob| mob.mount.as_deref_mut())
            {
                for (index, slot) in mount.inventory.iter_mut().enumerate() {
                    *slot = items.get(equine::BODY_SLOT + 1 + index).cloned().flatten();
                }
            }
        }
        if !changed.is_empty() {
            self.push(
                Audience::Trackers(mount),
                ClientEvent::EntityEquipment {
                    entity: mount,
                    slots: changed,
                },
            );
        }
    }

    pub(crate) fn mount_open_in_reach(&self, player: PlayerId, open: &OpenMenu) -> bool {
        let (Some(mount), Some(state)) = (open.mount, self.players.get(&player)) else {
            return false;
        };
        state.open_menu.is_none()
            && state.plugin_menu.is_none()
            && !state.vitals.is_dead()
            && self.mount_menu_valid_for(player, mount, open.menu.kind())
    }

    pub(crate) fn mount_menu_valid_for(
        &self,
        player: PlayerId,
        mount: EntityId,
        kind: MenuKind,
    ) -> bool {
        let Some(state) = self.players.get(&player) else {
            return false;
        };
        let Some(entity) = self.entities.store.get(mount) else {
            return false;
        };
        let cargo = crate::vehicles::cargo_of(entity).is_some();
        let alive = cargo
            || entity
                .living()
                .is_some_and(|living| !living::is_dead_or_dying(&entity.base, living));
        let near = Vec3::new(
            entity.base.position.x,
            entity.base.position.y + f64::from(entity.base.dimensions.height) / 2.0,
            entity.base.position.z,
        )
        .distance_squared(state.position)
            <= INTERACTION_RANGE_SQUARED + f64::from(entity.base.dimensions.height);
        alive
            && near
            && (cargo && kind == crate::vehicles::cargo_menu(entity)
                || self.mount_menu_kind(mount) == kind)
    }

    pub(crate) fn show_mount_menu(&mut self, player: PlayerId, mut open: OpenMenu) {
        let Some(mount) = open.mount else {
            return;
        };
        let items = self.mount_menu_items(mount, open.menu.kind().container_size());
        let title = self
            .entities
            .store
            .get(mount)
            .map_or("", crate::vehicles::cargo_title);
        let kind = open.menu.kind();
        let Some(state) = self.players.get_mut(&player) else {
            return;
        };
        let window = next_window(state);
        open.window = window;
        open.local = items.clone();
        open.title = title;
        match kind {
            MenuKind::Mount { columns, .. } => state.link.send(ClientEvent::OpenMountScreen {
                window,
                columns: i32::from(columns),
                entity: mount,
            }),
            kind => state.link.send(ClientEvent::OpenScreen {
                window,
                menu: kind.protocol_id(),
                title: rspigot_domain::text::Component::translatable(title, Vec::new()),
            }),
        }
        sync_menu_view(
            &state.link,
            window,
            &mut open.state_id,
            &mut open.menu,
            &items,
            &state.inventory,
            true,
        );
        state.open_menu = Some(open);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use rspigot_blocks::{Block, Stone};
    use rspigot_domain::chunk::ChunkColumn;
    use rspigot_domain::text::Component;
    use rspigot_domain::world::Dimension;
    use rspigot_domain::{BlockPos, ChunkPos, Identifier};
    use rspigot_nbt::Compound;

    use super::*;
    use crate::config::{GameConfig, LevelData};
    use crate::events::ClientEvent;
    use crate::ports::{ChunkGenerator, ChunkStore, ClientLink, EntityStore, StoreError};
    use crate::status::StatusBoard;

    struct Quiet;

    impl ClientLink for Quiet {
        fn send(&self, _: ClientEvent) {}

        fn disconnect(&self, _: Component) {}

        fn is_connected(&self) -> bool {
            true
        }
    }

    impl ChunkStore for Quiet {
        fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
            Ok(None)
        }

        fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
            Ok(())
        }

        fn flush(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl EntityStore for Quiet {
        fn load_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
        ) -> Result<Option<Vec<Compound>>, StoreError> {
            Ok(None)
        }

        fn save_entities(
            &self,
            _: &Identifier,
            _: ChunkPos,
            _: &[Compound],
        ) -> Result<(), StoreError> {
            Ok(())
        }
    }

    impl ChunkGenerator for Quiet {
        fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
            let mut chunk = ChunkColumn::empty(pos, dimension.height, rspigot_domain::BiomeId(0));
            for x in 0..16 {
                for z in 0..16 {
                    let at = BlockPos::new(pos.min_block_x() + x, 63, pos.min_block_z() + z);
                    chunk.set_block(at, Stone::DEFAULT_STATE);
                }
            }
            chunk
        }

        fn spawn_point(&self, _: &Dimension) -> Vec3 {
            Vec3::new(0.5, 64.0, 0.5)
        }
    }

    fn server() -> Server<Quiet> {
        let config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 1,
            ..GameConfig::default()
        };
        let mut server = Server::new(
            config,
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        )
        .with_rng_seed(7);
        server.wait_for_spawn(Duration::from_secs(10));
        server
    }

    fn mount(server: &mut Server<Quiet>, kind: Kind, tame: bool) -> EntityId {
        let mut base = server.new_entity_base(kind);
        base.position = Vec3::new(0.5, 64.0, 0.5);
        let mut entity = crate::mob_actions::new_mob(base);
        tamable::define(&mut entity.base);
        tamable::set_tame(&mut entity.base, tame);
        if let rspigot_domain::entity::EntityState::Living(living) = &mut entity.state {
            living::set_health(&mut entity.base, living, 15.0);
        }
        server.place_entity(entity).expect("the mount is placed")
    }

    #[test]
    fn a_tame_nautilus_menu_has_a_saddle_and_an_armor_slot_and_no_carpet() {
        let mut server = server();
        let nautilus = mount(&mut server, Kind::Nautilus, true);
        assert_eq!(
            server.mount_menu_kind(nautilus),
            MenuKind::Mount {
                columns: 0,
                saddle: true,
                armor: true,
                carpet: false
            }
        );
    }

    #[test]
    fn a_wild_nautilus_menu_offers_no_slot() {
        let mut server = server();
        let nautilus = mount(&mut server, Kind::Nautilus, false);
        assert_eq!(
            server.mount_menu_kind(nautilus),
            MenuKind::Mount {
                columns: 0,
                saddle: false,
                armor: false,
                carpet: false
            }
        );
    }
}
