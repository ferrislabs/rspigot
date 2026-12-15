use rspigot_plugin_protocol::v1::{
    self, entity_edit, entity_order, extra_answer, extra_question, from_plugin, player_extra,
    typed_change::Change,
};

use crate::extras::{ask_extra, expect_extra};
use crate::link::Link;
use crate::{Entity, EntityType, Error, Player};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageState {
    pub no_damage_ticks: i32,
    pub max_no_damage_ticks: i32,
    pub last_damage: f32,
    pub collidable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerNames {
    pub display_name: Option<String>,
    pub tab_list_name: Option<String>,
}

fn edit(link: &Link, entity: i32, edit: entity_edit::Edit) {
    link.order(from_plugin::Body::Entity(v1::EntityOrder {
        entity,
        order: Some(entity_order::Order::Edit(v1::EntityEdit {
            edit: Some(edit),
        })),
    }));
}

async fn damage_state(link: &Link, entity: i32) -> Result<DamageState, Error> {
    let answer = ask_extra(link, extra_question::Query::DamageState(entity)).await?;
    expect_extra(answer, |answer| match answer {
        extra_answer::Answer::DamageState(state) => Some(DamageState {
            no_damage_ticks: state.no_damage_ticks,
            max_no_damage_ticks: state.max_no_damage_ticks,
            last_damage: state.last_damage,
            collidable: state.collidable,
        }),
        _ => None,
    })
}

async fn has_line_of_sight(link: &Link, from: i32, to: i32) -> Result<bool, Error> {
    let answer = ask_extra(
        link,
        extra_question::Query::LineOfSight(v1::EntitySight { from, to }),
    )
    .await?;
    expect_extra(answer, |answer| match answer {
        extra_answer::Answer::Flag(flag) => Some(flag),
        _ => None,
    })
}

impl Entity {
    pub async fn get_damage_state(&self) -> Result<DamageState, Error> {
        damage_state(self.link(), self.entity_id).await
    }

    pub fn set_no_damage_ticks(&self, ticks: i32) {
        edit(
            self.link(),
            self.entity_id,
            entity_edit::Edit::SetNoDamageTicks(ticks),
        );
    }

    pub fn set_last_damage(&self, damage: f32) {
        edit(
            self.link(),
            self.entity_id,
            entity_edit::Edit::SetLastDamage(damage),
        );
    }

    pub fn set_collidable(&self, collidable: bool) {
        edit(
            self.link(),
            self.entity_id,
            entity_edit::Edit::SetCollidable(collidable),
        );
    }

    pub async fn has_line_of_sight(&self, other: &Entity) -> Result<bool, Error> {
        has_line_of_sight(self.link(), self.entity_id, other.entity_id).await
    }
}

impl Player {
    fn extra_order(&self, order: player_extra::Order) {
        self.link()
            .order(from_plugin::Body::Player(v1::PlayerOrder {
                player: self.uuid.to_string(),
                order: Some(v1::player_order::Order::Extra(v1::PlayerExtra {
                    order: Some(order),
                })),
            }));
    }

    pub async fn get_damage_state(&self) -> Result<DamageState, Error> {
        damage_state(self.link(), self.entity_id).await
    }

    pub fn set_no_damage_ticks(&self, ticks: i32) {
        edit(
            self.link(),
            self.entity_id,
            entity_edit::Edit::SetNoDamageTicks(ticks),
        );
    }

    pub fn set_last_damage(&self, damage: f32) {
        edit(
            self.link(),
            self.entity_id,
            entity_edit::Edit::SetLastDamage(damage),
        );
    }

    pub fn set_collidable(&self, collidable: bool) {
        edit(
            self.link(),
            self.entity_id,
            entity_edit::Edit::SetCollidable(collidable),
        );
    }

    pub async fn has_line_of_sight(&self, other: &Entity) -> Result<bool, Error> {
        has_line_of_sight(self.link(), self.entity_id, other.entity_id).await
    }

    pub fn set_spectator_target(&self, target: Option<&Entity>) {
        self.extra_order(player_extra::Order::SetSpectatorTarget(
            v1::OptionalEntity {
                entity: target.map(|entity| entity.entity_id),
            },
        ));
    }

    pub async fn get_spectator_target(&self) -> Result<Option<i32>, Error> {
        let answer = ask_extra(
            self.link(),
            extra_question::Query::SpectatorTarget(self.uuid.to_string()),
        )
        .await?;
        expect_extra(answer, |answer| match answer {
            extra_answer::Answer::SpectatorTarget(target) => Some(target.entity),
            _ => None,
        })
    }

    pub fn open_sign(&self, pos: crate::BlockPos, front: bool) {
        self.extra_order(player_extra::Order::OpenSign(v1::SignOpen {
            pos: Some(pos.to_wire()),
            front,
        }));
    }

    pub fn sleep(&self, bed: crate::BlockPos, force: bool) {
        self.extra_order(player_extra::Order::Sleep(v1::ForcedSleep {
            bed: Some(bed.to_wire()),
            force,
        }));
    }

    pub fn wake_up(&self, set_spawn: bool) {
        self.extra_order(player_extra::Order::WakeUp(set_spawn));
    }

    pub fn set_display_name(&self, name: Option<&str>) {
        self.extra_order(player_extra::Order::SetDisplayName(v1::OptionalText {
            text: name.map(str::to_owned),
        }));
    }

    pub fn set_tab_list_name(&self, name: Option<&str>) {
        self.extra_order(player_extra::Order::SetTabListName(v1::OptionalText {
            text: name.map(str::to_owned),
        }));
    }

    pub async fn get_names(&self) -> Result<PlayerNames, Error> {
        let answer = ask_extra(
            self.link(),
            extra_question::Query::PlayerNames(self.uuid.to_string()),
        )
        .await?;
        expect_extra(answer, |answer| match answer {
            extra_answer::Answer::PlayerNames(names) => Some(PlayerNames {
                display_name: names.display_name,
                tab_list_name: names.tab_list_name,
            }),
            _ => None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StandPart {
    Head,
    Body,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickupStatus {
    Disallowed,
    Allowed,
    CreativeOnly,
}

macro_rules! shaped {
    ($($name:ident => [$($kind:ident),+], $method:ident);+ $(;)?) => {
        $(
            #[derive(Debug, Clone)]
            pub struct $name {
                entity_id: i32,
                link: Link,
            }

            impl $name {
                fn change(&self, change: Change) {
                    self.link.order(from_plugin::Body::Entity(v1::EntityOrder {
                        entity: self.entity_id,
                        order: Some(entity_order::Order::Change(v1::TypedChange {
                            change: Some(change),
                        })),
                    }));
                }
            }
        )+

        impl Entity {
            $(
                pub fn $method(&self) -> Option<$name> {
                    matches!(self.kind, $(EntityType::$kind)|+).then(|| $name {
                        entity_id: self.entity_id,
                        link: self.link().clone(),
                    })
                }
            )+
        }
    };
}

shaped!(
    ArmorStand => [ArmorStand], as_armor_stand;
    Arrow => [Arrow, SpectralArrow], as_arrow;
);

impl ArmorStand {
    pub fn set_pose(&self, part: StandPart, degrees: (f32, f32, f32)) {
        self.change(Change::ArmorStandPose(v1::StandPose {
            part: part as u32,
            x: degrees.0,
            y: degrees.1,
            z: degrees.2,
        }));
    }

    pub fn set_small(&self, small: bool) {
        self.change(Change::ArmorStandSmall(small));
    }

    pub fn set_arms(&self, arms: bool) {
        self.change(Change::ArmorStandArms(arms));
    }

    pub fn set_base_plate(&self, base_plate: bool) {
        self.change(Change::ArmorStandNoBasePlate(!base_plate));
    }

    pub fn set_marker(&self, marker: bool) {
        self.change(Change::ArmorStandMarker(marker));
    }
}

impl Arrow {
    pub fn set_critical(&self, critical: bool) {
        self.change(Change::ArrowCrit(critical));
    }

    pub fn set_pierce_level(&self, level: i32) {
        self.change(Change::ArrowPierceLevel(level));
    }

    pub fn set_damage(&self, damage: f64) {
        self.change(Change::ArrowBaseDamage(damage));
    }

    pub fn set_pickup_status(&self, status: PickupStatus) {
        self.change(Change::ArrowPickup(status as u32));
    }
}
