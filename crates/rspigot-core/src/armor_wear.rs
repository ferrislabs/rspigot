use rspigot_domain::damage::DamageTag;
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::PlayerId;
use rspigot_domain::stack_components;
use rspigot_items::ItemKind;

use crate::events::Hand;
use crate::health::{CHEST_SLOT, DamageSource, FEET_SLOT, HEAD_SLOT, LEGS_SLOT};
use crate::ports::ClientLink;
use crate::server::Server;

const HELMET_FACTOR: f32 = 0.75;
const WEAR_DIVISOR: f32 = 4.0;
const DAMAGE_ON_HURT: &str = "damage_on_hurt";
const ARMOR_ORDER: [usize; 4] = [FEET_SLOT, LEGS_SLOT, CHEST_SLOT, HEAD_SLOT];

fn wear_per_piece(amount: f32) -> i32 {
    (amount / WEAR_DIVISOR).max(1.0) as i32
}

fn wears_on_hurt(stack: &ItemStack, source: &DamageSource) -> bool {
    let Some(_) = stack_components::equippable(stack) else {
        return false;
    };
    let flagged = stack
        .components
        .get_compound("minecraft:equippable")
        .and_then(|component| component.get_bool(DAMAGE_ON_HURT));
    let on_hurt = flagged.unwrap_or(stack.item != ItemKind::Elytra.id());
    on_hurt
        && stack_components::max_damage(stack).is_some()
        && !crate::items::stack_resists(stack, source.kind)
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn wear_armor_for_hit(
        &mut self,
        id: PlayerId,
        source: &DamageSource,
        amount: f32,
        helmeted: bool,
    ) {
        if amount <= 0.0 {
            return;
        }
        if helmeted {
            let raw = amount / HELMET_FACTOR;
            self.wear_pieces(id, source, raw, &[HEAD_SLOT]);
        }
        if !source.kind.is(DamageTag::BypassesArmor) {
            self.wear_pieces(id, source, amount, &ARMOR_ORDER);
        }
    }

    fn wear_pieces(&mut self, id: PlayerId, source: &DamageSource, amount: f32, slots: &[usize]) {
        let each = wear_per_piece(amount);
        for slot in slots {
            let worn = self
                .players
                .get(&id)
                .and_then(|player| player.inventory.get(*slot))
                .is_some_and(|stack| wears_on_hurt(stack, source));
            if worn {
                self.wear_slot(id, Hand::Main, *slot, each);
            }
        }
    }
}
