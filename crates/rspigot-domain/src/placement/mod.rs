mod connect;
mod rails;
mod replace;
mod scaffolding;
mod shape;
mod support;
mod survive;

pub use connect::{connection_state, stairs_shape};
pub use rails::{RailChange, is_rail, rail_placed, rail_removal_needed};
pub use replace::{Adjusted, Click, Look, adjust, can_be_replaced};
pub use scaffolding::{
    ScaffoldTarget, distance as scaffolding_distance, placed_state as scaffolding_placed_state,
    target as scaffolding_target,
};
pub use shape::{Shaped, update_shape};
pub use survive::{
    can_survive, growing_plant_head_age, is_deferred, is_growing_plant_head, survival_replacement,
};

#[cfg(test)]
mod tests;
