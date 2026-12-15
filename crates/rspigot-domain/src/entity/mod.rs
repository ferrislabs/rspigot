mod aabb;
pub mod ageable;
pub mod air;
pub mod armor_stand;
pub mod arrow;
mod base;
pub mod boat;
pub mod bullet;
pub mod cloud;
pub mod crystal;
pub mod current;
pub mod cushion;
mod data;
pub mod decor;
pub mod falling;
pub mod fangs;
pub mod fire;
pub mod firework;
pub mod fluid;
pub mod gossip;
pub mod hanging;
pub mod hook;
pub mod hurting;
pub mod item;
pub mod knot;
pub mod leash;
pub mod lightning;
pub mod living;
pub mod mannequin;
pub mod minecart;
pub mod neutral;
pub mod orb;
pub mod physics;
#[cfg(test)]
mod physics_tests;
pub mod pickup;
pub mod raycast;
pub mod reward;
pub mod riding;
pub mod save;
pub mod spawn;
pub mod species;
pub mod step;
pub mod step_sound;
mod store;
pub mod tamable;
pub mod thrown;
pub mod tnt;
pub mod tracker;
mod tracking_range;
pub mod trade_gen;
pub mod trading;
pub mod variants;
pub mod vehicle;
pub mod view_anchor;
pub mod visibility;

use rspigot_nbt::Compound;

pub use aabb::{Aabb, Axis};
pub use base::{
    DATA_AIR_SUPPLY, DATA_CUSTOM_NAME, DATA_CUSTOM_NAME_VISIBLE, DATA_NO_GRAVITY, DATA_POSE,
    DATA_SHARED_FLAGS, DATA_SILENT, DATA_TICKS_FROZEN, EntityBase, FLAG_GLOWING, FLAG_INVISIBLE,
    FLAG_ON_FIRE, MAX_AIR_SUPPLY, RemovalReason,
};
pub use data::{ParticleSetting, Pose, StateKind, SyncedData, SyncedValue, VariantKind};
pub use falling::FallingState;
pub use item::ItemState;
pub use living::{LivingState, MobState};
pub use orb::OrbState;
pub use physics::BlockView;
pub use store::{DuplicateUuid, Entities};
pub use tracker::EntityTracker;
pub use tracking_range::{ActivationType, TrackingRanges, activation_type, tracking_range};

#[derive(Debug, Clone, PartialEq)]
pub enum EntityState {
    Item(ItemState),
    Arrow(Box<arrow::ArrowState>),
    Thrown(Box<thrown::ThrownState>),
    Hurting(Box<hurting::HurtingState>),
    Bullet(Box<bullet::BulletState>),
    Fangs(fangs::FangsState),
    Crystal(crystal::CrystalState),
    Tnt(tnt::TntState),
    Cloud(Box<cloud::CloudState>),
    Falling(FallingState),
    Lightning(lightning::LightningState),
    Hanging(hanging::HangingState),
    Cushion(cushion::CushionState),
    Hook(Box<hook::HookState>),
    Firework(Box<firework::FireworkState>),
    Stand(Box<armor_stand::StandState>),
    Boat(Box<boat::BoatState>),
    Minecart(Box<minecart::MinecartState>),
    Living(Box<LivingState>),
    Orb(OrbState),
    Decor(Box<decor::DecorState>),
    Inert(Compound),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub base: EntityBase,
    pub state: EntityState,
    pub extra: Compound,
}

impl Entity {
    pub fn new(base: EntityBase, state: EntityState) -> Self {
        Self {
            base,
            state,
            extra: Compound::new(),
        }
    }

    pub fn is_simulated(&self) -> bool {
        !matches!(self.state, EntityState::Inert(_))
    }

    pub fn living(&self) -> Option<&LivingState> {
        match &self.state {
            EntityState::Living(living) => Some(living),
            _ => None,
        }
    }

    pub fn living_mut(&mut self) -> Option<&mut LivingState> {
        match &mut self.state {
            EntityState::Living(living) => Some(living),
            _ => None,
        }
    }

    pub fn is_baby(&self) -> bool {
        let Some(mob) = self.living().and_then(|living| living.mob.as_ref()) else {
            return false;
        };
        if let Some(ageable) = &mob.ageable {
            return ageable::is_baby(&self.base, ageable);
        }
        match mob.species {
            species::Species::Zombie(_) => species::zombie_is_baby(&self.base),
            species::Species::Piglin(_) => species::piglin::is_baby(&self.base),
            species::Species::Hoglin(_) => species::hoglin::is_zoglin_baby(&self.base),
            _ => false,
        }
    }

    pub fn add_entity_data(&self) -> i32 {
        match &self.state {
            EntityState::Falling(falling) => i32::from(falling.state.0),
            EntityState::Hanging(_) => hanging::data_3d(hanging::facing(&self.base)),
            _ => 0,
        }
    }
}
