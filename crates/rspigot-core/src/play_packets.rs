use rand::Rng;
use rspigot_domain::entity::save::{component_from_tag, component_to_tag};
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::PlayerId;
use rspigot_domain::text::Component;
use rspigot_domain::{BlockPos, EntityId, Rotation};
use rspigot_items::ItemKind;
use rspigot_nbt::{Compound, Tag};

use crate::commands::source::{Anchor, Source};
use crate::commands::text_resolve;
use crate::commands::{CommandSender, Target};
use crate::events::{ClientEvent, Hand, SoundSource};
use crate::game_rule_packet::RULE_NAMES;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};
use crate::sound::sound_range;

const GAMEMASTER: u8 = 2;
const WRITTEN_BOOK_CONTENT: &str = "minecraft:written_book_content";
const RESOLVED: &str = "resolved";
const PAGES: &str = "pages";
const RAW: &str = "raw";
const FILTERED: &str = "filtered";
const PAGE_LENGTH: usize = 32767;

fn resolve_component_tag(
    tag: &Tag,
    resolve: &impl Fn(&Component) -> Result<Component, Component>,
) -> Option<Tag> {
    let Some(component) = component_from_tag(tag) else {
        return Some(tag.clone());
    };
    let Ok(resolved) = resolve(&component) else {
        return Some(tag.clone());
    };
    let encoded = component_to_tag(&resolved);
    if encoded.to_string().len() > PAGE_LENGTH {
        return None;
    }
    Some(encoded)
}

fn resolve_page(
    page: &Tag,
    resolve: &impl Fn(&Component) -> Result<Component, Component>,
) -> Option<Tag> {
    match page {
        Tag::Compound(filterable) if filterable.contains_key(RAW) => {
            let mut out =
                Compound::new().with(RAW, resolve_component_tag(filterable.get(RAW)?, resolve)?);
            if let Some(filtered) = filterable.get(FILTERED) {
                out.insert(FILTERED, resolve_component_tag(filtered, resolve)?);
            }
            Some(Tag::Compound(out))
        }
        other => resolve_component_tag(other, resolve),
    }
}

fn resolve_book_content(
    content: &Compound,
    resolve: &impl Fn(&Component) -> Result<Component, Component>,
) -> Option<Compound> {
    let pages: Option<Vec<Tag>> = content
        .get_list(PAGES)
        .unwrap_or_default()
        .iter()
        .map(|page| resolve_page(page, resolve))
        .collect();
    let mut next = content.clone();
    next.insert(PAGES, Tag::List(pages?));
    next.insert(RESOLVED, Tag::Byte(1));
    Some(next)
}

pub(crate) fn resolve_written_book(
    stack: &mut ItemStack,
    resolve: &impl Fn(&Component) -> Result<Component, Component>,
) -> bool {
    let Some(content) = stack.components.get_compound(WRITTEN_BOOK_CONTENT) else {
        return false;
    };
    if content.get_bool(RESOLVED).unwrap_or(false) {
        return false;
    }
    let (next, changed) = match resolve_book_content(content, resolve) {
        Some(resolved) => (resolved, true),
        None => {
            let mut marked = content.clone();
            marked.insert(RESOLVED, Tag::Byte(1));
            (marked, false)
        }
    };
    stack
        .components
        .insert(WRITTEN_BOOK_CONTENT, Tag::Compound(next));
    changed
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn send_game_rule_values(&mut self, id: PlayerId) {
        if !self
            .players
            .get(&id)
            .is_some_and(|player| player.permission_level() >= GAMEMASTER)
        {
            return;
        }
        let values = RULE_NAMES
            .iter()
            .filter_map(|name| Some((format!("minecraft:{name}"), self.game_rule_text(name)?)))
            .collect();
        self.push(Audience::One(id), ClientEvent::GameRuleValues(values));
    }

    pub(crate) fn resolve_book_for(
        &mut self,
        id: PlayerId,
        stack: &mut ItemStack,
        lectern: Option<BlockPos>,
    ) -> bool {
        let previous = lectern.map(|pos| {
            let source = Source {
                executor: Some(Target::Player(id)),
                position: pos.center(),
                rotation: Rotation::default(),
                anchor: Anchor::Feet,
                dimension: None,
            };
            let cap = self.functions.runtime.permission_cap;
            self.functions.runtime.permission_cap =
                Some(cap.map_or(GAMEMASTER, |c| c.min(GAMEMASTER)));
            (self.command_source.replace(source), cap)
        });
        let server = &*self;
        let changed = resolve_written_book(stack, &|component: &Component| {
            text_resolve::resolve(
                server,
                CommandSender::Player(id),
                component,
                Some(Target::Player(id)),
            )
        });
        if let Some((source, cap)) = previous {
            self.command_source = source;
            self.functions.runtime.permission_cap = cap;
        }
        changed
    }

    pub(crate) fn use_written_book(&mut self, id: PlayerId, hand: Hand) -> bool {
        let Some(stack) = self
            .held(id, hand)
            .filter(|stack| stack.item.kind() == Some(ItemKind::WrittenBook))
        else {
            return false;
        };
        let mut resolved = stack.clone();
        let changed = self.resolve_book_for(id, &mut resolved, None);
        if resolved != stack {
            self.set_held(id, hand, Some(resolved));
        }
        if changed {
            self.sync_inventory(id);
        }
        self.push(Audience::One(id), ClientEvent::OpenBook(hand));
        true
    }

    pub(crate) fn play_entity_sound(
        &mut self,
        entity: EntityId,
        sound: &'static str,
        source: SoundSource,
        volume: f32,
        pitch: f32,
    ) {
        let Some(found) = self.entities.store.get(entity) else {
            return;
        };
        if found.base.is_silent() {
            return;
        }
        let position = found.base.position;
        let seed = self.rng.random::<i64>();
        self.push(
            Audience::Nearby {
                position,
                range: sound_range(volume),
                except: None,
            },
            ClientEvent::EntitySound {
                sound,
                source,
                entity,
                volume,
                pitch,
                seed,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use rspigot_domain::Rotation;
    use rspigot_domain::item::ItemStack;
    use rspigot_items::ItemKind;

    use super::*;
    use crate::commands::CommandContext;
    use crate::end_tests::{Tap, arrive};
    use crate::events::PlayerInput;

    fn rig(level: u8) -> (Server<Tap>, PlayerId, Tap) {
        let (mut server, id, link) = arrive();
        if let Some(player) = server.players.get_mut(&id) {
            player.operator = level > 0;
            player.op_level = level;
        }
        server.deliver();
        link.take();
        (server, id, link)
    }

    fn give_main_hand(server: &mut Server<Tap>, id: PlayerId, kind: ItemKind) {
        let slot = server.hand_slot_of(id, Hand::Main).expect("slot");
        let player = server.players.get_mut(&id).expect("player");
        player
            .inventory
            .set(slot, Some(ItemStack::new(kind.id(), NonZeroU8::MIN)));
    }

    fn use_main_hand(server: &mut Server<Tap>, id: PlayerId) {
        server.handle_input(
            id,
            PlayerInput::UseItem {
                hand: Hand::Main,
                sequence: 1,
                rotation: Rotation::new(0.0, 0.0),
            },
        );
        server.deliver();
    }

    fn written_book(pages: Vec<Tag>) -> ItemStack {
        let mut stack = ItemStack::new(ItemKind::WrittenBook.id(), NonZeroU8::MIN);
        stack.components.insert(
            WRITTEN_BOOK_CONTENT,
            Tag::Compound(
                Compound::new()
                    .with("title", "t")
                    .with("author", "a")
                    .with("pages", Tag::List(pages)),
            ),
        );
        stack
    }

    fn give_book(server: &mut Server<Tap>, id: PlayerId, book: ItemStack) {
        let slot = server.hand_slot_of(id, Hand::Main).expect("slot");
        let player = server.players.get_mut(&id).expect("player");
        player.inventory.set(slot, Some(book));
    }

    fn held_pages(server: &Server<Tap>, id: PlayerId) -> Vec<String> {
        let book = server.held(id, Hand::Main).expect("a book");
        book.components
            .get_compound(WRITTEN_BOOK_CONTENT)
            .and_then(|content| content.get_list(PAGES))
            .unwrap_or_default()
            .iter()
            .map(|page| {
                component_from_tag(page)
                    .map_or_else(String::new, |c| crate::console::console_text(&c))
            })
            .collect()
    }

    fn held_resolved(server: &Server<Tap>, id: PlayerId) -> bool {
        server
            .held(id, Hand::Main)
            .and_then(|book| {
                book.components
                    .get_compound(WRITTEN_BOOK_CONTENT)
                    .and_then(|content| content.get_bool(RESOLVED))
            })
            .unwrap_or(false)
    }

    fn name_of(server: &Server<Tap>, id: PlayerId) -> String {
        server
            .players
            .get(&id)
            .expect("player")
            .profile
            .name
            .clone()
    }

    fn run(server: &mut Server<Tap>, line: &str) {
        crate::commands::execute(server, CommandSender::Console, line);
    }

    #[test]
    fn a_selector_page_shows_the_resolved_name_when_the_book_opens() {
        let (mut server, id, link) = rig(0);
        let page = Tag::Compound(Compound::new().with("selector", "@s"));
        give_book(&mut server, id, written_book(vec![page]));
        use_main_hand(&mut server, id);
        assert_eq!(held_pages(&server, id), vec![name_of(&server, id)]);
        assert!(held_resolved(&server, id));
        assert!(link.take().contains(&ClientEvent::OpenBook(Hand::Main)));
    }

    #[test]
    fn a_score_page_shows_the_score_when_the_book_opens() {
        let (mut server, id, _) = rig(0);
        let name = name_of(&server, id);
        run(&mut server, "scoreboard objectives add pts dummy");
        run(&mut server, &format!("scoreboard players set {name} pts 7"));
        let score = Compound::new()
            .with("name", name.as_str())
            .with("objective", "pts");
        let page = Tag::Compound(Compound::new().with("score", Tag::Compound(score)));
        give_book(&mut server, id, written_book(vec![page]));
        use_main_hand(&mut server, id);
        assert_eq!(held_pages(&server, id), vec!["7".to_owned()]);
    }

    #[test]
    fn an_nbt_page_shows_the_data_when_the_book_opens() {
        let (mut server, id, _) = rig(0);
        let page = Tag::Compound(Compound::new().with("nbt", "Health").with("entity", "@s"));
        give_book(&mut server, id, written_book(vec![page]));
        use_main_hand(&mut server, id);
        let pages = held_pages(&server, id);
        assert_eq!(pages.len(), 1);
        assert!(!pages[0].is_empty(), "{pages:?}");
    }

    #[test]
    fn a_book_that_is_already_resolved_is_not_resolved_again() {
        let (mut server, id, _) = rig(0);
        let name = name_of(&server, id);
        run(&mut server, "scoreboard objectives add pts dummy");
        run(&mut server, &format!("scoreboard players set {name} pts 7"));
        let score = Compound::new()
            .with("name", name.as_str())
            .with("objective", "pts");
        let page = Tag::Compound(Compound::new().with("score", Tag::Compound(score)));
        give_book(&mut server, id, written_book(vec![page]));
        use_main_hand(&mut server, id);
        run(&mut server, &format!("scoreboard players set {name} pts 9"));
        use_main_hand(&mut server, id);
        assert_eq!(held_pages(&server, id), vec!["7".to_owned()]);
    }

    #[test]
    fn a_book_flagged_resolved_keeps_its_raw_pages() {
        let (mut server, id, _) = rig(0);
        let mut book = written_book(vec![Tag::Compound(Compound::new().with("selector", "@s"))]);
        if let Some(Tag::Compound(content)) = book.components.get_mut(WRITTEN_BOOK_CONTENT) {
            content.insert(RESOLVED, Tag::Byte(1));
        }
        give_book(&mut server, id, book);
        use_main_hand(&mut server, id);
        assert_eq!(held_pages(&server, id), vec!["@s".to_owned()]);
    }

    #[test]
    fn a_page_that_grows_too_large_leaves_the_book_raw_but_resolved() {
        let (mut server, id, link) = rig(0);
        let huge = Tag::String("x".repeat(PAGE_LENGTH + 1));
        let selector = Tag::Compound(Compound::new().with("selector", "@s"));
        give_book(&mut server, id, written_book(vec![selector, huge]));
        use_main_hand(&mut server, id);
        assert_eq!(held_pages(&server, id)[0], "@s");
        assert!(held_resolved(&server, id));
        assert!(link.take().contains(&ClientEvent::OpenBook(Hand::Main)));
    }

    #[test]
    fn filtered_pages_are_resolved_beside_the_raw_ones() {
        let (mut server, id, _) = rig(0);
        let page = Tag::Compound(
            Compound::new()
                .with("raw", Tag::Compound(Compound::new().with("selector", "@s")))
                .with(
                    "filtered",
                    Tag::Compound(Compound::new().with("selector", "@s")),
                ),
        );
        give_book(&mut server, id, written_book(vec![page]));
        use_main_hand(&mut server, id);
        let book = server.held(id, Hand::Main).expect("a book");
        let content = book
            .components
            .get_compound(WRITTEN_BOOK_CONTENT)
            .expect("content");
        let Some(Tag::Compound(page)) = content.get_list(PAGES).and_then(<[Tag]>::first) else {
            panic!("a page");
        };
        let name = name_of(&server, id);
        for key in [RAW, FILTERED] {
            let text = page
                .get(key)
                .and_then(component_from_tag)
                .map(|c| crate::console::console_text(&c));
            assert_eq!(text, Some(name.clone()));
        }
    }

    #[test]
    fn a_lectern_resolves_the_book_at_its_own_position_and_restores_the_source() {
        let (mut server, id, _) = rig(0);
        let page = Tag::Compound(Compound::new().with("selector", "@s"));
        let mut book = written_book(vec![page]);
        let changed = server.resolve_book_for(id, &mut book, Some(BlockPos::new(2, 64, 2)));
        assert!(changed);
        assert!(server.command_source.is_none());
        assert_eq!(server.functions.runtime.permission_cap, None);
    }

    #[test]
    fn using_a_written_book_opens_it() {
        let (mut server, id, link) = rig(0);
        give_main_hand(&mut server, id, ItemKind::WrittenBook);
        use_main_hand(&mut server, id);
        assert!(link.take().contains(&ClientEvent::OpenBook(Hand::Main)));
    }

    #[test]
    fn a_writable_book_sends_no_open_book_packet() {
        let (mut server, id, link) = rig(0);
        give_main_hand(&mut server, id, ItemKind::WritableBook);
        use_main_hand(&mut server, id);
        assert!(
            !link
                .take()
                .iter()
                .any(|event| matches!(event, ClientEvent::OpenBook(_)))
        );
    }

    #[test]
    fn an_operator_requesting_the_rule_values_gets_every_rule() {
        let (mut server, id, link) = rig(2);
        server.handle_input(id, PlayerInput::RequestGameRuleValues);
        server.deliver();
        let values = link
            .take()
            .into_iter()
            .find_map(|event| match event {
                ClientEvent::GameRuleValues(values) => Some(values),
                _ => None,
            })
            .expect("rule values");
        assert_eq!(values.len(), RULE_NAMES.len());
        assert!(values.contains(&("minecraft:keep_inventory".to_owned(), "false".to_owned())));
        assert!(values.contains(&("minecraft:random_tick_speed".to_owned(), "3".to_owned())));
    }

    #[test]
    fn a_player_without_permission_gets_no_rule_values() {
        let (mut server, id, link) = rig(0);
        server.handle_input(id, PlayerInput::RequestGameRuleValues);
        server.deliver();
        assert!(
            !link
                .take()
                .iter()
                .any(|event| matches!(event, ClientEvent::GameRuleValues(_)))
        );
    }

    #[test]
    fn an_entity_sound_names_the_entity_and_reaches_nearby_players() {
        let (mut server, id, link) = rig(4);
        crate::commands::execute(
            &mut server,
            crate::commands::CommandSender::Player(id),
            "summon minecraft:sheep ~ ~ ~",
        );
        server.deliver();
        link.take();
        let sheep = match server
            .select_entities(crate::commands::CommandSender::Player(id), "@e[type=sheep]")
            .expect("selector")[0]
        {
            crate::commands::Target::Entity(found) => found,
            crate::commands::Target::Player(_) => panic!("a sheep"),
        };
        server.play_entity_sound(
            sheep,
            "minecraft:entity.sheep.shear",
            SoundSource::Players,
            1.0,
            1.0,
        );
        server.deliver();
        assert!(link.take().iter().any(|event| matches!(
            event,
            ClientEvent::EntitySound { entity, sound: "minecraft:entity.sheep.shear", .. } if *entity == sheep
        )));
    }
}
