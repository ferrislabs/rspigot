use std::net::IpAddr;
use std::sync::Arc;

use crossbeam_channel::Sender;
use futures_channel::oneshot;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::damage::DamageType;
use rspigot_domain::effect::{AttributeState, EffectId, EffectInstance};
use rspigot_domain::item::{ItemStack, Slot};
use rspigot_domain::player::{ClientSettings, GameMode, GameProfile, PlayerId};
use rspigot_domain::text::Component;
use rspigot_domain::world::{Difficulty, Dimension};
use rspigot_domain::{BlockPos, BlockStateId, ChunkPos, EntityId, Identifier, Rotation, Vec3};

use crate::commands::CommandTree;
use crate::plugins::{FromPlugin, PluginIntro};
use crate::ports::PluginOutbox;
use crate::status::{StatusPing, StatusReply};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Main,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    pub fn from_id(id: i32) -> Option<Self> {
        Some(match id {
            0 => Self::Down,
            1 => Self::Up,
            2 => Self::North,
            3 => Self::South,
            4 => Self::West,
            5 => Self::East,
            _ => return None,
        })
    }

    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Self::Down => (0, -1, 0),
            Self::Up => (0, 1, 0),
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigAction {
    Start,
    Cancel,
    Finish,
    DropStack,
    DropItem,
    ReleaseUseItem,
    CancelUseItem,
    SwapHands,
    Stab,
    ChangeDestroyDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementAction {
    StartSprinting,
    StopSprinting,
    LeaveBed,
    StartRidingJump(i32),
    StopRidingJump,
    OpenVehicleInventory,
    StartFallFlying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputState {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub shift: bool,
    pub sprint: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookAnchor {
    Feet,
    Eyes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandBlockMode {
    Sequence,
    Auto,
    Redstone,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerInput {
    Move {
        position: Option<Vec3>,
        rotation: Option<Rotation>,
        on_ground: bool,
    },
    MoveVehicle {
        position: Vec3,
        rotation: Rotation,
        on_ground: bool,
    },
    PaddleBoat {
        left: bool,
        right: bool,
    },
    TeleportConfirm(i32),
    Chat(String),
    ChatMessage(Box<ChatMessage>),
    ChatAck(i32),
    Command(String),
    SignedCommand(SignedCommand),
    Dig {
        action: DigAction,
        pos: BlockPos,
        face: Direction,
        sequence: i32,
    },
    UseItemOn {
        hand: Hand,
        pos: BlockPos,
        face: Direction,
        cursor: Vec3,
        inside_block: bool,
        sequence: i32,
    },
    UseItem {
        hand: Hand,
        sequence: i32,
        rotation: Rotation,
    },
    HeldSlot(u8),
    CreativeSlot {
        slot: i16,
        stack: Slot,
    },
    CreativeSlotRefused {
        slot: i16,
    },
    Swing(Hand),
    Movement(MovementAction),
    Input(InputState),
    Settings(ClientSettings),
    ChunkBatchReceived {
        chunks_per_tick: f32,
    },
    Loaded,
    Abilities {
        flying: bool,
    },
    Respawn,
    RequestStats,
    PlaceRecipe {
        window: i32,
        display_id: i32,
        max: bool,
    },
    RecipeSeen(i32),
    AdvancementTab(Option<String>),
    ClientTickEnd,
    Attack(EntityId),
    Interact {
        target: EntityId,
        hand: Hand,
        sneaking: bool,
        location: Vec3,
    },
    PickBlock {
        pos: BlockPos,
        include_data: bool,
    },
    PickEntity {
        entity: EntityId,
        include_data: bool,
    },
    ChangeGameMode(GameMode),
    CommandSuggestion {
        id: i32,
        text: String,
    },
    ContainerClick(ContainerClick),
    ContainerClose(i32),
    ContainerButtonClick {
        window: i32,
        button: i32,
    },
    ContainerSlotState {
        window: i32,
        slot: i32,
        enabled: bool,
    },
    SetBeacon {
        primary: Option<i32>,
        secondary: Option<i32>,
    },
    SelectTrade(i32),
    BundleItemSelected {
        slot: i32,
        index: i32,
    },
    RenameItem(String),
    RecipeBookSettings {
        kind: crate::recipe_book::BookKind,
        open: bool,
        filtering: bool,
    },
    EditBook {
        slot: i32,
        pages: Vec<String>,
        title: Option<String>,
    },
    SignUpdate {
        pos: BlockPos,
        front: bool,
        lines: Vec<String>,
    },
    SetCommandBlock {
        pos: BlockPos,
        command: String,
        mode: CommandBlockMode,
        track_output: bool,
        conditional: bool,
        automatic: bool,
    },
    SetCommandMinecart {
        entity: EntityId,
        command: String,
        track_output: bool,
    },
    ResourcePack {
        id: uuid::Uuid,
        status: crate::plugins::events::ResourcePackStatus,
    },
    CookieResponse {
        key: String,
        payload: Option<Vec<u8>>,
    },
    Reconfigured,
    CustomClick {
        id: String,
        data: Option<String>,
    },
    Latency(i32),
    ChangeDifficulty(Difficulty),
    LockDifficulty(bool),
    TeleportToEntity(uuid::Uuid),
    SetGameRules(Vec<(String, String)>),
    ChatSession(ChatSessionKey),
    ClientBrand(String),
    CustomPayload {
        channel: String,
        data: Vec<u8>,
    },
    SpectatorAction(Option<EntityId>),
    RequestGameRuleValues,
    SetJigsawBlock(Box<crate::block_editors::JigsawEdit>),
    JigsawGenerate {
        pos: BlockPos,
        levels: i32,
        keep_jigsaws: bool,
    },
    SetStructureBlock(Box<crate::block_editors::StructureEdit>),
    BlockTagQuery {
        transaction: i32,
        pos: BlockPos,
    },
    EntityTagQuery {
        transaction: i32,
        entity: EntityId,
    },
}

pub use rspigot_domain::chat_chain::{LastSeenUpdate, MessageSignature};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub content: String,
    pub timestamp_ms: i64,
    pub salt: i64,
    pub signature: Option<MessageSignature>,
    pub last_seen: LastSeenUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedCommand {
    pub command: String,
    pub timestamp_ms: i64,
    pub salt: i64,
    pub arguments: Vec<(String, MessageSignature)>,
    pub last_seen: LastSeenUpdate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    Chat,
    SayCommand,
    MsgIncoming,
    MsgOutgoing,
    EmoteCommand,
    TeamIncoming,
    TeamOutgoing,
}

impl ChatKind {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Chat => "minecraft:chat",
            Self::SayCommand => "minecraft:say_command",
            Self::MsgIncoming => "minecraft:msg_command_incoming",
            Self::MsgOutgoing => "minecraft:msg_command_outgoing",
            Self::EmoteCommand => "minecraft:emote_command",
            Self::TeamIncoming => "minecraft:team_msg_command_incoming",
            Self::TeamOutgoing => "minecraft:team_msg_command_outgoing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedChat {
    pub sender: PlayerId,
    pub sender_name: Component,
    pub index: i32,
    pub signature: MessageSignature,
    pub content: String,
    pub timestamp_ms: i64,
    pub salt: i64,
    pub last_seen: Vec<MessageSignature>,
    pub unsigned_content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSessionKey {
    pub session: uuid::Uuid,
    pub expires_at_ms: i64,
    pub public_key: Vec<u8>,
    pub key_signature: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContainerClick {
    pub container: i32,
    pub state_id: i32,
    pub slot: i16,
    pub button: i8,
    pub input: ClickInput,
    pub changed: Vec<(i16, HashedSlot)>,
    pub carried: HashedSlot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreLoginVerdict {
    Allowed,
    Refused(String),
}

pub enum Inbound<L> {
    PreLogin {
        name: String,
        id: PlayerId,
        address: IpAddr,
        transferred: bool,
        reply: Sender<PreLoginVerdict>,
    },
    Join {
        profile: GameProfile,
        settings: ClientSettings,
        link: L,
        address: IpAddr,
        session: u64,
    },
    Input {
        player: PlayerId,
        input: PlayerInput,
    },
    Leave {
        player: PlayerId,
        session: u64,
    },
    Console(String),
    Management(crate::management::ManagementCall),
    Rcon(crate::rcon::RconCall),
    Reload(Box<crate::reload::ReloadData>),
    StatusPing {
        ping: StatusPing,
        reply: Option<oneshot::Sender<StatusReply>>,
    },
    PluginConnected {
        connection: u64,
        intro: PluginIntro,
        outbox: Box<dyn PluginOutbox>,
    },
    PluginMessage {
        connection: u64,
        message: Box<FromPlugin>,
    },
    PluginDisconnected {
        connection: u64,
    },
    Shutdown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JoinInfo {
    pub entity_id: EntityId,
    pub hardcore: bool,
    pub dimension_names: Vec<Identifier>,
    pub max_players: u32,
    pub view_distance: u8,
    pub simulation_distance: u8,
    pub reduced_debug_info: bool,
    pub enable_respawn_screen: bool,
    pub do_limited_crafting: bool,
    pub spawn: SpawnInfo,
    pub enforces_secure_chat: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpawnInfo {
    pub dimension: Dimension,
    pub hashed_seed: i64,
    pub game_mode: GameMode,
    pub previous_game_mode: Option<GameMode>,
    pub is_debug: bool,
    pub is_flat: bool,
    pub death_location: Option<(Identifier, BlockPos)>,
    pub portal_cooldown: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GameEvent {
    NoRespawnBlockAvailable,
    StartRaining,
    StopRaining,
    ChangeGameMode(GameMode),
    WinGame,
    DemoEvent,
    ArrowHitPlayer,
    RainLevelChange(f32),
    ThunderLevelChange(f32),
    PufferFishSting,
    GuardianElderEffect(f32),
    ImmediateRespawn(bool),
    LimitedCrafting(bool),
    LevelChunksLoadStart,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerListEntry {
    pub profile: GameProfile,
    pub game_mode: GameMode,
    pub latency_ms: i32,
    pub listed: bool,
    pub display_name: Option<Component>,
    pub list_order: i32,
    pub show_hat: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    Player,
    Item,
    FallingBlock,
    Other(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwingStyle {
    None,
    Whack,
    Stab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Animation {
    SwingMainArm,
    SwingOffHand,
    WakeUp,
    CriticalHit,
    MagicCriticalHit,
}

pub use rspigot_domain::entity::Pose;
pub use rspigot_domain::entity::tracker::{DeltaStep, MoveDelta, Movement, PositionPath};
pub use rspigot_domain::menu::{ClickInput, ComponentHasher, HashedItem, HashedSlot};

#[derive(Debug, Clone, PartialEq)]
pub enum MetadataValue {
    Byte(i8),
    VarInt(i32),
    Float(f32),
    Pose(Pose),
    OptionalComponent(Option<Component>),
    Component(Component),
    Boolean(bool),
    Item(Slot),
    BlockPos(BlockPos),
    OptionalBlockPos(Option<BlockPos>),
    Particle(rspigot_domain::entity::ParticleSetting),
    Particles(Vec<rspigot_domain::entity::ParticleSetting>),
    Variant(VariantKind, u32),
    Long(i64),
    Direction(u8),
    State(StateKind, i32),
    OptionalUnsignedInt(Option<u32>),
    OptionalEntity(Option<uuid::Uuid>),
    OptionalBlockState(Option<u32>),
    VillagerData {
        kind: u32,
        profession: u32,
        level: i32,
    },
    Rotations(f32, f32, f32),
    PaintingVariant(u32),
    Vector3([f32; 3]),
    Quaternion([f32; 4]),
    BlockState(u32),
    Profile(rspigot_nbt::Tag),
}

pub use rspigot_domain::entity::{StateKind, VariantKind};
pub use rspigot_domain::particle::Particle;

#[derive(Debug, Clone, PartialEq)]
pub struct MetadataEntry {
    pub index: u8,
    pub value: MetadataValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipmentSlot {
    MainHand,
    OffHand,
    Feet,
    Legs,
    Chest,
    Head,
    Body,
    Saddle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityStatus {
    Death,
    Poof,
    EquipmentBreak(EquipmentSlot),
    Event(i8),
}

pub use rspigot_entities::SoundSource;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Abilities {
    pub invulnerable: bool,
    pub flying: bool,
    pub may_fly: bool,
    pub instant_build: bool,
    pub fly_speed: f32,
    pub walk_speed: f32,
}

pub type CriterionProgress = Vec<(&'static str, Option<i64>)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookStack {
    pub item: rspigot_items::ItemId,
    pub count: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BookSlot {
    Empty,
    AnyFuel,
    WithAnyPotion(Box<BookSlot>),
    OnlyWithComponent {
        source: Box<BookSlot>,
        component: &'static str,
    },
    Item(rspigot_items::ItemId),
    Stack(BookStack),
    Set(rspigot_items::ItemSet),
    Dyed {
        dye: Box<BookSlot>,
        target: Box<BookSlot>,
    },
    SmithingTrim {
        base: Box<BookSlot>,
        material: Box<BookSlot>,
        pattern: &'static str,
    },
    WithRemainder {
        input: Box<BookSlot>,
        remainder: Box<BookSlot>,
    },
    Composite(Vec<BookSlot>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum BookDisplay {
    ShapelessSlots {
        ingredients: Vec<BookSlot>,
        result: BookSlot,
        station: rspigot_items::ItemId,
    },
    ShapedSlots {
        width: u8,
        height: u8,
        ingredients: Vec<BookSlot>,
        result: BookSlot,
        station: rspigot_items::ItemId,
    },
    Stonecutter {
        input: BookSlot,
        result: BookSlot,
        station: rspigot_items::ItemId,
    },
    Smithing {
        template: BookSlot,
        base: BookSlot,
        addition: BookSlot,
        result: BookSlot,
        station: rspigot_items::ItemId,
    },
    Shapeless {
        ingredients: Vec<rspigot_items::ItemSet>,
        result: BookStack,
        station: rspigot_items::ItemId,
    },
    Shaped {
        width: u8,
        height: u8,
        cells: Vec<Option<rspigot_items::ItemSet>>,
        result: BookStack,
        station: rspigot_items::ItemId,
    },
    Furnace {
        ingredient: rspigot_items::ItemSet,
        result: BookStack,
        station: rspigot_items::ItemId,
        duration: u16,
        experience: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct BookEntry {
    pub display_id: i32,
    pub display: BookDisplay,
    pub group: i32,
    pub category: i32,
    pub requirements: Vec<rspigot_items::ItemSet>,
    pub notify: bool,
    pub highlight: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinecartStep {
    pub position: Vec3,
    pub movement: Vec3,
    pub rotation: Rotation,
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClientEvent {
    Join(Box<JoinInfo>),
    Respawn {
        spawn: SpawnInfo,
        keep_data: u8,
    },
    Difficulty {
        difficulty: Difficulty,
        locked: bool,
    },
    Abilities(Abilities),
    HeldSlot(u8),
    RecipeSync,
    UpdateTags,
    Advancements {
        reset: bool,
        added: Vec<&'static rspigot_data::advancements::Advancement>,
        removed: Vec<&'static str>,
        progress: Vec<(&'static str, CriterionProgress)>,
        show: bool,
    },
    SelectAdvancementsTab(Option<&'static str>),
    RecipeBookSettings(crate::recipe_book::RecipeBookSettings),
    RecipeBookAdd {
        entries: Vec<BookEntry>,
        replace: bool,
    },
    RecipeBookRemove(Vec<i32>),
    GhostRecipe {
        window: i32,
        display: BookDisplay,
    },
    Stats(Vec<(i32, i32, i32)>),
    SpawnPosition {
        dimension: Identifier,
        pos: BlockPos,
        yaw: f32,
        pitch: f32,
    },
    Teleport {
        id: i32,
        position: Vec3,
        rotation: Rotation,
    },
    ChunkBatchStart,
    Chunk {
        dimension: Identifier,
        chunk: Arc<ChunkColumn>,
    },
    ChunkBatchFinished {
        count: u32,
    },
    ForgetChunk(ChunkPos),
    CenterChunk(ChunkPos),
    ViewDistance(u8),
    SimulationDistance(u8),
    BlockUpdate {
        pos: BlockPos,
        state: BlockStateId,
    },
    OpenSignEditor {
        pos: BlockPos,
        front: bool,
    },
    BlockEntityUpdate {
        pos: BlockPos,
        kind: &'static str,
        data: rspigot_nbt::Compound,
    },
    BlockEvent {
        pos: BlockPos,
        action: u8,
        data: u8,
        block: u16,
    },
    BlockChangedAck(i32),
    BlockDestruction {
        entity: EntityId,
        pos: BlockPos,
        stage: i8,
    },
    GameEvent(GameEvent),
    Time {
        game_time: i64,
        day_time: i64,
        advance_time: bool,
        clock: &'static str,
        rate: f32,
        partial_tick: f32,
    },
    SystemChat {
        message: Component,
        overlay: bool,
    },
    BossEvent {
        id: uuid::Uuid,
        update: rspigot_domain::boss_event::BossUpdate,
    },
    Scoreboard(Box<rspigot_domain::scoreboard::ScoreboardMessage>),
    PlayerChat {
        sender: PlayerId,
        sender_name: Component,
        message: String,
    },
    SignedChat(std::sync::Arc<SignedChat>),
    ChatMessage {
        chat_type: ChatKind,
        sender_name: Component,
        target_name: Option<Component>,
        message: Component,
    },
    PostEffects(Vec<rspigot_domain::Identifier>),
    TrackedWaypoint(Box<crate::waypoints::WaypointPacket>),
    DeleteChat {
        signature: MessageSignature,
    },
    ChatSessions(Vec<(PlayerId, ChatSessionKey)>),
    ShowDialog(Box<rspigot_domain::dialog::Dialog>),
    ShowDialogRegistry(String),
    ShowDialogInline(Box<rspigot_nbt::Tag>),
    ClearDialog,
    PlayerInfo(Vec<PlayerListEntry>),
    PlayerInfoGameMode {
        player: PlayerId,
        game_mode: GameMode,
    },
    PlayerInfoHat {
        player: PlayerId,
        show_hat: bool,
    },
    PlayerInfoRemove(Vec<PlayerId>),
    PlayerInfoLatency(Vec<(PlayerId, i32)>),
    ServerData {
        motd: Component,
        icon: Option<Vec<u8>>,
    },
    TabList {
        header: Component,
        footer: Component,
    },
    TitleText(Component),
    SubtitleText(Component),
    TitleTimes {
        fade_in: i32,
        stay: i32,
        fade_out: i32,
    },
    ClearTitles {
        reset: bool,
    },
    SpawnEntity {
        entity: EntityId,
        uuid: uuid::Uuid,
        kind: EntityKind,
        position: Vec3,
        rotation: Rotation,
        head_yaw: f32,
        data: i32,
        velocity: Vec3,
    },
    EntityMoved {
        entity: EntityId,
        from: Vec3,
        to: Vec3,
        rotation: Option<Rotation>,
        on_ground: bool,
    },
    EntityMove {
        entity: EntityId,
        movement: Movement,
    },
    BundleDelimiter,
    TagQuery {
        transaction: i32,
        tag: Option<rspigot_nbt::Compound>,
    },
    EntityHeadRotation {
        entity: EntityId,
        yaw: f32,
    },
    EntityVelocity {
        entity: EntityId,
        velocity: Vec3,
    },
    EntityAnimation {
        entity: EntityId,
        animation: Animation,
    },
    EntityMetadata {
        entity: EntityId,
        kind: EntityKind,
        entries: Vec<MetadataEntry>,
    },
    EntityEquipment {
        entity: EntityId,
        slots: Vec<(EquipmentSlot, Slot)>,
    },
    RemoveEntities(Vec<EntityId>),
    Passengers {
        vehicle: EntityId,
        passengers: Vec<EntityId>,
    },
    EntityLink {
        entity: EntityId,
        holder: Option<EntityId>,
    },
    InventoryContent {
        state_id: i32,
        slots: Vec<Slot>,
        carried: Slot,
    },
    OpenScreen {
        window: i32,
        menu: i32,
        title: Component,
    },
    OpenMountScreen {
        window: i32,
        columns: i32,
        entity: EntityId,
    },
    MerchantOffers {
        window: i32,
        offers: Vec<rspigot_domain::entity::trading::MerchantOffer>,
        level: i32,
        xp: i32,
        show_progress: bool,
        can_restock: bool,
    },
    ContainerContent {
        window: i32,
        state_id: i32,
        slots: Vec<Slot>,
        carried: Slot,
    },
    ContainerSlot {
        window: i32,
        state_id: i32,
        slot: i16,
        stack: Slot,
    },
    ContainerData {
        window: i32,
        id: i16,
        value: i16,
    },
    ContainerClose(i32),
    InventorySlot {
        state_id: i32,
        slot: i16,
        stack: Slot,
    },
    CursorItem(Slot),
    PlayerInventorySlot {
        slot: i32,
        stack: Slot,
    },
    Health {
        health: f32,
        food: i32,
        saturation: f32,
    },
    Experience {
        progress: f32,
        level: i32,
        total: i32,
    },
    Cooldown {
        group: String,
        ticks: i32,
    },
    Commands(Arc<CommandTree>),
    CommandSuggestions {
        id: i32,
        start: i32,
        length: i32,
        matches: Vec<String>,
    },
    ItemPickup {
        collected: EntityId,
        collector: EntityId,
        amount: i32,
    },
    OperatorLevel {
        entity: EntityId,
        level: u8,
    },
    EffectApplied {
        entity: EntityId,
        effect: EffectInstance,
        blend: bool,
    },
    EffectRemoved {
        entity: EntityId,
        effect: EffectId,
    },
    Attributes {
        entity: EntityId,
        attributes: Vec<AttributeState>,
    },
    DamageEvent {
        entity: EntityId,
        kind: DamageType,
        cause: Option<EntityId>,
        direct: Option<EntityId>,
        position: Option<Vec3>,
    },
    HurtAnimation {
        entity: EntityId,
        yaw: f32,
    },
    CombatKill {
        player: EntityId,
        message: Component,
    },
    EntityStatus {
        entity: EntityId,
        status: EntityStatus,
    },
    Sound {
        sound: &'static str,
        source: SoundSource,
        position: Vec3,
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    EntitySwing {
        entity: EntityId,
        hand: Hand,
        style: SwingStyle,
        duration: i32,
    },
    Camera(EntityId),
    MoveVehicle {
        position: Vec3,
        velocity: Vec3,
        rotation: Rotation,
    },
    ProjectilePower {
        entity: EntityId,
        power: f64,
    },
    MinecartMove {
        entity: EntityId,
        steps: Vec<MinecartStep>,
    },
    Ping(i32),
    SectionBlocks {
        chunk: ChunkPos,
        section: i32,
        changes: Vec<(BlockPos, BlockStateId)>,
    },
    LightUpdate {
        chunk: ChunkPos,
        light: Box<crate::lighting::LightPatch>,
    },
    EntityTeleport {
        entity: EntityId,
        position: Vec3,
        velocity: Vec3,
        rotation: Rotation,
        on_ground: bool,
    },
    Transfer {
        host: String,
        port: i32,
    },
    ResourcePackPush(crate::client_extras::ResourcePackOffer),
    ResourcePackPop(Option<uuid::Uuid>),
    ServerLinks(Vec<crate::client_extras::ServerLink>),
    StoreCookie {
        key: String,
        payload: Vec<u8>,
    },
    CookieRequest(String),
    ReportDetails(Vec<(String, String)>),
    Reconfigure,
    CustomPayload {
        channel: String,
        data: Vec<u8>,
    },
    Border(rspigot_domain::world_border::BorderView),
    BorderCenter {
        x: f64,
        z: f64,
    },
    BorderSize(f64),
    BorderLerp {
        old_size: f64,
        new_size: f64,
        time: i64,
    },
    BorderWarningDelay(i32),
    BorderWarningDistance(i32),
    TickingState {
        rate: f32,
        frozen: bool,
    },
    TickingStep(i32),
    PlayerRotation {
        yaw: f32,
        pitch: f32,
    },
    NamedSound {
        sound: String,
        source: SoundSource,
        position: Vec3,
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    StopSound {
        source: Option<SoundSource>,
        sound: Option<String>,
    },
    Explode {
        center: Vec3,
        radius: f32,
        block_count: i32,
        knockback: Option<Vec3>,
        large: bool,
        play_sound: bool,
        gust: Option<&'static str>,
    },
    LevelEvent {
        event: i32,
        pos: BlockPos,
        data: i32,
    },
    GlobalLevelEvent {
        event: i32,
        pos: BlockPos,
        data: i32,
    },
    Particle(Particle),
    ChunksBiomes(Vec<Arc<ChunkColumn>>),
    OpenBook(Hand),
    LookAt {
        from: LookAnchor,
        target: Vec3,
        entity: Option<(EntityId, LookAnchor)>,
    },
    EntitySound {
        sound: &'static str,
        source: SoundSource,
        entity: EntityId,
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    CombatEnter,
    CombatEnd {
        duration: i32,
    },
    GameRuleValues(Vec<(String, String)>),
    MapData(rspigot_domain::map_data::MapUpdate),
    Disconnect(Component),
}

impl ClientEvent {
    pub fn system(message: Component) -> Self {
        Self::SystemChat {
            message,
            overlay: false,
        }
    }
}

pub fn stack_count(stack: &Option<ItemStack>) -> u8 {
    stack.as_ref().map_or(0, |s| s.count.get())
}
