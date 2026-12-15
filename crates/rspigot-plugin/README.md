# rspigot-plugin

The SDK for plugins that run beside the server and talk to it over gRPC. `example/plugins/welcome` is a complete plugin that uses it.

The full guide, with the plugin port settings, events, handles, items, menus, permissions, commands and modules, is [GUIDE.md](GUIDE.md). Every event is listed in [EVENTS.md](EVENTS.md).

## The API in four rules

- **Domains.** A handle groups what it does in domains named by a noun: `player.inventory`, `player.title`, `player.message`, `player.connection`, `player.permissions`, `player.location`, `world.sound`, `entity.attributes`.
- **`nom.verbe`.** A call reads `domain.verb(..)`: `player.message.send("hi")`, `player.inventory.open(&menu)`, `player.connection.transfer(host, port)`.
- **`get_` reads.** Everything that asks the server for data is `get_` and is `async`: `server.get_state()`, `world.get_block(pos)`, `entity.get_state()`. A field or a plain getter reads what the handle already holds.
- **Actions return a result.** An action the server can refuse is `async` and returns `Result<_, Error>` (`create`, `delete`, `spawn`, `transfer`, `teleport_to_world`, `open`). A refusal arrives as `Error::Action` with an `ActionErrorKind`. Fire-and-forget actions (`message.send`, `attributes.set`) return nothing.

## Events

A handler is `async fn on_<event>(&self, event: &Event)`, or `&mut Event` to decide. The actor is read with `event.player()`: it is a `&Player` when the event always has one, and an `Option<&Player>` when the actor may be an entity (`EntityDamageByEntity`, `BlockCanBuild`). Every event is listed in [`EVENTS.md`](EVENTS.md).

## Commands

```rust
#[command("welcome", permission = "welcome.use")]
async fn welcome(&self, ctx: Context, #[suggest(Self::places)] place: String) {
    ctx.reply(place);
}
```

Arguments are typed (`Player`, `Material`, `String`, numbers, `bool`, `Option<T>`). `#[suggest(path)]` names an `async fn(&self, &Player, &str) -> Vec<String>` that completes the argument while the player types.

## Permissions

The server reads groups and rights from `permissions.yml` (an example is in `example/plugins/welcome/permissions.yml`). `player.permissions.has("welcome.hub")` reads them from the snapshot, without waiting. `-node` removes a right, `kit.*` grants everything below `kit`, and operators of level 4 have every right.

## Worlds and entities

`server.world.create(WorldOptions { .. })` makes a world (`Generator::Void`, `Flat`, `Vanilla`, `Datapack` or `Plugin`) and `world.delete(files)` removes it. `WorldOptions::persist: false` makes a world that reads its files but never writes any (no chunk, entity, point of interest or data file; `/save-all` skips it), and `WorldState::persist` reads the flag back. Its edits do not survive a chunk unload: the chunk comes back from the files on disk, or is generated again, since the world never writes. A created world survives a restart, so `create` answers `already exists` the second time: `server.world.by_id("rspigot:<name>")` returns the handle of an existing world without asking the server. `player.location.teleport_to_world(&world)` moves a player to its spawn. A plugin that builds its own terrain implements `ChunkGenerator` (one method, `generate(&self, world: &GeneratorWorld, x, z, data: &mut ChunkData)`, called from several threads at once) and starts with `run_generating(plugin, provide("islands", Islands).and("other", Other))` instead of `run`; names are 1 to 64 of a-z, 0-9, `_`, `-` and `.`, and one name belongs to one plugin at a time, so prefix it with the plugin name. `GeneratorWorld` gives the world name, seed, `Dimension`, `min_y` and `height`; `ChunkData` takes `set_block`, `set_state` (with properties), `fill(from, to, block)` (`to` excluded), `fill_state`, `set_biome` (the 4x4x4 cell holding the block), `fill_biome`, and reads back with `block` and `biome`, with `x` and `z` in 0..16 and `y` a world height; a coordinate outside the chunk is ignored. `fixed_spawn()` may return the spawn of every world the generator makes (read once, when the plugin connects). `WorldOptions { generator: Generator::Plugin("islands".to_owned()), .. }` makes a world that asks the plugin for every chunk not on disk, on a chunk worker thread, with a 10 s deadline; light and heightmaps are computed by the server. When the plugin does not answer in time, is gone, panics or sends a reply the server cannot read, the chunk is served empty, is never saved, an error is logged and the next load asks again; a world restored at start-up before its plugin connects behaves the same until it does. Not covered: the vanilla stages (`shouldGenerateNoise` and the other flags), `BiomeProvider`, `BlockPopulator`, `LimitedRegion`, structures, entities and block entities in generated chunks. `world.spawn_falling_block(BlockType::Stone, position, velocity)` throws a falling block that lands as that block through the server's falling-block physics, without hurting entities nor dropping an item. `entity.as_zombie()` (and the other typed views) is `Some` only for the matching type.

## NPCs

`world.npcs.create(NpcSpec::new("agent-7", "Scout", position).skin(NpcSkin::new(value, signature)))` makes a player-model NPC with no connection. The key is yours and unique per plugin: creating it again returns the same NPC, and `world.npcs.get("agent-7")` or `get_npcs()` finds it after a reconnect. The name is 1 to 16 letters, digits or underscores and is not shared with a player or another NPC. An NPC outlives its plugin's connection, dies with the server and is not saved, so create it again in `on_enable`. A plugin holds at most 256.

The skin is the `value` and `signature` of a Mojang `textures` property; the server never contacts Mojang. `npc.set_label("§aStep 2 of 5")` shows a line above its head and `clear_label()` removes it. The other orders are `teleport`, `set_skin`, `set_skin_layers`, `set_rotation`, `set_pose`, `set_equipment`, `swing_main_hand`, `swing_off_hand`, `walk_to(position)`, `walk_to_at(position, blocks_per_second)`, `stop_walking`, `hide_from(&player)`, `show_to(&player)`, `look_at`, `look_at_nearest(range)`, `stop_looking` and `remove`. Only the plugin that created an NPC can order it.

A right click reaches `on_player_interact_at_entity` (the client sends one per hand: keep `EquipmentSlot::Hand`) and a hit reaches `on_entity_damage_by_entity`, both with an `Entity` of type player whose `entity_id` is the NPC's. A hit changes nothing unless a plugin acts on it. `player.target_entity(range)` returns `Target::Npc` when the player looks at one. [`example/plugins/agent-npc`](../../example/plugins/agent-npc) is a complete example.

## Dialogs

`player.dialog.show(Dialog::new("Task").line("Describe it").input(DialogInput::new("task", "What")).button(DialogButton::new("Run", "agent:run")))` opens a native dialog (a `multi_action` dialog) on that player's screen; `player.dialog.clear()` closes it. A dialog needs at least one button; an input key is letters, digits and underscores and unique in the dialog; a button id is a `namespace:path`; `locked()` stops the player closing it with Escape. An order the server cannot apply is refused with a warning.

A button sends a custom click that reaches `on_player_custom_click` with the button id and a JSON payload holding the value of every input by key, for example `{"task":"fix the build"}`. The server cannot tell a dialog button from any other custom click, so check the id.

## Messages with hover and click

`player.message.send_rich(RichMessage::new().text("Task ").part(Part::new("[Cancel]").hover("Stops the task").click(Click::Custom("agent:cancel".into()))))` sends a chat message whose parts can show a tooltip and react to a click. `Click` is `RunCommand` (the player runs it, as if typed), `SuggestCommand` (fills the chat box), `OpenUrl` (`http` or `https` only), `CopyToClipboard` or `Custom`. A `Custom` click id is a `namespace:path` and reaches `on_player_custom_click` like a dialog button. Text uses `§` codes. A part holds at most 256 characters of click value and a message at most 64 parts; anything else is refused with a warning.

`npc.walk_to(position)` makes the NPC walk there along a path the server computes with the mob pathfinder (it avoids walls, steps up and down, does not swim or fly), at 4.3 blocks per second, or at the speed you give with `walk_to_at` (above 0, at most 20). It ends on the exact point when the path gets within a block and a half of it. An unreachable target, one outside the loaded chunks or a bad speed is refused with a warning. `get_state().walking` tells whether it is still on its way; `stop_walking`, `teleport` or a new `walk_to` ends or replaces the walk. While it walks it faces where it goes, and `look_at_nearest` waits. The NPC has no physics: it follows the path nodes in a line and is not pushed by anything.
