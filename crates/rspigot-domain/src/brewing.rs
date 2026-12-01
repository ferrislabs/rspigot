use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use rspigot_data::brewing::{self, Mix};
use rspigot_items::{ItemKind, ItemSet};

use crate::item::{ItemStack, Slot, with_count};
use crate::potion::{self, PotionContents};
use crate::stack_components;

pub const BOTTLES: usize = 3;
pub const INGREDIENT: usize = 3;
pub const FUEL: usize = 4;
pub const SLOTS: usize = 5;
pub const DEFAULT_BREW_TIME: i32 = 400;
pub const BREW_EVENT: i32 = 1035;
const DEFAULT_SPEED: f32 = 1.0;

#[derive(Debug, Clone, PartialEq)]
pub struct BrewingStand {
    pub items: [Slot; SLOTS],
    pub brew_time: i32,
    pub total_brew_time: i32,
    pub fuel: i32,
    pub total_fuel: i32,
    pub speed: f32,
    pub ingredient: Option<ItemKind>,
}

impl Default for BrewingStand {
    fn default() -> Self {
        Self {
            items: [None, None, None, None, None],
            brew_time: 0,
            total_brew_time: 0,
            fuel: 0,
            total_fuel: 0,
            speed: DEFAULT_SPEED,
            ingredient: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Fuel { fuel: ItemStack, power: i32 },
    Start { source: ItemStack, total: i32 },
    Brew { results: Vec<Slot>, fuel: i32 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FuelAnswer {
    Cancelled,
    Use { power: i32, consuming: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub enum BrewAnswer {
    Cancelled,
    Results(Vec<Slot>),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Answers {
    pub fuel: Option<FuelAnswer>,
    pub start: Option<i32>,
    pub brew: Option<BrewAnswer>,
}

impl Answers {
    pub fn settle_default(&mut self, ask: &Ask) {
        match ask {
            Ask::Fuel { power, .. } => {
                self.fuel = Some(FuelAnswer::Use {
                    power: *power,
                    consuming: true,
                });
            }
            Ask::Start { total, .. } => self.start = Some(*total),
            Ask::Brew { results, .. } => self.brew = Some(BrewAnswer::Results(results.clone())),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    Done(Tick),
    Ask(Ask),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick {
    pub bottles: [bool; BOTTLES],
    pub brewed: bool,
}

fn name_of(stack: &ItemStack) -> Option<&'static str> {
    stack.item.kind().map(ItemKind::name)
}

#[derive(Debug, Clone, PartialEq)]
pub struct DatapackMix {
    pub id: &'static str,
    pub input: ItemKind,
    pub potions: Vec<&'static str>,
    pub reagent: ItemSet,
    pub output: ItemStack,
}

#[derive(Debug, Default)]
pub struct DatapackMixes {
    mixes: Vec<DatapackMix>,
    overridden: HashSet<&'static str>,
}

impl DatapackMixes {
    pub fn add(&mut self, mix: DatapackMix) {
        self.overridden.insert(mix.id);
        self.mixes.push(mix);
    }

    pub fn is_empty(&self) -> bool {
        self.mixes.is_empty()
    }
}

thread_local! {
    static DATAPACK: RefCell<Rc<DatapackMixes>> = RefCell::new(Rc::default());
}

pub fn activate_datapack_mixes(mixes: DatapackMixes) {
    DATAPACK.with(|active| *active.borrow_mut() = Rc::new(mixes));
}

fn datapack() -> Rc<DatapackMixes> {
    DATAPACK.with(|active| Rc::clone(&active.borrow()))
}

enum Hit<'a> {
    Vanilla(&'static Mix),
    Datapack(&'a DatapackMix),
}

pub fn is_reagent(stack: &ItemStack) -> bool {
    let Some(name) = name_of(stack) else {
        return false;
    };
    let datapack = datapack();
    datapack
        .mixes
        .iter()
        .any(|mix| mix.reagent.contains(stack.item))
        || brewing::all()
            .iter()
            .any(|mix| mix.reagent == name && !datapack.overridden.contains(mix.id))
}

pub fn is_container(stack: &ItemStack) -> bool {
    matches!(
        stack.item.kind(),
        Some(
            ItemKind::Potion
                | ItemKind::SplashPotion
                | ItemKind::LingeringPotion
                | ItemKind::GlassBottle
        )
    )
}

pub fn is_fuel(stack: &ItemStack) -> bool {
    stack_components::brewing_fuel(stack).is_some()
}

fn mix_for<'a>(
    datapack: &'a DatapackMixes,
    bottle: &ItemStack,
    ingredient: &ItemStack,
) -> Option<Hit<'a>> {
    let item = name_of(bottle)?;
    let potion = PotionContents::of(bottle);
    let potion = potion
        .is_potion_without_custom_effects()
        .then_some(potion.potion)
        .flatten()?;
    if let Some(mix) = datapack.mixes.iter().find(|mix| {
        mix.input.id() == bottle.item
            && mix.potions.iter().any(|name| str::eq(name, potion))
            && mix.reagent.contains(ingredient.item)
    }) {
        return Some(Hit::Datapack(mix));
    }
    brewing::find(item, potion, name_of(ingredient)?)
        .filter(|mix| !datapack.overridden.contains(mix.id))
        .map(Hit::Vanilla)
}

pub fn mixed(bottle: &ItemStack, ingredient: &ItemStack) -> Slot {
    let datapack = datapack();
    match mix_for(&datapack, bottle, ingredient) {
        None => Some(bottle.clone()),
        Some(Hit::Datapack(mix)) => Some(mix.output.clone()),
        Some(Hit::Vanilla(mix)) => {
            let kind = ItemKind::from_name(mix.output)?;
            Some(potion::stack(kind, mix.output_potion))
        }
    }
}

fn brewable(items: &[Slot; SLOTS]) -> bool {
    let Some(ingredient) = items[INGREDIENT].as_ref() else {
        return false;
    };
    let datapack = datapack();
    is_reagent(ingredient)
        && items[..BOTTLES]
            .iter()
            .flatten()
            .any(|bottle| mix_for(&datapack, bottle, ingredient).is_some())
}

fn bottles(items: &[Slot; SLOTS]) -> [bool; BOTTLES] {
    std::array::from_fn(|index| items[index].is_some())
}

impl BrewingStand {
    pub fn data(&self) -> [i16; 4] {
        let short = |value: i32| i16::try_from(value).unwrap_or(i16::MAX);
        [
            short(self.brew_time),
            short(self.fuel),
            short(self.total_brew_time),
            short(self.total_fuel),
        ]
    }

    pub fn step(&mut self, answers: &Answers) -> Progress {
        if self.fuel <= 0
            && let Some(fuel) = self.items[FUEL].clone().filter(is_fuel)
            && let Some(component) = stack_components::brewing_fuel(&fuel)
        {
            match &answers.fuel {
                None => {
                    return Progress::Ask(Ask::Fuel {
                        fuel,
                        power: component.uses,
                    });
                }
                Some(FuelAnswer::Cancelled) => {
                    return Progress::Done(self.settled(false));
                }
                Some(FuelAnswer::Use { power, consuming }) => {
                    self.fuel = *power;
                    self.total_fuel = *power;
                    self.speed = component.speed;
                    if *power > 0 && *consuming {
                        self.items[FUEL] =
                            with_count(&fuel, u32::from(fuel.count.get()).saturating_sub(1));
                    }
                }
            }
        }
        let brewable = brewable(&self.items);
        let ingredient = self.items[INGREDIENT].clone();
        let mut brewed = false;
        if self.brew_time > 0 {
            self.brew_time -= 1;
            if self.brew_time <= 0 && brewable {
                match self.brew(&answers.brew) {
                    Ok(done) => brewed = done,
                    Err(ask) => return Progress::Ask(ask),
                }
            } else if !brewable
                || ingredient.as_ref().and_then(|stack| stack.item.kind()) != self.ingredient
            {
                self.brew_time = 0;
            }
        } else if brewable && self.fuel > 0 {
            let speed = if self.speed > 0.0 {
                self.speed
            } else {
                DEFAULT_SPEED
            };
            let Some(source) = ingredient else {
                return Progress::Done(self.settled(false));
            };
            let total = (DEFAULT_BREW_TIME as f32 / speed).ceil() as i32;
            let Some(answer) = answers.start else {
                return Progress::Ask(Ask::Start { source, total });
            };
            self.fuel -= 1;
            self.brew_time = answer;
            self.total_brew_time = answer;
            self.ingredient = source.item.kind();
        }
        Progress::Done(self.settled(brewed))
    }

    fn settled(&self, brewed: bool) -> Tick {
        Tick {
            bottles: bottles(&self.items),
            brewed,
        }
    }

    fn brew(&mut self, answer: &Option<BrewAnswer>) -> Result<bool, Ask> {
        let Some(ingredient) = self.items[INGREDIENT].clone() else {
            return Ok(false);
        };
        let results = match answer {
            None => {
                let results: Vec<Slot> = self.items[..BOTTLES]
                    .iter()
                    .map(|bottle| {
                        bottle
                            .as_ref()
                            .and_then(|bottle| mixed(bottle, &ingredient))
                    })
                    .collect();
                return Err(Ask::Brew {
                    results,
                    fuel: self.fuel,
                });
            }
            Some(BrewAnswer::Cancelled) => return Ok(false),
            Some(BrewAnswer::Results(results)) => results,
        };
        for (index, slot) in self.items[..BOTTLES].iter_mut().enumerate() {
            *slot = results.get(index).cloned().flatten();
        }
        self.items[INGREDIENT] = with_count(&ingredient, u32::from(ingredient.count.get()) - 1);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enchant::tests::stack as single;

    fn stack(name: &str, count: u32) -> ItemStack {
        with_count(&single(name), count).unwrap()
    }

    fn water() -> ItemStack {
        potion::stack(ItemKind::Potion, "minecraft:water")
    }

    fn stand() -> BrewingStand {
        let mut stand = BrewingStand::default();
        stand.items[0] = Some(water());
        stand.items[INGREDIENT] = Some(stack("minecraft:nether_wart", 2));
        stand.items[FUEL] = Some(stack("minecraft:blaze_powder", 2));
        stand
    }

    fn run(stand: &mut BrewingStand, answers: &mut Answers) -> Tick {
        loop {
            let mut next = stand.clone();
            match next.step(answers) {
                Progress::Done(tick) => {
                    *stand = next;
                    return tick;
                }
                Progress::Ask(ask) => answers.settle_default(&ask),
            }
        }
    }

    #[test]
    fn nether_wart_makes_water_awkward() {
        let mixed = mixed(&water(), &stack("minecraft:nether_wart", 1)).unwrap();
        assert!(PotionContents::of(&mixed).is("minecraft:awkward"));
    }

    #[test]
    fn a_bottle_with_no_recipe_comes_out_unchanged() {
        let bottle = potion::stack(ItemKind::Potion, "minecraft:awkward");
        assert_eq!(
            mixed(&bottle, &stack("minecraft:stick", 1)),
            Some(bottle.clone())
        );
    }

    #[test]
    fn the_first_tick_burns_one_fuel_and_starts_four_hundred_ticks() {
        let mut stand = stand();
        run(&mut stand, &mut Answers::default());
        assert_eq!(stand.fuel, 19);
        assert_eq!(stand.brew_time, 400);
        assert_eq!(stand.total_brew_time, 400);
        assert_eq!(stand.items[FUEL].as_ref().unwrap().count.get(), 1);
    }

    #[test]
    fn the_brew_completes_after_four_hundred_more_ticks() {
        let mut stand = stand();
        run(&mut stand, &mut Answers::default());
        let mut last = None;
        for _ in 0..400 {
            last = Some(run(&mut stand, &mut Answers::default()));
        }
        assert!(last.unwrap().brewed);
        assert!(PotionContents::of(stand.items[0].as_ref().unwrap()).is("minecraft:awkward"));
        assert_eq!(stand.items[INGREDIENT].as_ref().unwrap().count.get(), 1);
        assert_eq!(stand.brew_time, 0);
    }

    #[test]
    fn removing_the_ingredient_stops_the_brew() {
        let mut stand = stand();
        run(&mut stand, &mut Answers::default());
        stand.items[INGREDIENT] = None;
        run(&mut stand, &mut Answers::default());
        assert_eq!(stand.brew_time, 0);
    }

    #[test]
    fn without_a_recipe_nothing_starts() {
        let mut stand = stand();
        stand.items[INGREDIENT] = Some(stack("minecraft:stick", 1));
        run(&mut stand, &mut Answers::default());
        assert_eq!(stand.brew_time, 0);
        assert_eq!(stand.fuel, 20);
    }

    #[test]
    fn a_cancelled_fuel_ask_keeps_the_powder_and_the_stand_cold() {
        let mut stand = stand();
        let mut answers = Answers {
            fuel: Some(FuelAnswer::Cancelled),
            ..Answers::default()
        };
        run(&mut stand, &mut answers);
        assert_eq!(stand.fuel, 0);
        assert_eq!(stand.items[FUEL].as_ref().unwrap().count.get(), 2);
    }

    #[test]
    fn a_cancelled_brew_keeps_every_bottle_and_the_ingredient() {
        let mut stand = stand();
        run(&mut stand, &mut Answers::default());
        stand.brew_time = 1;
        let mut answers = Answers {
            brew: Some(BrewAnswer::Cancelled),
            ..Answers::default()
        };
        let tick = run(&mut stand, &mut answers);
        assert!(!tick.brewed);
        assert!(PotionContents::of(stand.items[0].as_ref().unwrap()).is("minecraft:water"));
        assert_eq!(stand.items[INGREDIENT].as_ref().unwrap().count.get(), 2);
    }

    #[test]
    fn a_non_consuming_fuel_answer_keeps_the_powder() {
        let mut stand = stand();
        let mut answers = Answers {
            fuel: Some(FuelAnswer::Use {
                power: 5,
                consuming: false,
            }),
            ..Answers::default()
        };
        run(&mut stand, &mut answers);
        assert_eq!(stand.fuel, 4);
        assert_eq!(stand.items[FUEL].as_ref().unwrap().count.get(), 2);
    }

    #[test]
    fn only_blaze_powder_is_fuel_and_only_bottles_are_containers() {
        assert!(is_fuel(&stack("minecraft:blaze_powder", 1)));
        assert!(!is_fuel(&stack("minecraft:coal", 1)));
        assert!(is_container(&stack("minecraft:glass_bottle", 1)));
        assert!(is_container(&water()));
        assert!(!is_container(&stack("minecraft:stick", 1)));
        assert!(is_reagent(&stack("minecraft:nether_wart", 1)));
    }

    fn fueled(name: &str, uses: i32, speed: f32) -> ItemStack {
        let mut fuel = stack(name, 2);
        fuel.components.insert(
            crate::stack_components::BREWING_FUEL.name,
            rspigot_nbt::Compound::new()
                .with("uses", uses)
                .with("speed_multiplier", speed),
        );
        fuel
    }

    #[test]
    fn blaze_powder_gives_twenty_uses_at_normal_speed() {
        let mut stand = stand();
        run(&mut stand, &mut Answers::default());
        assert_eq!(stand.total_fuel, 20);
        assert_eq!(stand.speed, 1.0);
        assert_eq!(stand.total_brew_time, 400);
    }

    #[test]
    fn sugar_with_a_brewing_fuel_component_fuels_at_its_own_uses_and_speed() {
        let mut stand = stand();
        stand.items[FUEL] = Some(fueled("minecraft:sugar", 5, 2.0));
        assert!(is_fuel(stand.items[FUEL].as_ref().unwrap()));
        run(&mut stand, &mut Answers::default());
        assert_eq!(stand.total_fuel, 5);
        assert_eq!(stand.fuel, 4);
        assert_eq!(stand.speed, 2.0);
        assert_eq!(stand.total_brew_time, 200);
        assert_eq!(stand.items[FUEL].as_ref().unwrap().count.get(), 1);
    }

    #[test]
    fn the_fuel_ask_carries_the_component_uses() {
        let mut stand = stand();
        stand.items[FUEL] = Some(fueled("minecraft:sugar", 5, 2.0));
        let Progress::Ask(Ask::Fuel { power, .. }) = stand.step(&Answers::default()) else {
            panic!("expected a fuel ask");
        };
        assert_eq!(power, 5);
    }

    #[test]
    fn blaze_powder_without_its_component_is_not_a_fuel() {
        let mut powder = stack("minecraft:blaze_powder", 1);
        powder.components.insert(
            crate::stack_components::BREWING_FUEL.removed,
            rspigot_nbt::Compound::new(),
        );
        assert!(!is_fuel(&powder));
        let mut stand = stand();
        stand.items[FUEL] = Some(powder);
        run(&mut stand, &mut Answers::default());
        assert_eq!(stand.fuel, 0);
        assert_eq!(stand.brew_time, 0);
    }

    #[test]
    fn the_stand_publishes_four_data_slots() {
        let mut stand = stand();
        run(&mut stand, &mut Answers::default());
        assert_eq!(stand.data(), [400, 19, 400, 20]);
    }

    fn swift_mix(id: &'static str) -> DatapackMix {
        DatapackMix {
            id,
            input: ItemKind::Potion,
            potions: vec!["minecraft:awkward"],
            reagent: rspigot_items::ItemSet::Direct(Box::leak(Box::new([ItemKind::Stick.id()]))),
            output: potion::stack(ItemKind::Potion, "minecraft:swiftness"),
        }
    }

    #[test]
    fn a_datapack_mix_brews_and_makes_its_reagent_valid() {
        let mut mixes = DatapackMixes::default();
        mixes.add(swift_mix("t:swift"));
        activate_datapack_mixes(mixes);
        let awkward = potion::stack(ItemKind::Potion, "minecraft:awkward");
        let made = mixed(&awkward, &stack("minecraft:stick", 1)).unwrap();
        assert!(PotionContents::of(&made).is("minecraft:swiftness"));
        assert!(is_reagent(&stack("minecraft:stick", 1)));
        activate_datapack_mixes(DatapackMixes::default());
        assert!(!is_reagent(&stack("minecraft:stick", 1)));
    }

    #[test]
    fn a_datapack_mix_with_a_vanilla_id_replaces_the_vanilla_one() {
        let mut mixes = DatapackMixes::default();
        mixes.add(swift_mix("minecraft:brewing/potion_water_nether_wart"));
        activate_datapack_mixes(mixes);
        let wart = stack("minecraft:nether_wart", 1);
        assert_eq!(mixed(&water(), &wart), Some(water()));
        activate_datapack_mixes(DatapackMixes::default());
        assert!(PotionContents::of(&mixed(&water(), &wart).unwrap()).is("minecraft:awkward"));
    }
}
