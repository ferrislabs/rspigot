use crossbeam_channel::Sender;
use futures_channel::oneshot;
use rspigot_domain::effect::EffectInstance;
use rspigot_domain::entity::reward::EquipmentDrop;
use rspigot_domain::entity::{Entity, EntityBase};
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::{ClientSettings, GameMode, PlayerId};
use rspigot_domain::random::LegacyRandom;
use rspigot_domain::text::Component;
use rspigot_domain::{BlockPos, BlockStateId, ChunkPos, EntityId, Rotation, Vec3};

use crate::brewing::BrewingStep;
use crate::combat::{Strike, Victim};
use crate::commands::{CommandSender, Target};
use crate::enchanting::{EnchantStep, PrepareEnchantStep};
use crate::events::{Direction, Hand, InputState, PreLoginVerdict};
use crate::explosion::BlockInteraction;
use crate::health::DamageSource;
use crate::mending::MendStep;
use crate::plugins::EventKind;
use crate::plugins::broadcast::Recipient;
use crate::plugins::clicks::{CreativePacket, CreativeStep, DragStep, WindowClick, WindowPacket};
use crate::plugins::events::{CreatureSpawnReason, PlayerTeleportCause};
use crate::plugins::furnaces::{ExtractStep, FurnaceStep};
use crate::plugins::prepare::PrepareStep;
use crate::plugins::windows::{ButtonPacket, ClosePacket, OpenStep, PluginOpenStep};
use crate::status::StatusReply;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Held {
    pub(crate) position: Option<Vec3>,
    pub(crate) rotation: Option<Rotation>,
    pub(crate) on_ground: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MoveStep {
    pub(crate) player: PlayerId,
    pub(crate) from: Vec3,
    pub(crate) to: Vec3,
    pub(crate) rotation: Option<Rotation>,
    pub(crate) on_ground: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RotateStep {
    pub(crate) player: PlayerId,
    pub(crate) position: Option<Vec3>,
    pub(crate) from: Rotation,
    pub(crate) to: Rotation,
    pub(crate) on_ground: bool,
}

#[derive(Debug)]
pub(crate) struct LeaveStep {
    pub(crate) name: String,
    pub(crate) default: String,
    pub(crate) vanilla: bool,
}

#[derive(Debug)]
pub(crate) struct KickStep {
    pub(crate) player: PlayerId,
    pub(crate) reason: Component,
    pub(crate) text: String,
    pub(crate) leave: String,
}

#[derive(Debug)]
pub(crate) struct SettingsStep {
    pub(crate) kind: EventKind,
    pub(crate) player: PlayerId,
    pub(crate) settings: Option<ClientSettings>,
}

#[derive(Debug)]
pub(crate) struct ChatStep {
    pub(crate) player: PlayerId,
    pub(crate) message: String,
    pub(crate) signed: Option<Box<crate::events::SignedChat>>,
}

#[derive(Debug)]
pub(crate) struct TeleportStep {
    pub(crate) player: PlayerId,
    pub(crate) position: Vec3,
    pub(crate) rotation: Option<Rotation>,
    pub(crate) cause: PlayerTeleportCause,
    pub(crate) fallback: Option<MoveStep>,
    pub(crate) dimension: Option<crate::world_state::DimensionKey>,
    pub(crate) reply: Option<crate::plugins::Reply>,
}

#[derive(Debug)]
pub(crate) struct PortalStep {
    pub(crate) player: PlayerId,
    pub(crate) destination: crate::travel::Destination,
    pub(crate) nether: Option<crate::nether_portal::NetherExit>,
}

#[derive(Debug)]
pub(crate) struct EntityPortalStep {
    pub(crate) entity: EntityId,
    pub(crate) destination: crate::travel::Destination,
    pub(crate) nether: Option<crate::nether_portal::NetherExit>,
}

#[derive(Debug)]
pub(crate) struct VelocityStep {
    pub(crate) player: PlayerId,
    pub(crate) restore: Option<Vec3>,
}

#[derive(Debug)]
pub(crate) struct RespawnStep {
    pub(crate) player: PlayerId,
    pub(crate) credits: bool,
    pub(crate) spot: Option<crate::respawning::RespawnSpot>,
}

#[derive(Debug)]
pub(crate) struct DeathStep {
    pub(crate) player: PlayerId,
    pub(crate) message: Component,
    pub(crate) text: String,
    pub(crate) show: bool,
    pub(crate) keep: bool,
    pub(crate) inventory: Vec<(usize, ItemStack)>,
    pub(crate) experience: i32,
}

#[derive(Debug)]
pub(crate) struct InputStep {
    pub(crate) player: PlayerId,
    pub(crate) state: InputState,
}

#[derive(Debug)]
pub(crate) struct ToggleStep {
    pub(crate) player: PlayerId,
    pub(crate) value: bool,
}

#[derive(Debug)]
pub(crate) struct GameModeStep {
    pub(crate) player: PlayerId,
    pub(crate) mode: GameMode,
    pub(crate) replies: Vec<(CommandSender, Component)>,
}

#[derive(Debug)]
pub(crate) struct HeldStep {
    pub(crate) player: PlayerId,
    pub(crate) slot: u8,
    pub(crate) previous: Option<u8>,
}

#[derive(Debug)]
pub(crate) struct SwingStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
}

#[derive(Debug)]
pub(crate) struct SwapStep {
    pub(crate) player: PlayerId,
    pub(crate) selected: u8,
    pub(crate) main: Option<ItemStack>,
    pub(crate) off: Option<ItemStack>,
}

#[derive(Debug)]
pub(crate) struct UseOnStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) slot: usize,
    pub(crate) pos: BlockPos,
    pub(crate) face: Direction,
    pub(crate) cursor: Vec3,
    pub(crate) sequence: i32,
    pub(crate) stack: Option<ItemStack>,
    pub(crate) clicked: BlockStateId,
    pub(crate) game_mode: GameMode,
    pub(crate) block_denied: bool,
}

#[derive(Debug)]
pub(crate) struct ClickStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) pos: BlockPos,
    pub(crate) face: Direction,
    pub(crate) cursor: Vec3,
    pub(crate) sequence: i32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Aim {
    pub(crate) pos: BlockPos,
    pub(crate) face: Direction,
    pub(crate) clicked: Vec3,
}

#[derive(Debug)]
pub(crate) struct UseStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) sequence: i32,
    pub(crate) rotation: Rotation,
    pub(crate) aim: Option<Aim>,
}

#[derive(Debug)]
pub(crate) struct DigStep {
    pub(crate) player: PlayerId,
    pub(crate) pos: BlockPos,
    pub(crate) sequence: i32,
    pub(crate) clicked: BlockStateId,
    pub(crate) game_mode: GameMode,
}

#[derive(Debug)]
pub(crate) struct InteractStep {
    pub(crate) player: PlayerId,
    pub(crate) target: EntityId,
    pub(crate) hand: Hand,
    pub(crate) stack: Option<ItemStack>,
    pub(crate) location: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropSource {
    Selected { slot: usize },
    Creative,
    Released,
}

#[derive(Debug)]
pub(crate) struct Launch {
    pub(crate) position: Vec3,
    pub(crate) velocity: Vec3,
    pub(crate) yaw: f32,
}

#[derive(Debug)]
pub(crate) struct Announced {
    pub(crate) base: EntityBase,
    pub(crate) velocity: Vec3,
    pub(crate) yaw: f32,
}

#[derive(Debug)]
pub(crate) struct SelectedDrop {
    pub(crate) player: PlayerId,
    pub(crate) all: bool,
}

#[derive(Debug)]
pub(crate) struct DropStep {
    pub(crate) player: PlayerId,
    pub(crate) stack: ItemStack,
    pub(crate) source: DropSource,
    pub(crate) launch: Launch,
    pub(crate) thrower: bool,
    pub(crate) predicted: bool,
    pub(crate) entity: (EntityId, uuid::Uuid),
}

#[derive(Debug)]
pub(crate) struct WearRequest {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) slot: usize,
    pub(crate) amount: i32,
}

#[derive(Debug)]
pub(crate) struct WearStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) slot: usize,
    pub(crate) stack: ItemStack,
    pub(crate) damage: i32,
}

#[derive(Debug)]
pub(crate) struct BookStep {
    pub(crate) player: PlayerId,
    pub(crate) pos: BlockPos,
    pub(crate) window: i32,
    pub(crate) book: ItemStack,
}

#[derive(Debug)]
pub(crate) struct CooldownStep {
    pub(crate) player: PlayerId,
    pub(crate) value: i32,
}

#[derive(Debug)]
pub(crate) struct OrbStep {
    pub(crate) player: PlayerId,
    pub(crate) collector: EntityId,
    pub(crate) orb: EntityId,
    pub(crate) amount: i32,
}

#[derive(Debug)]
pub(crate) struct ArrowStep {
    pub(crate) player: PlayerId,
    pub(crate) collector: EntityId,
    pub(crate) arrow: EntityId,
}

#[derive(Debug)]
pub(crate) struct ShearStep {
    pub(crate) player: PlayerId,
    pub(crate) target: EntityId,
    pub(crate) hand: Hand,
    pub(crate) stack: ItemStack,
    pub(crate) parked: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MergeStep {
    pub(crate) from: EntityId,
    pub(crate) to: EntityId,
}

#[derive(Debug)]
pub(crate) struct HatchStep {
    pub(crate) player: Option<PlayerId>,
    pub(crate) position: Vec3,
    pub(crate) yaw: f32,
    pub(crate) hatching: bool,
    pub(crate) kind: rspigot_entities::EntityKind,
    pub(crate) count: i8,
    pub(crate) variant: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BottleStep {
    pub(crate) position: Vec3,
    pub(crate) experience: i32,
}

#[derive(Debug)]
pub(crate) struct LingerStep {
    pub(crate) potion: EntityId,
    pub(crate) cloud: Option<Entity>,
    pub(crate) hit: SplashHit,
    pub(crate) pos: BlockPos,
    pub(crate) color: i32,
    pub(crate) instant: bool,
    pub(crate) silent: bool,
}

#[derive(Debug)]
pub(crate) struct HarvestStep {
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
    pub(crate) drops: Vec<ItemStack>,
    pub(crate) glow: bool,
}

#[derive(Debug)]
pub(crate) struct ResurrectStep {
    pub(crate) holder: Holder,
    pub(crate) hand: Option<Hand>,
    pub(crate) totem: Option<ItemStack>,
    pub(crate) source: crate::health::DamageSource,
    pub(crate) full: bool,
}

#[derive(Debug)]
pub(crate) struct LeashStep {
    pub(crate) player: PlayerId,
    pub(crate) target: EntityId,
    pub(crate) hand: Hand,
    pub(crate) stack: Option<ItemStack>,
    pub(crate) parked: bool,
}

#[derive(Debug)]
pub(crate) struct BucketEntityStep {
    pub(crate) player: PlayerId,
    pub(crate) target: EntityId,
    pub(crate) hand: Hand,
    pub(crate) stack: ItemStack,
    pub(crate) bucket: ItemStack,
    pub(crate) parked: bool,
}

#[derive(Debug)]
pub(crate) struct BucketEmptyStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) stack: ItemStack,
    pub(crate) kind: rspigot_entities::EntityKind,
    pub(crate) block: BlockPos,
    pub(crate) placement: crate::bucket::Placement,
}

#[derive(Debug)]
pub(crate) struct CauldronStep {
    pub(crate) pos: BlockPos,
    pub(crate) expected: BlockStateId,
    pub(crate) state: BlockStateId,
    pub(crate) reason: crate::plugins::events::CauldronLevelChangeReason,
    pub(crate) entity: Option<EntityId>,
    pub(crate) extinguish: bool,
    pub(crate) by: Option<crate::cauldron::Handled>,
}

#[derive(Debug)]
pub(crate) struct SpongeStep {
    pub(crate) pos: BlockPos,
    pub(crate) expected: BlockStateId,
    pub(crate) changes: Vec<crate::sponge::Absorbed>,
}

#[derive(Debug)]
pub(crate) struct BucketFillStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) stack: ItemStack,
    pub(crate) pos: BlockPos,
    pub(crate) before: BlockStateId,
    pub(crate) after: BlockStateId,
    pub(crate) filled: ItemStack,
    pub(crate) sound: &'static str,
}

#[derive(Debug)]
pub(crate) struct LiquidEmptyStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) stack: ItemStack,
    pub(crate) lava: bool,
    pub(crate) block: BlockPos,
    pub(crate) placement: crate::bucket::Placement,
}

#[derive(Debug)]
pub(crate) struct DamageStep {
    pub(crate) player: PlayerId,
    pub(crate) pos: BlockPos,
    pub(crate) sequence: i32,
    pub(crate) state: BlockStateId,
    pub(crate) held: Option<ItemStack>,
    pub(crate) insta: bool,
}

#[derive(Debug)]
pub(crate) struct BreakStep {
    pub(crate) player: PlayerId,
    pub(crate) pos: BlockPos,
    pub(crate) sequence: i32,
    pub(crate) state: BlockStateId,
    pub(crate) game_mode: GameMode,
    pub(crate) held: Option<ItemStack>,
    pub(crate) refused: bool,
    pub(crate) exp: i32,
}

#[derive(Debug)]
pub(crate) struct FinishStep {
    pub(crate) player: PlayerId,
    pub(crate) pos: BlockPos,
    pub(crate) sequence: i32,
}

#[derive(Debug)]
pub(crate) struct AbortStep {
    pub(crate) player: PlayerId,
    pub(crate) pos: BlockPos,
    pub(crate) sequence: i32,
}

#[derive(Debug)]
pub(crate) struct DropItemsStep {
    pub(crate) pos: BlockPos,
    pub(crate) drops: Vec<(Announced, ItemStack)>,
    pub(crate) exp: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) pos: BlockPos,
    pub(crate) old: BlockStateId,
    pub(crate) new: BlockStateId,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolEffects {
    pub(crate) sound: &'static str,
    pub(crate) particle: Option<i32>,
    pub(crate) damage: i32,
    pub(crate) face: Direction,
}

#[derive(Debug)]
pub(crate) struct UseItem {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) slot: usize,
    pub(crate) stack: ItemStack,
    pub(crate) against: BlockPos,
    pub(crate) sequence: i32,
    pub(crate) game_mode: GameMode,
}

#[derive(Debug)]
pub(crate) struct BuildStep {
    pub(crate) using: UseItem,
    pub(crate) target: BlockPos,
    pub(crate) old: BlockStateId,
    pub(crate) state: BlockStateId,
    pub(crate) linked: Option<(BlockPos, BlockStateId)>,
    pub(crate) buildable: bool,
}

#[derive(Debug)]
pub(crate) struct PlaceStep {
    pub(crate) using: UseItem,
    pub(crate) changes: Vec<Change>,
    pub(crate) build: bool,
    pub(crate) tool: Option<ToolEffects>,
    pub(crate) loot: Vec<ItemStack>,
    pub(crate) forced: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PhysicsStep {
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
}

#[derive(Debug)]
pub(crate) struct CookStep {
    pub(crate) pos: BlockPos,
    pub(crate) slot: usize,
    pub(crate) source: ItemStack,
    pub(crate) result: ItemStack,
}

#[derive(Debug)]
pub(crate) struct CampfireStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) slot: usize,
    pub(crate) pos: BlockPos,
    pub(crate) sequence: i32,
    pub(crate) held: ItemStack,
    pub(crate) game_mode: GameMode,
    pub(crate) cooking_slot: usize,
    pub(crate) total: i32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ExpStep {
    pub(crate) pos: BlockPos,
    pub(crate) amount: i32,
    pub(crate) at: Vec3,
}

#[derive(Debug)]
pub(crate) struct ExplodeStep {
    pub(crate) center: Vec3,
    pub(crate) radius: f32,
    pub(crate) interaction: BlockInteraction,
    pub(crate) source: Option<EntityId>,
    pub(crate) blocks: Vec<BlockPos>,
    pub(crate) knocked: Vec<(PlayerId, Vec3)>,
    pub(crate) explosion_yield: f32,
    pub(crate) fire: bool,
    pub(crate) discard: Option<EntityId>,
}

#[derive(Debug)]
pub(crate) struct BreedStep {
    pub(crate) parent: EntityId,
    pub(crate) partner: EntityId,
    pub(crate) child: Entity,
    pub(crate) experience: i32,
    pub(crate) position: Vec3,
}

#[derive(Debug)]
pub(crate) struct LoveStep {
    pub(crate) target: EntityId,
    pub(crate) cause: Option<uuid::Uuid>,
    pub(crate) item: Option<ItemStack>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ReputationStep {
    pub(crate) villager: EntityId,
    pub(crate) target: uuid::Uuid,
    pub(crate) kind: rspigot_domain::entity::gossip::GossipType,
    pub(crate) value: i32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CareerStep {
    pub(crate) villager: EntityId,
    pub(crate) profession: rspigot_domain::entity::species::villager::Profession,
}

#[derive(Debug)]
pub(crate) struct ConsumeStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) stack: ItemStack,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AirStep {
    pub(crate) entity: EntityId,
    pub(crate) amount: i32,
    pub(crate) drown: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ArrowCountStep {
    pub(crate) target: EntityId,
    pub(crate) delta: i32,
}

#[derive(Debug, Clone)]
pub(crate) enum PlatformTraveler {
    Player(PlayerId, crate::world_state::DimensionKey),
    Entity(EntityId),
    Ignition(crate::world_state::DimensionKey),
}

#[derive(Debug, Clone)]
pub(crate) struct PlatformStep {
    pub(crate) traveler: PlatformTraveler,
    pub(crate) destination: crate::travel::Destination,
    pub(crate) placed: Vec<(BlockPos, BlockStateId)>,
    pub(crate) reason: crate::plugins::events::PortalCreateReason,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PigAngerStep {
    pub(crate) mob: EntityId,
    pub(crate) anger: i32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RideStep {
    pub(crate) rider: EntityId,
    pub(crate) vehicle: EntityId,
    pub(crate) force: bool,
    pub(crate) notify: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ShiverStep {
    pub(crate) strider: EntityId,
    pub(crate) shivering: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SpellStep {
    pub(crate) caster: EntityId,
    pub(crate) spell: rspigot_domain::entity::species::spellcaster::IllagerSpell,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TameStep {
    pub(crate) target: EntityId,
    pub(crate) owner: PlayerId,
}

#[derive(Debug)]
pub(crate) struct DyeStep {
    pub(crate) player: PlayerId,
    pub(crate) target: EntityId,
    pub(crate) hand: Hand,
    pub(crate) color: u8,
    pub(crate) stack: ItemStack,
    pub(crate) parked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seeker {
    Mob,
    Tempt,
    Orb,
    WitherHead(u8),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AimStep {
    pub(crate) mob: EntityId,
    pub(crate) from: Option<EntityId>,
    pub(crate) to: Option<EntityId>,
    pub(crate) seeker: Seeker,
    pub(crate) deferred: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shooter {
    Player(PlayerId),
    Mob(EntityId),
    Crossbow {
        mob: EntityId,
        hand: Hand,
        wear: i32,
    },
}

#[derive(Debug)]
pub(crate) struct Draw {
    pub(crate) weapon: Option<ItemStack>,
    pub(crate) ammo: Option<ItemStack>,
    pub(crate) hand: Hand,
    pub(crate) force: f32,
}

#[derive(Debug)]
pub(crate) struct ShotStep {
    pub(crate) shooter: Shooter,
    pub(crate) force: f32,
    pub(crate) arrow: Entity,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PrimeStep {
    pub(crate) source: EntityId,
    pub(crate) radius: f32,
    pub(crate) fire: bool,
    pub(crate) kind: PrimeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrimeKind {
    Creeper,
    Projectile,
    WitherSpawn,
    Tnt,
}

#[derive(Debug)]
pub(crate) struct DragonPhaseStep {
    pub(crate) dragon: EntityId,
    pub(crate) change: rspigot_domain::dragon::phase::PhaseChange,
    pub(crate) rest: std::collections::VecDeque<rspigot_domain::dragon::phase::PhaseChange>,
}

#[derive(Debug)]
pub(crate) struct CloudApplyStep {
    pub(crate) cloud: EntityId,
    pub(crate) affected: Vec<EntityId>,
    pub(crate) effects: Vec<EffectInstance>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct KindleStep {
    pub(crate) crystal: EntityId,
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
}

#[derive(Debug)]
pub(crate) struct CrystalBlastStep {
    pub(crate) crystal: EntityId,
    pub(crate) source: DamageSource,
    pub(crate) facts: crate::dragon::CrystalFacts,
    pub(crate) radius: f32,
}

#[derive(Debug)]
pub(crate) struct CrystalPlaceStep {
    pub(crate) player: PlayerId,
    pub(crate) slot: usize,
    pub(crate) pos: BlockPos,
    pub(crate) entity: Entity,
}

#[derive(Debug)]
pub(crate) struct HangingPlaceStep {
    pub(crate) player: PlayerId,
    pub(crate) slot: usize,
    pub(crate) entity: Entity,
}

#[derive(Debug)]
pub(crate) struct StandPlaceStep {
    pub(crate) player: PlayerId,
    pub(crate) slot: usize,
    pub(crate) entity: Entity,
}

#[derive(Debug)]
pub(crate) struct StandSwapStep {
    pub(crate) player: PlayerId,
    pub(crate) target: EntityId,
    pub(crate) hand: Hand,
    pub(crate) slot: rspigot_items::EquipmentSlot,
}

#[derive(Debug)]
pub(crate) struct VehiclePlaceStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) entity: Entity,
}

#[derive(Debug)]
pub(crate) struct VehicleHurtStep {
    pub(crate) vehicle: EntityId,
    pub(crate) source: DamageSource,
    pub(crate) amount: f32,
    pub(crate) then: AfterHurt,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct VehicleDestroyStep {
    pub(crate) vehicle: EntityId,
    pub(crate) attacker: Option<EntityId>,
    pub(crate) creative: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct VehiclePushStep {
    pub(crate) vehicle: EntityId,
    pub(crate) other: EntityId,
    pub(crate) ride: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Breaking {
    Survival,
    Hurt {
        remover: Option<EntityId>,
        player: Option<PlayerId>,
    },
}

#[derive(Debug)]
pub(crate) struct HangingBreakStep {
    pub(crate) id: EntityId,
    pub(crate) breaking: Breaking,
    pub(crate) by_entity: bool,
}

#[derive(Debug)]
pub(crate) struct DragonWallStep {
    pub(crate) dragon: EntityId,
    pub(crate) blocks: Vec<BlockPos>,
    pub(crate) sound_at: BlockPos,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ShulkerHop {
    pub(crate) face: rspigot_blocks::Face,
    pub(crate) breed: Option<(Vec3, rspigot_domain::entity::Aabb)>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RelocateStep {
    pub(crate) entity: EntityId,
    pub(crate) to: Vec3,
    pub(crate) command: bool,
    pub(crate) from: Option<Vec3>,
    pub(crate) shulker: Option<ShulkerHop>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct TimeStep {
    pub(crate) skipped: i64,
    pub(crate) applied: bool,
    pub(crate) wake: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Sky {
    pub(crate) raining: bool,
    pub(crate) thundering: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct WeatherStep {
    pub(crate) rain: Option<bool>,
    pub(crate) thunder: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Follow {
    Nothing,
    Infection { at: Option<BlockPos> },
    Cure { starter: Option<uuid::Uuid> },
    Metamorphosis,
    Shear,
    Zap { bolt: EntityId },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SplitStep {
    pub(crate) id: EntityId,
    pub(crate) count: i32,
}

#[derive(Debug)]
pub(crate) struct ScatterStep {
    pub(crate) id: EntityId,
    pub(crate) children: Vec<Entity>,
}

#[derive(Debug)]
pub(crate) struct TransformStep {
    pub(crate) old: EntityId,
    pub(crate) converted: Entity,
    pub(crate) birth: Birth,
}

#[derive(Debug)]
pub(crate) enum Spawned {
    Nothing,
    Summoned {
        sender: CommandSender,
        name: Component,
    },
    Hatched {
        player: PlayerId,
        slot: usize,
        item: ItemStack,
    },
    Thrown {
        player: PlayerId,
        hand: Hand,
        stack: ItemStack,
    },
    Placed {
        player: PlayerId,
        hand: Hand,
    },
    Hook {
        player: PlayerId,
    },
    Trident {
        player: PlayerId,
        hand: Hand,
        stack: ItemStack,
    },
    Converted {
        old: EntityId,
        event: Option<i32>,
        follow: Follow,
    },
    Answered {
        connection: u64,
        request: u64,
    },
    Poof,
    Mounted {
        rider: EntityId,
    },
    MountedWith {
        rider: EntityId,
        then: Box<Carried>,
    },
    Rides {
        vehicle: EntityId,
    },
    Carries(Box<Carried>),
    Pattern(Vec<(BlockPos, BlockStateId)>),
    Hive(Box<HiveRelease>),
    Spawner(SpawnerRound),
    TrialSpawner(BlockPos),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SpawnerRound {
    pub(crate) pos: BlockPos,
    pub(crate) left: i32,
    pub(crate) spawned: bool,
}

#[derive(Debug)]
pub(crate) struct SpawnerStep {
    pub(crate) round: SpawnerRound,
    pub(crate) entity: Entity,
}

#[derive(Debug)]
pub(crate) struct HiveRelease {
    pub(crate) pos: BlockPos,
    pub(crate) occupant: rspigot_domain::beehive::Occupant,
    pub(crate) status: rspigot_domain::beehive::ReleaseStatus,
    pub(crate) angered_by: Option<PlayerId>,
}

#[derive(Debug)]
pub(crate) struct Carried {
    pub(crate) rider: Entity,
    pub(crate) reason: CreatureSpawnReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GlideStep {
    pub(crate) player: PlayerId,
    pub(crate) gliding: bool,
}

#[derive(Debug)]
pub(crate) struct CastStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) hook: Entity,
}

#[derive(Debug)]
pub(crate) enum ReelStage {
    Fish {
        item: Box<Entity>,
        exp: i32,
        rest: Vec<ItemStack>,
    },
    Entity {
        caught: EntityId,
    },
    Ground,
    Reel,
}

#[derive(Debug)]
pub(crate) struct ReelStep {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
    pub(crate) hook: EntityId,
    pub(crate) stage: ReelStage,
}

#[derive(Debug)]
pub(crate) struct Birth {
    pub(crate) reason: CreatureSpawnReason,
    pub(crate) random: Option<LegacyRandom>,
    pub(crate) cause: Option<PlayerId>,
    pub(crate) then: Spawned,
}

impl Birth {
    pub(crate) const fn of(reason: CreatureSpawnReason) -> Self {
        Self {
            reason,
            random: None,
            cause: None,
            then: Spawned::Nothing,
        }
    }

    pub(crate) fn with_random(self, random: LegacyRandom) -> Self {
        Self {
            random: Some(random),
            ..self
        }
    }

    pub(crate) fn by(self, cause: PlayerId) -> Self {
        Self {
            cause: Some(cause),
            ..self
        }
    }

    pub(crate) fn then(self, then: Spawned) -> Self {
        Self { then, ..self }
    }
}

#[derive(Debug)]
pub(crate) struct SpawnStep {
    pub(crate) kind: EventKind,
    pub(crate) entity: Entity,
    pub(crate) loaded: bool,
    pub(crate) birth: Birth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Struck {
    Player(PlayerId),
    Mob(EntityId),
    Item(EntityId),
    Projectile(EntityId),
    Crystal(EntityId),
    Hanging(EntityId),
    Stand(EntityId),
    Npc(EntityId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Hurt,
    Missed,
    Cancelled,
}

impl Outcome {
    pub(crate) const fn hurt(self) -> bool {
        matches!(self, Self::Hurt)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AttackFollow {
    pub(crate) attacker: PlayerId,
    pub(crate) attacker_entity: EntityId,
    pub(crate) victim: Victim,
    pub(crate) strike: Strike,
    pub(crate) full: bool,
    pub(crate) knockback: f32,
    pub(crate) yaw: f32,
    pub(crate) sweep: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SweepFollow {
    pub(crate) attacker: PlayerId,
    pub(crate) target: Target,
    pub(crate) direction: (f64, f64),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MobAttackFollow {
    pub(crate) attacker: EntityId,
    pub(crate) target: Target,
    pub(crate) knockback: f32,
    pub(crate) yaw: f32,
    pub(crate) golem: bool,
    pub(crate) hoglin: bool,
    pub(crate) bee: bool,
    pub(crate) puffer: Option<i32>,
    pub(crate) cube: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RamFollow {
    pub(crate) goat: EntityId,
    pub(crate) target: Target,
    pub(crate) strength: f64,
    pub(crate) direction: (f64, f64),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ArrowFollow {
    pub(crate) arrow: EntityId,
    pub(crate) target: EntityId,
    pub(crate) owner: Option<EntityId>,
    pub(crate) saved_fire: i32,
    pub(crate) sound_pitch: f32,
    pub(crate) punch: f32,
    pub(crate) heading: Vec3,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ThrownFollow {
    pub(crate) projectile: EntityId,
    pub(crate) target: Option<EntityId>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BulletFollow {
    pub(crate) projectile: EntityId,
    pub(crate) target: EntityId,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct HurtingFollow {
    pub(crate) projectile: EntityId,
    pub(crate) target: EntityId,
    pub(crate) owner: Option<EntityId>,
    pub(crate) saved_fire: i32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EmpowerStep {
    pub(crate) creeper: EntityId,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScorchStep {
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct IgniteStep {
    pub(crate) projectile: EntityId,
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BurnFollow {
    pub(crate) position: Vec3,
    pub(crate) player: bool,
    pub(crate) entity: EntityId,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BlastFollow {
    pub(crate) target: EntityId,
    pub(crate) player: Option<PlayerId>,
    pub(crate) knockback: Vec3,
    pub(crate) source: Option<EntityId>,
}

#[derive(Debug)]
pub(crate) enum AfterHurt {
    Nothing,
    Attack(Box<AttackFollow>),
    Sweep(SweepFollow),
    MobAttack(MobAttackFollow),
    Ram(RamFollow),
    Arrow(ArrowFollow),
    Thrown(ThrownFollow),
    Hurting(HurtingFollow),
    Bullet(BulletFollow),
    Burn(BurnFollow),
    Blast(BlastFollow),
}

#[derive(Debug)]
pub(crate) struct HurtStep {
    pub(crate) kind: EventKind,
    pub(crate) victim: Struck,
    pub(crate) source: DamageSource,
    pub(crate) amount: f32,
    pub(crate) then: AfterHurt,
}

impl HurtStep {
    fn repeats(&self) -> bool {
        matches!(
            self.source.kind,
            rspigot_domain::damage::DamageType::Lava
                | rspigot_domain::damage::DamageType::OutOfWorld
                | rspigot_domain::damage::DamageType::InFire
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RegainStep {
    pub(crate) player: PlayerId,
    pub(crate) amount: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MobRegainStep {
    pub(crate) target: EntityId,
    pub(crate) amount: f32,
    pub(crate) repair: Option<GolemRepair>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct GolemRepair {
    pub(crate) player: PlayerId,
    pub(crate) hand: Hand,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ExhaustStep {
    pub(crate) player: PlayerId,
    pub(crate) amount: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FoodApply {
    Set,
    Eat { old: i32, modifier: f32 },
    Add { old: i32, saturation: f32 },
}

#[derive(Debug, Clone)]
pub(crate) struct FoodStep {
    pub(crate) player: PlayerId,
    pub(crate) level: i32,
    pub(crate) apply: FoodApply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Holder {
    Player(PlayerId),
    Mob(EntityId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Potion {
    Add(EffectInstance),
    Remove(EffectInstance),
    Clear(EffectInstance),
    Expire(EffectInstance),
}

#[derive(Debug)]
pub(crate) struct Landing {
    pub(crate) falling: EntityId,
    pub(crate) pos: BlockPos,
    pub(crate) original: BlockStateId,
    pub(crate) replaced: BlockStateId,
    pub(crate) state: BlockStateId,
    pub(crate) drop_item: bool,
}

#[derive(Debug)]
pub(crate) enum Grief {
    Fall {
        pos: BlockPos,
        state: BlockStateId,
        entity: Box<Entity>,
    },
    Land(Box<Landing>),
    RavagerCrop {
        ravager: EntityId,
        pos: BlockPos,
    },
    Trample {
        mob: EntityId,
        pos: BlockPos,
    },
    Graze {
        sheep: EntityId,
        pos: BlockPos,
        below: bool,
    },
    Raid {
        rabbit: EntityId,
        pos: BlockPos,
    },
    Vines {
        player: PlayerId,
        pos: BlockPos,
    },
    Berries {
        fox: EntityId,
        pos: BlockPos,
        glow: bool,
    },
    Merge {
        silverfish: EntityId,
        pos: BlockPos,
    },
    WakeFriends {
        silverfish: EntityId,
        origin: BlockPos,
        next: u32,
        pos: BlockPos,
    },
    EndermanTake {
        enderman: EntityId,
        pos: BlockPos,
        carried: BlockStateId,
    },
    EndermanPlace {
        enderman: EntityId,
        pos: BlockPos,
        state: BlockStateId,
    },
    Douse {
        potion: EntityId,
        pos: BlockPos,
        to: BlockStateId,
    },
    Compost(Box<crate::compost::CompostRun>),
    Statue {
        golem: EntityId,
        pos: BlockPos,
        state: BlockStateId,
    },
    RavagerBreak {
        ravager: EntityId,
        pos: BlockPos,
    },
    WitherBreak {
        wither: EntityId,
        pos: BlockPos,
    },
    BeeGrow {
        bee: EntityId,
        pos: BlockPos,
        to: BlockStateId,
    },
    TurtleEgg {
        turtle: EntityId,
        at: BlockPos,
        pos: BlockPos,
        state: BlockStateId,
    },
    Frogspawn {
        frog: EntityId,
        pos: BlockPos,
        state: BlockStateId,
    },
    Trampled {
        pos: BlockPos,
    },
    Lit {
        pos: BlockPos,
    },
    Shot {
        projectile: EntityId,
        pos: BlockPos,
        pot: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Physical {
    Farmland,
    Egg,
    Ore,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PhysicalStep {
    pub(crate) player: PlayerId,
    pub(crate) pos: BlockPos,
    pub(crate) then: Physical,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FrostStep {
    pub(crate) entity: EntityId,
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
    pub(crate) game_event: Option<rspigot_domain::game_event::GameEvent>,
    pub(crate) melts: bool,
}

#[derive(Debug)]
pub(crate) struct MilkStep {
    pub(crate) player: PlayerId,
    pub(crate) target: EntityId,
    pub(crate) hand: Hand,
    pub(crate) stack: ItemStack,
    pub(crate) sound: &'static str,
    pub(crate) milk: ItemStack,
    pub(crate) parked: bool,
}

#[derive(Debug)]
pub(crate) struct VillagerBreedStep {
    pub(crate) parent: EntityId,
    pub(crate) partner: EntityId,
    pub(crate) child: Entity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SplashHit {
    Block {
        pos: BlockPos,
        face: rspigot_blocks::Face,
    },
    Entity(EntityId),
}

#[derive(Debug)]
pub(crate) struct SplashStep {
    pub(crate) potion: EntityId,
    pub(crate) owner: Option<EntityId>,
    pub(crate) hit: SplashHit,
    pub(crate) effects: Vec<EffectInstance>,
    pub(crate) scale: f32,
    pub(crate) affected: Vec<(EntityId, f64)>,
    pub(crate) color: i32,
    pub(crate) instant: bool,
    pub(crate) silent: bool,
    pub(crate) pos: BlockPos,
}

#[derive(Debug)]
pub(crate) struct GatherStep {
    pub(crate) fox: EntityId,
    pub(crate) item: EntityId,
    pub(crate) stack: ItemStack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Nature {
    Fade,
    Burn,
    Ignite,
    Spread,
    Form,
    Moisture,
    Leaves,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Aftermath {
    Nothing,
    Fizz,
    Hatch,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct NatureStep {
    pub(crate) nature: Nature,
    pub(crate) pos: BlockPos,
    pub(crate) expected: BlockStateId,
    pub(crate) state: BlockStateId,
    pub(crate) source: BlockPos,
    pub(crate) drops: bool,
    pub(crate) after: Aftermath,
}

#[derive(Debug, Clone)]
pub(crate) struct GrowStep {
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
    pub(crate) fertilizer: Option<PlayerId>,
    pub(crate) companions: Vec<(BlockPos, BlockStateId)>,
    pub(crate) level_event: Option<i32>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SpreadEffects {
    pub(crate) sound: Option<&'static str>,
    pub(crate) level_event: Option<i32>,
    pub(crate) block_entity: Option<&'static str>,
    pub(crate) shapes: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct SpreadStep {
    pub(crate) pos: BlockPos,
    pub(crate) expected: BlockStateId,
    pub(crate) state: BlockStateId,
    pub(crate) companions: Vec<(BlockPos, BlockStateId)>,
    pub(crate) effects: SpreadEffects,
}

#[derive(Debug)]
pub(crate) struct StructureStep {
    pub(crate) player: Option<PlayerId>,
    pub(crate) origin: BlockPos,
    pub(crate) blocks: Vec<(BlockPos, BlockStateId)>,
}

#[derive(Debug)]
pub(crate) struct FertilizeStep {
    pub(crate) blocks: Vec<(BlockPos, BlockStateId)>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FormStep {
    pub(crate) entity: EntityId,
    pub(crate) pos: BlockPos,
    pub(crate) state: BlockStateId,
}

#[derive(Debug)]
pub(crate) struct ChangeStep {
    pub(crate) change: Grief,
}

#[derive(Debug)]
pub(crate) struct PickupStep {
    pub(crate) player: PlayerId,
    pub(crate) collector: EntityId,
    pub(crate) item: EntityId,
    pub(crate) stack: ItemStack,
}

#[derive(Debug)]
pub(crate) struct MobPickupStep {
    pub(crate) collector: EntityId,
    pub(crate) item: EntityId,
    pub(crate) stack: ItemStack,
}

#[derive(Debug)]
pub(crate) struct PiglinPickupStep {
    pub(crate) collector: EntityId,
    pub(crate) item: EntityId,
    pub(crate) stack: ItemStack,
    pub(crate) whole: bool,
}

#[derive(Debug)]
pub(crate) struct AcquireStep {
    pub(crate) merchant: EntityId,
    pub(crate) offer: rspigot_domain::entity::trading::MerchantOffer,
}

#[derive(Debug)]
pub(crate) struct ReplenishStep {
    pub(crate) merchant: EntityId,
    pub(crate) index: usize,
    pub(crate) uses: i32,
}

#[derive(Debug)]
pub(crate) struct SelectTradeStep {
    pub(crate) player: PlayerId,
    pub(crate) window: i32,
    pub(crate) index: i32,
}

#[derive(Debug)]
pub(crate) struct BarterStep {
    pub(crate) piglin: EntityId,
    pub(crate) outcome: Vec<ItemStack>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Push {
    Knock {
        strength: f64,
        direction: (f64, f64),
    },
    Blast(Vec3),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct KnockStep {
    pub(crate) kind: EventKind,
    pub(crate) target: Holder,
    pub(crate) push: Push,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Igniter {
    Nothing,
    Block(Option<BlockPos>),
    Entity(EntityId),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CombustStep {
    pub(crate) kind: EventKind,
    pub(crate) target: Holder,
    pub(crate) igniter: Igniter,
    pub(crate) seconds: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PotionStep {
    pub(crate) holder: Holder,
    pub(crate) potion: Potion,
    pub(crate) overrides: bool,
    pub(crate) respawned: bool,
}

#[derive(Debug)]
pub(crate) struct LootStep {
    pub(crate) victim: EntityId,
    pub(crate) drops: Vec<ItemStack>,
    pub(crate) slots: Vec<EquipmentDrop>,
    pub(crate) experience: i32,
}

#[derive(Debug)]
pub(crate) struct PingStep {
    pub(crate) motd: String,
    pub(crate) legacy: bool,
    pub(crate) reply: Option<oneshot::Sender<StatusReply>>,
}

#[derive(Debug)]
pub(crate) struct SuggestStep {
    pub(crate) player: PlayerId,
    pub(crate) request: i32,
    pub(crate) start: i32,
    pub(crate) length: i32,
    pub(crate) matches: Vec<String>,
    pub(crate) filter: Option<String>,
}

#[derive(Debug)]
pub(crate) enum Continuation {
    PlayerMove(MoveStep),
    PlayerRotate(RotateStep),
    Notice(EventKind),
    PreLogin(Sender<PreLoginVerdict>),
    Login(u64),
    Join(PlayerId),
    Leave(LeaveStep),
    Kick(KickStep),
    Settings(SettingsStep),
    Heard(EventKind),
    BookSetting(crate::recipe_book::BookSettingStep),
    Discover(crate::recipe_book::DiscoverStep),
    BookClick(crate::recipe_book::BookClickStep),
    Stat(crate::stats::StatStep),
    Criterion(crate::advancements::CriterionStep),
    EditBook(Box<crate::books::EditBookStep>),
    SignOpen(crate::sign::SignOpenStep),
    SignEdit(crate::sign::SignEditStep),
    CommandSend(PlayerId, Vec<String>),
    Chat(ChatStep, Vec<PlayerId>),
    Command(ChatStep),
    Teleport(TeleportStep),
    Portal(PortalStep),
    EntityPortal(EntityPortalStep),
    Velocity(VelocityStep),
    Respawn(RespawnStep),
    BedEnter(Box<crate::sleeping::BedEnterStep>),
    BedLeave(crate::sleeping::BedLeaveStep),
    SpawnChange(Box<crate::sleeping::SpawnChangeStep>),
    Death(Box<DeathStep>),
    Input(InputStep),
    Sneak(ToggleStep),
    Sprint(ToggleStep),
    Flight(ToggleStep),
    GameMode(GameModeStep),
    HeldSlot(HeldStep),
    Swing(SwingStep),
    Swap(Box<SwapStep>),
    ClickBlock(Box<ClickStep>),
    UseItemOn(Box<UseOnStep>),
    UseItem(UseStep),
    Dig(DigStep),
    InteractEntity(Box<InteractStep>),
    DropSelected(SelectedDrop),
    Drop(Box<DropStep>),
    Wear(WearRequest),
    ItemDamage(Box<WearStep>),
    TakeBook(Box<BookStep>),
    ExpCooldown(CooldownStep),
    ExpChange(OrbStep),
    Mend(Box<MendStep>),
    PickupArrow(ArrowStep),
    Shear(Box<ShearStep>),
    Resurrect(Box<ResurrectStep>),
    Harvest(Box<HarvestStep>),
    Hatch(Box<HatchStep>),
    Bottle(BottleStep),
    Cast(Box<CastStep>),
    Reel(Box<ReelStep>),
    Bite(EntityId),
    Glide(GlideStep),
    Burst(EntityId),
    Linger(Box<LingerStep>),
    Merge(MergeStep),
    Leash(Box<LeashStep>),
    Unleash(Box<LeashStep>),
    BucketEntity(Box<BucketEntityStep>),
    BucketEmpty(Box<BucketEmptyStep>),
    BucketFill(Box<BucketFillStep>),
    Sponge(Box<SpongeStep>),
    Cauldron(Box<CauldronStep>),
    LiquidEmpty(Box<LiquidEmptyStep>),
    Damage(Box<DamageStep>),
    Break(Box<BreakStep>),
    Finish(FinishStep),
    Abort(AbortStep),
    DropItems(Box<DropItemsStep>),
    CanBuild(Box<BuildStep>),
    Place(Box<PlaceStep>),
    MultiPlace(Box<PlaceStep>),
    Physics(PhysicsStep),
    Redstone(Box<crate::redstone::RedstoneStep>),
    Piston(Box<crate::redstone::PistonStep>),
    Hopper(Box<crate::redstone::HopperStep>),
    Touch(Box<crate::redstone::TouchStep>),
    Note(crate::redstone::NoteStep),
    Bell(crate::redstone::BellStep),
    Crafter(Box<crate::redstone::CrafterStep>),
    Dispense(Box<crate::redstone::DispenseStep>),
    TntPrime(Box<crate::tnt::TntPrimeStep>),
    Cook(Box<CookStep>),
    CampfireStart(Box<CampfireStep>),
    Exp(ExpStep),
    Explode(Box<ExplodeStep>),
    ChunkUnload(ChunkPos),
    TimeSkip(TimeStep),
    SetWeather(Sky),
    Weather(WeatherStep),
    Thunder(bool),
    Spawn(Box<SpawnStep>),
    EntityDrop(Box<Entity>),
    Hurt(Box<HurtStep>),
    Strike(Box<HurtStep>),
    MobDeath(Box<LootStep>),
    Regain(RegainStep),
    MobRegain(MobRegainStep),
    Exhaust(ExhaustStep),
    Food(FoodStep),
    Potion(PotionStep),
    Combust(CombustStep),
    Knock(KnockStep),
    ItemDespawn(EntityId),
    PickupItem(Box<PickupStep>),
    Gather(Box<GatherStep>),
    MobPickup(Box<MobPickupStep>),
    PiglinPickup(Box<PiglinPickupStep>),
    Barter(Box<BarterStep>),
    Acquire(Box<AcquireStep>),
    Replenish(ReplenishStep),
    SelectTrade(SelectTradeStep),
    Transform(Box<TransformStep>),
    Zap(Box<TransformStep>),
    Empower(EmpowerStep),
    Scorch(ScorchStep),
    Split(SplitStep),
    Scatter(Box<ScatterStep>),
    ChangeBlock(Box<ChangeStep>),
    Form(FormStep),
    Frost(FrostStep),
    Physical(PhysicalStep),
    Milk(Box<MilkStep>),
    VillagerBreed(Box<VillagerBreedStep>),
    Grow(GrowStep),
    Spread(SpreadStep),
    Structure(Box<StructureStep>),
    Fertilize(Box<FertilizeStep>),
    Nature(NatureStep),
    Gap(Box<crate::plugins::gaps::GapStep>),
    Ignite(IgniteStep),
    Light(Box<crate::fire_starting::LightStep>),
    Regrow(EntityId),
    SpellCast(SpellStep),
    Shiver(ShiverStep),
    HorseJump(EntityId),
    Boarding(RideStep),
    Mounting(RideStep),
    Exiting(RideStep),
    Dismounting(RideStep),
    EggBreak {
        mob: EntityId,
        pos: BlockPos,
        trample: bool,
    },
    FarmlandTrample {
        mob: EntityId,
        pos: BlockPos,
    },
    EnterHive {
        bee: EntityId,
        pos: BlockPos,
    },
    BreakDoor {
        mob: EntityId,
        pos: BlockPos,
    },
    BatSleep {
        bat: EntityId,
        awake: bool,
    },
    DoorOpen {
        mob: EntityId,
        pos: BlockPos,
    },
    RaidTrigger {
        player: PlayerId,
        pos: BlockPos,
        amplifier: u8,
    },
    TargetBlock {
        mob: EntityId,
        pos: BlockPos,
    },
    EntityExplode(Box<ExplodeStep>),
    Splash(Box<SplashStep>),
    Prime(PrimeStep),
    DragonPhase(Box<DragonPhaseStep>),
    CloudApply(Box<CloudApplyStep>),
    Kindle(KindleStep),
    CrystalBlast(Box<CrystalBlastStep>),
    DragonWalls(Box<DragonWallStep>),
    PlaceCrystal(Box<CrystalPlaceStep>),
    PlaceHanging(Box<HangingPlaceStep>),
    SpawnerSpawn(Box<SpawnerStep>),
    TrialSpawn(Box<crate::trial_spawner::TrialSpawnStep>),
    DispenseLoot(Box<crate::trial_spawner::LootDispenseStep>),
    VaultDisplay(Box<crate::vault::VaultDisplayStep>),
    LootGenerate(Box<crate::container_loot::LootStep>),
    PlaceStand(Box<StandPlaceStep>),
    PlaceVehicle(Box<VehiclePlaceStep>),
    HurtVehicle(Box<VehicleHurtStep>),
    DestroyVehicle(VehicleDestroyStep),
    PushVehicle(VehiclePushStep),
    SwapStand(Box<StandSwapStep>),
    BreakHanging(Box<HangingBreakStep>),
    Relocate(RelocateStep),
    Shoot(Box<ShotStep>),
    ProjectileHit {
        arrow: EntityId,
        target: EntityId,
    },
    Aim(AimStep),
    Breed(Box<BreedStep>),
    Love(Box<LoveStep>),
    Tame(TameStep),
    PigAnger(PigAngerStep),
    Reputation(ReputationStep),
    Platform(Box<PlatformStep>),
    Swim {
        entity: EntityId,
        swimming: bool,
    },
    ArrowCount(ArrowCountStep),
    Air(AirStep),
    Game(crate::game_events::GameStep),
    Flow(crate::fluids::FlowStep),
    FluidLevel(crate::fluids::LevelStep),
    Consume(Box<ConsumeStep>),
    Career(CareerStep),
    Dye(Box<DyeStep>),
    Window(Box<WindowPacket>),
    Click(EventKind, Box<WindowClick>),
    Drag(Box<DragStep>),
    Furnace(EventKind, Box<FurnaceStep>),
    Brewing(EventKind, Box<BrewingStep>),
    Extract(ExtractStep),
    Prepare(EventKind, Box<PrepareStep>),
    PrepareEnchant(PrepareEnchantStep),
    Enchant(Box<EnchantStep>),
    Open(Box<OpenStep>),
    OpenPlugin(PluginOpenStep),
    Close(ClosePacket),
    Button(ButtonPacket),
    CreativeSlot(Box<CreativePacket>),
    Creative(Box<CreativeStep>),
    Ping(Box<PingStep>),
    ServerCommand(String),
    RemoteServerCommand(Box<crate::rcon::RconCall>),
    TabComplete(Box<SuggestStep>),
    Broadcast(String, Vec<Recipient>),
}

impl Continuation {
    pub(crate) fn kind(&self) -> EventKind {
        match self {
            Self::PlayerMove(_) => EventKind::PlayerMove,
            Self::PlayerRotate(_) => EventKind::PlayerRotate,
            Self::Notice(kind) => *kind,
            Self::PreLogin(_) => EventKind::AsyncPlayerPreLogin,
            Self::Login(_) => EventKind::PlayerLogin,
            Self::Join(_) => EventKind::PlayerJoin,
            Self::Leave(_) => EventKind::PlayerLeave,
            Self::Kick(_) => EventKind::PlayerKick,
            Self::Settings(step) => step.kind,
            Self::Heard(kind) => *kind,
            Self::BookSetting(_) => EventKind::PlayerRecipeBookSettingsChange,
            Self::Stat(_) => EventKind::PlayerStatisticIncrement,
            Self::Criterion(_) => EventKind::PlayerAdvancementCriterionGrant,
            Self::Discover(_) => EventKind::PlayerRecipeDiscover,
            Self::BookClick(_) => EventKind::PlayerRecipeBookClick,
            Self::EditBook(_) => EventKind::PlayerEditBook,
            Self::SignOpen(_) => EventKind::PlayerSignOpen,
            Self::SignEdit(_) => EventKind::SignChange,
            Self::CommandSend(..) => EventKind::PlayerCommandSend,
            Self::Chat(..) => EventKind::AsyncPlayerChat,
            Self::Command(_) => EventKind::PlayerCommandPreprocess,
            Self::Teleport(_) => EventKind::PlayerTeleport,
            Self::Portal(_) => EventKind::PlayerPortal,
            Self::EntityPortal(_) => EventKind::EntityPortal,
            Self::Velocity(_) => EventKind::PlayerVelocity,
            Self::Respawn(_) => EventKind::PlayerRespawn,
            Self::BedEnter(_) => EventKind::PlayerBedEnter,
            Self::BedLeave(_) => EventKind::PlayerBedLeave,
            Self::SpawnChange(_) => EventKind::PlayerSpawnChange,
            Self::Death(_) => EventKind::PlayerDeath,
            Self::Input(_) => EventKind::PlayerInput,
            Self::Sneak(_) => EventKind::PlayerToggleSneak,
            Self::Sprint(_) => EventKind::PlayerToggleSprint,
            Self::Flight(_) => EventKind::PlayerToggleFlight,
            Self::GameMode(_) => EventKind::PlayerGameModeChange,
            Self::HeldSlot(_) => EventKind::PlayerItemHeld,
            Self::Swing(_) => EventKind::PlayerAnimation,
            Self::Swap(_) => EventKind::PlayerSwapHandItems,
            Self::ClickBlock(_) | Self::UseItemOn(_) | Self::UseItem(_) | Self::Dig(_) => {
                EventKind::PlayerInteract
            }
            Self::InteractEntity(_) => EventKind::PlayerInteractAtEntity,
            Self::DropSelected(_) | Self::Drop(_) => EventKind::PlayerDropItem,
            Self::Wear(_) | Self::ItemDamage(_) => EventKind::PlayerItemDamage,
            Self::TakeBook(_) => EventKind::PlayerTakeLecternBook,
            Self::ExpCooldown(_) => EventKind::PlayerExpCooldownChange,
            Self::ExpChange(_) => EventKind::PlayerExpChange,
            Self::Mend(_) => EventKind::PlayerItemMend,
            Self::PickupArrow(_) => EventKind::PlayerPickupArrow,
            Self::Shear(_) => EventKind::PlayerShearEntity,
            Self::Resurrect(_) => EventKind::EntityResurrect,
            Self::Harvest(_) => EventKind::PlayerHarvestBlock,
            Self::Hatch(_) => EventKind::PlayerEggThrow,
            Self::Bottle(_) => EventKind::ExpBottle,
            Self::Cast(_) | Self::Reel(_) | Self::Bite(_) => EventKind::PlayerFish,
            Self::Glide(_) => EventKind::EntityToggleGlide,
            Self::Burst(_) => EventKind::FireworkExplode,
            Self::Linger(_) => EventKind::LingeringPotionSplash,
            Self::Merge(_) => EventKind::ItemMerge,
            Self::Leash(_) => EventKind::PlayerLeashEntity,
            Self::Unleash(_) => EventKind::PlayerUnleashEntity,
            Self::BucketEntity(_) => EventKind::PlayerBucketEntity,
            Self::BucketEmpty(_) | Self::LiquidEmpty(_) => EventKind::PlayerBucketEmpty,
            Self::BucketFill(_) => EventKind::PlayerBucketFill,
            Self::Sponge(_) => EventKind::SpongeAbsorb,
            Self::Cauldron(_) => EventKind::CauldronLevelChange,
            Self::Damage(_) => EventKind::BlockDamage,
            Self::Break(_) | Self::Finish(_) => EventKind::BlockBreak,
            Self::Abort(_) => EventKind::BlockDamageAbort,
            Self::DropItems(_) => EventKind::BlockDropItem,
            Self::CanBuild(_) => EventKind::BlockCanBuild,
            Self::Place(_) => EventKind::BlockPlace,
            Self::MultiPlace(_) => EventKind::BlockMultiPlace,
            Self::Physics(_) => EventKind::BlockPhysics,
            Self::Redstone(_) => EventKind::BlockRedstone,
            Self::Piston(step) => step.kind(),
            Self::Hopper(step) => step.kind(),
            Self::Touch(step) => step.kind(),
            Self::Note(_) => EventKind::NotePlay,
            Self::Bell(_) => EventKind::BellRing,
            Self::Crafter(_) => EventKind::CrafterCraft,
            Self::Dispense(step) => step.kind(),
            Self::TntPrime(_) => EventKind::TNTPrime,
            Self::Cook(_) => EventKind::BlockCook,
            Self::CampfireStart(_) => EventKind::CampfireStart,
            Self::Exp(_) => EventKind::BlockExp,
            Self::Explode(_) => EventKind::BlockExplode,
            Self::ChunkUnload(_) => EventKind::ChunkUnload,
            Self::TimeSkip(_) => EventKind::TimeSkip,
            Self::SetWeather(_) | Self::Weather(_) => EventKind::WeatherChange,
            Self::Thunder(_) => EventKind::ThunderChange,
            Self::Spawn(step) => step.kind,
            Self::EntityDrop(_) => EventKind::EntityDropItem,
            Self::Hurt(step) | Self::Strike(step) => step.kind,
            Self::MobDeath(_) => EventKind::EntityDeath,
            Self::Regain(_) | Self::MobRegain(_) => EventKind::EntityRegainHealth,
            Self::Exhaust(_) => EventKind::EntityExhaustion,
            Self::Food(_) => EventKind::FoodLevelChange,
            Self::Potion(_) => EventKind::EntityPotionEffect,
            Self::Combust(step) => step.kind,
            Self::Knock(step) => step.kind,
            Self::ItemDespawn(_) => EventKind::ItemDespawn,
            Self::PickupItem(_) | Self::Gather(_) | Self::MobPickup(_) | Self::PiglinPickup(_) => {
                EventKind::EntityPickupItem
            }
            Self::Barter(_) => EventKind::PiglinBarter,
            Self::Acquire(_) => EventKind::VillagerAcquireTrade,
            Self::Replenish(_) => EventKind::VillagerReplenishTrade,
            Self::SelectTrade(_) => EventKind::TradeSelect,
            Self::Transform(_) | Self::Scatter(_) => EventKind::EntityTransform,
            Self::Zap(_) => EventKind::PigZap,
            Self::Empower(_) => EventKind::CreeperPower,
            Self::Scorch(_) => EventKind::BlockIgnite,
            Self::Split(_) => EventKind::CubeMobSplit,
            Self::ChangeBlock(_) => EventKind::EntityChangeBlock,
            Self::Form(_) | Self::Frost(_) => EventKind::EntityBlockForm,
            Self::Physical(_) => EventKind::PlayerInteract,
            Self::Milk(_) => EventKind::PlayerBucketFill,
            Self::VillagerBreed(_) => EventKind::EntityBreed,
            Self::Grow(_) => EventKind::BlockGrow,
            Self::Spread(_) => EventKind::BlockSpread,
            Self::Structure(_) => EventKind::StructureGrow,
            Self::Fertilize(_) => EventKind::BlockFertilize,
            Self::Nature(step) => match step.nature {
                Nature::Fade => EventKind::BlockFade,
                Nature::Burn => EventKind::BlockBurn,
                Nature::Ignite => EventKind::BlockIgnite,
                Nature::Spread => EventKind::BlockSpread,
                Nature::Form => EventKind::BlockForm,
                Nature::Moisture => EventKind::MoistureChange,
                Nature::Leaves => EventKind::LeavesDecay,
            },
            Self::Gap(step) => step.kind(),
            Self::Ignite(_) | Self::Light(_) => EventKind::BlockIgnite,
            Self::Regrow(_) => EventKind::SheepRegrowWool,
            Self::SpellCast(_) => EventKind::EntitySpellCast,
            Self::Shiver(_) => EventKind::StriderTemperatureChange,
            Self::HorseJump(_) => EventKind::HorseJump,
            Self::Boarding(_) => EventKind::VehicleEnter,
            Self::Mounting(_) => EventKind::EntityMount,
            Self::Exiting(_) => EventKind::VehicleExit,
            Self::Dismounting(_) => EventKind::EntityDismount,
            Self::EggBreak { .. } | Self::DoorOpen { .. } | Self::FarmlandTrample { .. } => {
                EventKind::EntityInteract
            }
            Self::RaidTrigger { .. } => EventKind::RaidTrigger,
            Self::EnterHive { .. } => EventKind::EntityEnterBlock,
            Self::BreakDoor { .. } => EventKind::EntityBreakDoor,
            Self::BatSleep { .. } => EventKind::BatToggleSleep,
            Self::TargetBlock { .. } => EventKind::EntityTargetBlock,
            Self::EntityExplode(_) => EventKind::EntityExplode,
            Self::Splash(_) => EventKind::PotionSplash,
            Self::Prime(_) => EventKind::ExplosionPrime,
            Self::DragonPhase(_) => EventKind::EnderDragonChangePhase,
            Self::CloudApply(_) => EventKind::AreaEffectCloudApply,
            Self::Kindle(_) => EventKind::BlockIgnite,
            Self::CrystalBlast(_) => EventKind::ExplosionPrime,
            Self::DragonWalls(_) => EventKind::EntityExplode,
            Self::PlaceCrystal(_) => EventKind::EntityPlace,
            Self::PlaceHanging(_) => EventKind::HangingPlace,
            Self::SpawnerSpawn(_) => EventKind::SpawnerSpawn,
            Self::TrialSpawn(_) => EventKind::TrialSpawnerSpawn,
            Self::DispenseLoot(_) => EventKind::BlockDispenseLoot,
            Self::VaultDisplay(_) => EventKind::VaultDisplayItem,
            Self::LootGenerate(_) => EventKind::LootGenerate,
            Self::PlaceStand(_) | Self::PlaceVehicle(_) => EventKind::EntityPlace,
            Self::HurtVehicle(_) => EventKind::VehicleDamage,
            Self::DestroyVehicle(_) => EventKind::VehicleDestroy,
            Self::PushVehicle(_) => EventKind::VehicleEntityCollision,
            Self::SwapStand(_) => EventKind::PlayerArmorStandManipulate,
            Self::BreakHanging(step) => {
                if step.by_entity {
                    EventKind::HangingBreakByEntity
                } else {
                    EventKind::HangingBreak
                }
            }
            Self::Relocate(_) => EventKind::EntityTeleport,
            Self::Shoot(_) => EventKind::EntityShootBow,
            Self::ProjectileHit { .. } => EventKind::ProjectileHit,
            Self::Aim(_) => EventKind::EntityTargetLivingEntity,
            Self::Breed(_) => EventKind::EntityBreed,
            Self::Love(_) => EventKind::EntityEnterLoveMode,
            Self::Tame(_) => EventKind::EntityTame,
            Self::PigAnger(_) => EventKind::PigZombieAnger,
            Self::Reputation(_) => EventKind::VillagerReputationChange,
            Self::Platform(_) => EventKind::PortalCreate,
            Self::Swim { .. } => EventKind::EntityToggleSwim,
            Self::ArrowCount(_) => EventKind::ArrowBodyCountChange,
            Self::Air(_) => EventKind::EntityAirChange,
            Self::Game(_) => EventKind::GenericGame,
            Self::Flow(_) => EventKind::BlockFromTo,
            Self::FluidLevel(_) => EventKind::FluidLevelChange,
            Self::Consume(_) => EventKind::PlayerItemConsume,
            Self::Career(_) => EventKind::VillagerCareerChange,
            Self::Dye(_) => EventKind::SheepDyeWool,
            Self::Window(_) => EventKind::InventoryClick,
            Self::Click(kind, _) => *kind,
            Self::Drag(_) => EventKind::InventoryDrag,
            Self::Furnace(kind, _) => *kind,
            Self::Brewing(kind, _) => *kind,
            Self::Extract(_) => EventKind::FurnaceExtract,
            Self::Prepare(kind, _) => *kind,
            Self::PrepareEnchant(_) => EventKind::PrepareItemEnchant,
            Self::Enchant(_) => EventKind::EnchantItem,
            Self::Open(_) | Self::OpenPlugin(_) => EventKind::InventoryOpen,
            Self::Close(_) => EventKind::InventoryClose,
            Self::Button(_) => EventKind::InventoryClick,
            Self::CreativeSlot(_) | Self::Creative(_) => EventKind::InventoryCreative,
            Self::Ping(_) => EventKind::ServerListPing,
            Self::ServerCommand(_) => EventKind::ServerCommand,
            Self::RemoteServerCommand(_) => EventKind::RemoteServerCommand,
            Self::TabComplete(_) => EventKind::TabComplete,
            Self::Broadcast(..) => EventKind::BroadcastMessage,
        }
    }

    pub(crate) const fn destination(&self) -> Option<Vec3> {
        match self {
            Self::PlayerMove(step) => Some(step.to),
            Self::PlayerRotate(step) => step.position,
            _ => None,
        }
    }

    pub(crate) const fn undo(&self) -> Option<Undo> {
        match self {
            Self::PlayerMove(step) => Some(Undo::SendBack(step.from)),
            Self::PlayerRotate(step) => Some(Undo::Turn(step.from)),
            _ => None,
        }
    }

    pub(crate) const fn is_move(&self) -> bool {
        matches!(self, Self::PlayerMove(_) | Self::PlayerRotate(_))
    }

    pub(crate) fn acts_on(&self, id: EntityId) -> bool {
        match self {
            Self::Spawn(step) => {
                matches!(step.birth.then, Spawned::Converted { old, .. } if old == id)
            }
            Self::Hurt(step) | Self::Strike(step) => {
                matches!(step.victim, Struck::Mob(victim) | Struck::Item(victim) | Struck::Projectile(victim) | Struck::Crystal(victim) | Struck::Hanging(victim) | Struck::Stand(victim) if victim == id)
            }
            Self::MobDeath(step) => step.victim == id,
            Self::Potion(PotionStep { holder, .. })
            | Self::Combust(CombustStep { target: holder, .. })
            | Self::Knock(KnockStep { target: holder, .. }) => *holder == Holder::Mob(id),
            Self::ItemDespawn(item) | Self::Regrow(item) => *item == id,
            Self::SpellCast(step) => step.caster == id,
            Self::Shiver(step) => step.strider == id,
            Self::HorseJump(horse) => *horse == id,
            Self::Boarding(step)
            | Self::Mounting(step)
            | Self::Exiting(step)
            | Self::Dismounting(step) => step.rider == id || step.vehicle == id,
            Self::PickupItem(step) => step.item == id || step.collector == id,
            Self::Gather(step) => step.item == id || step.fox == id,
            Self::MobPickup(step) => step.item == id || step.collector == id,
            Self::PiglinPickup(step) => step.item == id || step.collector == id,
            Self::Barter(step) => step.piglin == id,
            Self::Acquire(step) => step.merchant == id,
            Self::Replenish(step) => step.merchant == id,
            Self::Transform(step) | Self::Zap(step) => step.old == id,
            Self::Empower(step) => step.creeper == id,
            Self::Merge(step) => step.from == id || step.to == id,
            Self::Linger(step) => step.potion == id,
            Self::Split(step) => step.id == id,
            Self::Scatter(step) => step.id == id,
            Self::ChangeBlock(step) => match &step.change {
                Grief::Fall { .. } | Grief::Vines { .. } => false,
                Grief::Land(landing) => landing.falling == id,
                Grief::Graze { sheep, .. } => *sheep == id,
                Grief::Raid { rabbit, .. } => *rabbit == id,
                Grief::Berries { fox, .. } => *fox == id,
                Grief::Merge { silverfish, .. } | Grief::WakeFriends { silverfish, .. } => {
                    *silverfish == id
                }
                Grief::EndermanTake { enderman, .. } | Grief::EndermanPlace { enderman, .. } => {
                    *enderman == id
                }
                Grief::Douse { potion, .. } => *potion == id,
                Grief::Compost(run) => run.villager() == id,
                Grief::Statue { golem, .. } => *golem == id,
                Grief::WitherBreak { wither, .. } => *wither == id,
                Grief::RavagerBreak { ravager, .. } | Grief::RavagerCrop { ravager, .. } => {
                    *ravager == id
                }
                Grief::Trample { mob, .. } => *mob == id,
                Grief::BeeGrow { bee, .. } => *bee == id,
                Grief::TurtleEgg { turtle, .. } => *turtle == id,
                Grief::Frogspawn { frog, .. } => *frog == id,
                Grief::Trampled { .. } | Grief::Lit { .. } => false,
                Grief::Shot { projectile, .. } => *projectile == id,
            },
            Self::Form(step) => step.entity == id,
            Self::Frost(step) => step.entity == id,
            Self::Milk(step) => step.target == id,
            Self::VillagerBreed(step) => step.parent == id || step.partner == id,
            Self::Ignite(step) => step.projectile == id,
            Self::EnterHive { bee: mob, .. }
            | Self::BreakDoor { mob, .. }
            | Self::BatSleep { bat: mob, .. }
            | Self::EggBreak { mob, .. }
            | Self::FarmlandTrample { mob, .. }
            | Self::DoorOpen { mob, .. }
            | Self::TargetBlock { mob, .. } => *mob == id,
            Self::EntityExplode(step) => step.discard == Some(id),
            Self::Splash(step) => step.potion == id,
            Self::Bite(hook) => *hook == id,
            Self::Burst(rocket) => *rocket == id,
            Self::Reel(step) => step.hook == id,
            Self::Prime(step) => step.source == id,
            Self::DragonPhase(step) => step.dragon == id,
            Self::CloudApply(step) => step.cloud == id,
            Self::Kindle(step) => step.crystal == id,
            Self::CrystalBlast(step) => step.crystal == id,
            Self::DragonWalls(step) => step.dragon == id,
            Self::PlaceCrystal(step) => step.entity.base.id == id,
            Self::PlaceHanging(step) => step.entity.base.id == id,
            Self::SpawnerSpawn(step) => step.entity.base.id == id,
            Self::TrialSpawn(step) => step.entity().base.id == id,
            Self::PlaceStand(step) => step.entity.base.id == id,
            Self::PlaceVehicle(step) => step.entity.base.id == id,
            Self::HurtVehicle(step) => step.vehicle == id,
            Self::DestroyVehicle(step) => step.vehicle == id,
            Self::PushVehicle(step) => step.vehicle == id || step.other == id,
            Self::SwapStand(step) => step.target == id,
            Self::BreakHanging(step) => step.id == id,
            Self::Relocate(step) => step.entity == id,
            Self::EntityPortal(step) => step.entity == id,
            Self::ProjectileHit { arrow, target } => *arrow == id || *target == id,
            Self::Aim(step) => step.mob == id,
            Self::Breed(step) => step.parent == id || step.partner == id,
            Self::Love(step) => step.target == id,
            Self::Tame(step) => step.target == id,
            Self::MobRegain(step) => step.target == id,
            Self::PigAnger(step) => step.mob == id,
            Self::Reputation(step) => step.villager == id,
            Self::Platform(step) => {
                matches!(step.traveler, PlatformTraveler::Entity(entity) if entity == id)
            }
            Self::Swim { entity, .. } => *entity == id,
            Self::ArrowCount(step) => step.target == id,
            Self::Air(step) => step.entity == id,
            Self::Career(step) => step.villager == id,
            Self::Dye(step) => step.target == id,
            Self::Shear(step) => step.target == id,
            Self::BucketEntity(step) => step.target == id,
            Self::Leash(step) | Self::Unleash(step) => step.target == id,
            Self::InteractEntity(step) => step.target == id,
            _ => false,
        }
    }

    pub(crate) fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Velocity(one), Self::Velocity(other)) => one.player == other.player,
            (Self::PickupArrow(one), Self::PickupArrow(other)) => {
                one.player == other.player && one.arrow == other.arrow
            }
            (Self::Cook(one), Self::Cook(other)) => one.pos == other.pos && one.slot == other.slot,
            (Self::ChunkUnload(one), Self::ChunkUnload(other)) => one == other,
            (Self::Combust(one), Self::Combust(other)) => {
                one.target == other.target && one.kind == other.kind && one.igniter == other.igniter
            }
            (Self::ItemDespawn(one), Self::ItemDespawn(other)) => one == other,
            (Self::Split(one), Self::Split(other)) => one.id == other.id,
            (Self::ChangeBlock(one), Self::ChangeBlock(other)) => {
                match (&one.change, &other.change) {
                    (Grief::Fall { pos: one, .. }, Grief::Fall { pos: other, .. }) => one == other,
                    _ => false,
                }
            }
            (Self::Form(one), Self::Form(other)) => one.pos == other.pos,
            (Self::Nature(one), Self::Nature(other)) => {
                one.nature == other.nature && one.pos == other.pos
            }
            (Self::Gap(one), Self::Gap(other)) => one.same_as(other),
            (Self::Ignite(one), Self::Ignite(other)) => one.pos == other.pos,
            (Self::Sponge(one), Self::Sponge(other)) => one.pos == other.pos,
            (Self::Piston(one), Self::Piston(other)) => **one == **other,
            (Self::Hopper(one), Self::Hopper(other)) => **one == **other,
            (Self::Touch(one), Self::Touch(other)) => **one == **other,
            (Self::Note(one), Self::Note(other)) => one.pos == other.pos,
            (Self::Bell(one), Self::Bell(other)) => one.pos == other.pos,
            (Self::Crafter(one), Self::Crafter(other)) => one.pos == other.pos,
            (Self::Dispense(one), Self::Dispense(other)) => one.pos == other.pos,
            (Self::TntPrime(one), Self::TntPrime(other)) => one.pos == other.pos,
            (Self::Redstone(one), Self::Redstone(other)) => {
                one.pos == other.pos && one.change == other.change
            }
            (Self::Cauldron(one), Self::Cauldron(other)) => {
                one.by.is_none() && other.by.is_none() && one.pos == other.pos
            }
            (Self::EggBreak { mob: one, .. }, Self::EggBreak { mob: other, .. }) => one == other,
            (
                Self::DoorOpen {
                    mob: one_mob,
                    pos: one,
                },
                Self::DoorOpen {
                    mob: other_mob,
                    pos: other,
                },
            ) => one_mob == other_mob && one == other,
            (Self::TargetBlock { mob: one, .. }, Self::TargetBlock { mob: other, .. }) => {
                one == other
            }
            (
                Self::BatSleep {
                    bat: one,
                    awake: one_awake,
                },
                Self::BatSleep {
                    bat: other,
                    awake: other_awake,
                },
            ) => one == other && one_awake == other_awake,
            (Self::Prime(one), Self::Prime(other)) => one.source == other.source,
            (Self::Breed(one), Self::Breed(other)) => one.parent == other.parent,
            (
                Self::Swim {
                    entity: one,
                    swimming: one_swimming,
                },
                Self::Swim {
                    entity: other,
                    swimming: other_swimming,
                },
            ) => one == other && one_swimming == other_swimming,
            (Self::Air(one), Self::Air(other)) => one.entity == other.entity,
            (Self::Glide(one), Self::Glide(other)) => one == other,
            (Self::Burst(one), Self::Burst(other)) => one == other,
            (Self::Flow(one), Self::Flow(other)) => one.is_same(other),
            (Self::FluidLevel(one), Self::FluidLevel(other)) => one.is_same(other),
            (Self::Career(one), Self::Career(other)) => {
                one.villager == other.villager && one.profession == other.profession
            }
            (Self::Aim(one), Self::Aim(other)) => {
                one.deferred && one.mob == other.mob && one.seeker == other.seeker
            }
            (
                Self::ProjectileHit { arrow, target },
                Self::ProjectileHit {
                    arrow: other_arrow,
                    target: other_target,
                },
            ) => arrow == other_arrow && target == other_target,
            (Self::PickupItem(one), Self::PickupItem(other)) => {
                one.player == other.player && one.item == other.item
            }
            (Self::Gather(one), Self::Gather(other)) => {
                one.fox == other.fox && one.item == other.item
            }
            (Self::MobPickup(one), Self::MobPickup(other)) => {
                one.collector == other.collector && one.item == other.item
            }
            (Self::PiglinPickup(one), Self::PiglinPickup(other)) => {
                one.collector == other.collector && one.item == other.item
            }
            (Self::Potion(one), Self::Potion(other)) => {
                matches!((one.potion, other.potion), (Potion::Expire(a), Potion::Expire(b)) if a.effect == b.effect)
                    && one.holder == other.holder
            }
            (Self::Hurt(one), Self::Hurt(other)) => {
                one.repeats() && one.victim == other.victim && one.source.kind == other.source.kind
            }
            _ => false,
        }
    }

    pub(crate) fn may_skip(&self) -> bool {
        match self {
            Self::Hurt(step) => step.repeats(),
            Self::Potion(step) => matches!(step.potion, Potion::Expire(_)),
            Self::Combust(_)
            | Self::Split(_)
            | Self::ItemDespawn(_)
            | Self::PickupItem(_)
            | Self::Gather(_)
            | Self::MobPickup(_)
            | Self::PiglinPickup(_) => true,
            Self::ChangeBlock(step) => matches!(step.change, Grief::Fall { .. }),
            Self::EggBreak { .. }
            | Self::FarmlandTrample { .. }
            | Self::DoorOpen { .. }
            | Self::TargetBlock { .. }
            | Self::BatSleep { .. }
            | Self::Form(_)
            | Self::Frost(_)
            | Self::Physical(_)
            | Self::Nature(_)
            | Self::Gap(_)
            | Self::Sponge(_)
            | Self::Redstone(_)
            | Self::Piston(_)
            | Self::Hopper(_)
            | Self::Touch(_)
            | Self::Note(_)
            | Self::Bell(_)
            | Self::Crafter(_)
            | Self::Dispense(_)
            | Self::TntPrime(_)
            | Self::Ignite(_)
            | Self::Prime(_)
            | Self::ProjectileHit { .. } => true,
            Self::Cauldron(step) => step.by.is_none(),
            Self::Aim(step) => step.deferred,
            Self::Breed(_)
            | Self::VillagerBreed(_)
            | Self::Glide(_)
            | Self::Burst(_)
            | Self::Air(_)
            | Self::Swim { .. }
            | Self::Career(_)
            | Self::Flow(_)
            | Self::FluidLevel(_) => true,
            _ => matches!(
                self,
                Self::Velocity(_) | Self::PickupArrow(_) | Self::Cook(_) | Self::ChunkUnload(_)
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Undo {
    SendBack(Vec3),
    Turn(Rotation),
}
