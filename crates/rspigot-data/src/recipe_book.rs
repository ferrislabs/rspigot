use crate::generated::recipe_book::RECIPES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookRecipe {
    pub id: &'static str,
    pub category: u8,
    pub group: &'static str,
}

pub fn all() -> &'static [BookRecipe] {
    &RECIPES
}

pub fn find(id: &str) -> Option<(usize, &'static BookRecipe)> {
    RECIPES
        .binary_search_by(|recipe| recipe.id.cmp(id))
        .ok()
        .map(|index| (index, &RECIPES[index]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_are_sorted_so_that_a_search_finds_them() {
        assert!(all().windows(2).all(|pair| pair[0].id < pair[1].id));
        let (index, recipe) = find("minecraft:acacia_planks").expect("a recipe");
        assert_eq!(all()[index], *recipe);
        assert_eq!(recipe.group, "planks");
        assert_eq!(recipe.category, 0);
        assert!(find("minecraft:nope").is_none());
    }

    #[test]
    fn the_table_holds_every_recipe_the_data_folder_puts_in_the_book() {
        let in_category = |category| all().iter().filter(|r| r.category == category).count();
        assert_eq!(all().len(), 1739);
        assert_eq!(in_category(10), 351);
        assert_eq!(in_category(11), 30);
        assert_eq!(in_category(12), 9);
        assert_eq!(
            in_category(0) + in_category(1) + in_category(2) + in_category(3),
            1_242
        );
        assert!(find("minecraft:black_shulker_box").is_some());
        assert!(find("minecraft:tipped_arrow").is_some());
        assert!(find("minecraft:leather_boots_dyed").is_some());
        assert!(find("minecraft:decorated_pot").is_none());
        assert!(find("minecraft:banner_duplicate").is_none());
    }
}
