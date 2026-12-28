pub mod boss;
pub mod chat;
pub mod chunk;
pub mod combat;
pub mod commands;
pub mod effect;
pub mod entity;
pub mod gaps;
pub mod inventory;
pub mod l7;
pub mod map;
pub mod metadata;
pub mod player;
pub mod progress;
pub mod scoreboard;
pub mod serverbound;
pub mod slot;
pub mod types;
pub mod waypoint;
pub mod wire;
pub mod world;

pub use serverbound::ServerboundPlay;

pub mod clientbound {
    pub use super::boss::BossEvent;
    pub use super::chat::{
        ClearTitles, DeleteChat, DisguisedChat, PlayerChat, SetSubtitleText, SetTitleText,
        SetTitlesAnimation, SystemChat,
    };
    pub use super::chunk::{ForgetLevelChunk, LevelChunkWithLight, LightUpdate};
    pub use super::combat::{DamageEvent, EntityEvent, HurtAnimation, PlayerCombatKill};
    pub use super::commands::{CommandSuggestions, Commands};
    pub use super::effect::{RemoveMobEffect, UpdateMobEffect};
    pub use super::entity::{
        AddEntity, Animate, EntityPositionSync, MoveEntityPos, MoveEntityPosRot, MoveEntityRot,
        MoveVehicle, RemoveEntities, RotateHead, SetCamera, SetEntityLink, SetEntityMotion,
        SetEquipment, SetPassengers, SwingAnimation, TakeItemEntity, TeleportEntity,
        UpdateAttributes,
    };
    pub use super::gaps::{
        ChunkBiomeData, ChunksBiomes, LookAtEntity, OpenBook, PlayerCombatEnd, PlayerCombatEnter,
        PlayerLookAt, SetBorderCenter, SetBorderLerpSize, SetBorderSize, SetBorderWarningDelay,
        SetBorderWarningDistance, SoundEntity,
    };
    pub use super::inventory::{
        ContainerClose, ContainerSetContent, ContainerSetData, ContainerSetSlot, MerchantOffers,
        MountScreenOpen, OpenScreen, PlaceGhostRecipe, RecipeBookAdd, RecipeBookEntry,
        RecipeBookRemove, RecipeBookSettings, RecipeDisplay, RecipeDisplayEntry, SetCursorItem,
        SetPlayerInventory, TradeCost, TradeOffer, UpdateRecipes,
    };
    pub use super::l7::{MinecartStep, MoveMinecartAlongTrack, ProjectilePower, SpectatorAction};
    pub use super::map::{MapDecorationData, MapItemData, MapPatch};
    pub use super::metadata::SetEntityData;
    pub use super::player::{
        BundleDelimiter, ChangeDifficulty, Cooldown, Login, PlayerAbilities, PlayerInfoRemove,
        PlayerInfoUpdate, PlayerPosition, PlayerRotation, Respawn, ServerData,
        SetDefaultSpawnPosition, SetExperience, SetHealth, SetHeldSlot, StartConfiguration,
        TabList, TagQuery, TickingState, TickingStep, Transfer,
    };
    pub use super::progress::{
        AdvancementData, AdvancementDisplay, AwardStats, CriterionEntry, PositionedAdvancement,
        ProgressEntry, SelectAdvancementsTab, StatEntry, UpdateAdvancements,
    };
    pub use super::scoreboard::{
        ResetScore, SetDisplayObjective, SetObjective, SetPlayerTeam, SetScore,
    };
    pub use super::world::SectionBlockChange;
    pub use super::world::{
        BlockChangedAck, BlockDestruction, BlockEntityData, BlockEvent, BlockUpdate,
        ChunkBatchFinished, ChunkBatchStart, Explode, ExplosionParticle, GameEvent, GameRuleValues,
        InitializeBorder, LevelEvent, LevelParticles, OpenSignEditor, ParticleOptions,
        ParticleRandomization, SectionBlocksUpdate, SetChunkCacheCenter, SetChunkCacheRadius,
        SetSimulationDistance, SetTime, Sound, StopSound,
    };
}

#[cfg(test)]
mod tests {
    use super::clientbound::*;
    use crate::Packet;
    use crate::ids::play::clientbound as id;
    use crate::wire_id;

    #[test]
    fn clientbound_ids_match_packets_report() {
        let table = [
            (wire_id(<Login as Packet>::KIND), 50),
            (wire_id(<Respawn as Packet>::KIND), 84),
            (wire_id(<GameEvent as Packet>::KIND), 39),
            (wire_id(<PlayerPosition as Packet>::KIND), 73),
            (wire_id(<PlayerRotation as Packet>::KIND), 74),
            (wire_id(<SetChunkCacheCenter as Packet>::KIND), 96),
            (wire_id(<SetChunkCacheRadius as Packet>::KIND), 97),
            (wire_id(<SetSimulationDistance as Packet>::KIND), 113),
            (wire_id(<ChunkBatchStart as Packet>::KIND), 12),
            (wire_id(<ChunkBatchFinished as Packet>::KIND), 11),
            (wire_id(<LevelChunkWithLight as Packet>::KIND), 46),
            (wire_id(<ForgetLevelChunk as Packet>::KIND), 38),
            (wire_id(<LightUpdate as Packet>::KIND), 49),
            (wire_id(<SetDefaultSpawnPosition as Packet>::KIND), 99),
            (wire_id(<PlayerAbilities as Packet>::KIND), 65),
            (wire_id(<SetHeldSlot as Packet>::KIND), 107),
            (wire_id(<ChangeDifficulty as Packet>::KIND), 10),
            (wire_id(<SetTime as Packet>::KIND), 115),
            (wire_id(<SystemChat as Packet>::KIND), 124),
            (wire_id(<DisguisedChat as Packet>::KIND), 33),
            (wire_id(<PlayerChat as Packet>::KIND), 66),
            (wire_id(<DeleteChat as Packet>::KIND), 31),
            (wire_id(<PlayerInfoUpdate as Packet>::KIND), 71),
            (wire_id(<PlayerInfoRemove as Packet>::KIND), 70),
            (wire_id(<TabList as Packet>::KIND), 125),
            (wire_id(<SetTitleText as Packet>::KIND), 116),
            (wire_id(<SetSubtitleText as Packet>::KIND), 114),
            (wire_id(<SetTitlesAnimation as Packet>::KIND), 117),
            (wire_id(<ClearTitles as Packet>::KIND), 14),
            (wire_id(<AddEntity as Packet>::KIND), 1),
            (wire_id(<MoveEntityPos as Packet>::KIND), 54),
            (wire_id(<MoveEntityPosRot as Packet>::KIND), 55),
            (wire_id(<MoveEntityRot as Packet>::KIND), 57),
            (wire_id(<EntityPositionSync as Packet>::KIND), 35),
            (wire_id(<TeleportEntity as Packet>::KIND), 128),
            (wire_id(<RotateHead as Packet>::KIND), 85),
            (wire_id(<Animate as Packet>::KIND), 2),
            (wire_id(<SetEntityData as Packet>::KIND), 101),
            (wire_id(<SetEntityMotion as Packet>::KIND), 103),
            (wire_id(<SetEquipment as Packet>::KIND), 104),
            (wire_id(<RemoveEntities as Packet>::KIND), 78),
            (wire_id(<SetPassengers as Packet>::KIND), 109),
            (wire_id(<SetEntityLink as Packet>::KIND), 102),
            (wire_id(<BlockUpdate as Packet>::KIND), 8),
            (wire_id(<BlockEvent as Packet>::KIND), 7),
            (wire_id(<BlockChangedAck as Packet>::KIND), 4),
            (wire_id(<BlockDestruction as Packet>::KIND), 5),
            (wire_id(<SectionBlocksUpdate as Packet>::KIND), 86),
            (wire_id(<BlockEntityData as Packet>::KIND), 6),
            (wire_id(<OpenSignEditor as Packet>::KIND), 61),
            (wire_id(<ContainerSetContent as Packet>::KIND), 18),
            (wire_id(<ContainerSetData as Packet>::KIND), 19),
            (wire_id(<ContainerSetSlot as Packet>::KIND), 20),
            (wire_id(<SetCursorItem as Packet>::KIND), 98),
            (wire_id(<SetPlayerInventory as Packet>::KIND), 110),
            (wire_id(<Cooldown as Packet>::KIND), 22),
            (wire_id(<SetHealth as Packet>::KIND), 106),
            (wire_id(<SetExperience as Packet>::KIND), 105),
            (wire_id(<Commands as Packet>::KIND), 16),
            (wire_id(<CommandSuggestions as Packet>::KIND), 15),
            (wire_id(<TakeItemEntity as Packet>::KIND), 127),
            (wire_id(<StartConfiguration as Packet>::KIND), 120),
            (wire_id(<ServerData as Packet>::KIND), 88),
            (wire_id(<TickingState as Packet>::KIND), 130),
            (wire_id(<TickingStep as Packet>::KIND), 131),
            (wire_id(<InitializeBorder as Packet>::KIND), 44),
            (wire_id(<GameRuleValues as Packet>::KIND), 40),
            (wire_id(<Sound as Packet>::KIND), 119),
            (wire_id(<LevelEvent as Packet>::KIND), 47),
            (wire_id(<LevelParticles as Packet>::KIND), 48),
            (wire_id(<OpenScreen as Packet>::KIND), 60),
            (wire_id(<MountScreenOpen as Packet>::KIND), 42),
            (wire_id(<MerchantOffers as Packet>::KIND), 53),
            (wire_id(<ContainerClose as Packet>::KIND), 17),
            (wire_id(<UpdateAttributes as Packet>::KIND), 134),
            (wire_id(<UpdateRecipes as Packet>::KIND), 136),
            (wire_id(<RecipeBookSettings as Packet>::KIND), 77),
            (wire_id(<BundleDelimiter as Packet>::KIND), 0),
            (wire_id(<SwingAnimation as Packet>::KIND), 123),
            (wire_id(<DamageEvent as Packet>::KIND), 25),
            (wire_id(<EntityEvent as Packet>::KIND), 34),
            (wire_id(<HurtAnimation as Packet>::KIND), 43),
            (wire_id(<PlayerCombatKill as Packet>::KIND), 69),
            (wire_id(<PlayerCombatEnter as Packet>::KIND), 68),
            (wire_id(<PlayerCombatEnd as Packet>::KIND), 67),
            (wire_id(<SetBorderCenter as Packet>::KIND), 90),
            (wire_id(<SoundEntity as Packet>::KIND), 118),
            (wire_id(<ChunksBiomes as Packet>::KIND), 13),
            (wire_id(<BossEvent as Packet>::KIND), 9),
            (wire_id(<AwardStats as Packet>::KIND), 3),
            (wire_id(<UpdateAdvancements as Packet>::KIND), 133),
            (wire_id(<SelectAdvancementsTab as Packet>::KIND), 87),
            (wire_id(<RecipeBookAdd as Packet>::KIND), 75),
            (wire_id(<RecipeBookRemove as Packet>::KIND), 76),
            (wire_id(<PlaceGhostRecipe as Packet>::KIND), 64),
        ];
        for (actual, expected) in table {
            assert_eq!(actual, expected);
        }
        let mut ids: Vec<i32> = table.iter().map(|(actual, _)| *actual).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), table.len());
    }

    #[test]
    fn write_packet_prefixes_the_id() {
        let mut out = Vec::new();
        crate::write_packet(
            crate::Protocol::V26_3,
            &SetChunkCacheRadius { radius: 8 },
            &mut out,
        )
        .unwrap();
        assert_eq!(out, vec![wire_id(id::SET_CHUNK_CACHE_RADIUS) as u8, 8]);
    }
}
