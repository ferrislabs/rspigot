use super::library::FunctionLibrary;
use super::packs::publish_features;
use super::packs::{DataPackLists, Packs, folder_pack_id};
use super::schedule::ScheduledEvents;
use crate::pack_data::{PackData, Registries, built_in_contents, built_in_extras};
use crate::ports::{PackContents, PackExtras};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Returned {
    Value(i32),
    Failure,
}

pub const MAX_NESTING: usize = 128;
pub const DEFAULT_COMMAND_LIMIT: u64 = 65_536;

#[derive(Debug, Clone)]
pub struct FunctionRuntime {
    pub depth: usize,
    pub executed: u64,
    pub limit: u64,
    pub aborted: bool,
    pub silent: bool,
    pub logging: bool,
    pub permission_cap: Option<u8>,
    pub returned: Option<Returned>,
}

impl Default for FunctionRuntime {
    fn default() -> Self {
        Self {
            depth: 0,
            executed: 0,
            limit: DEFAULT_COMMAND_LIMIT,
            aborted: false,
            silent: false,
            logging: false,
            permission_cap: None,
            returned: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FunctionState {
    pub library: FunctionLibrary,
    pub packs: Packs,
    pub scheduled: ScheduledEvents,
    pub runtime: FunctionRuntime,
    pub data: PackData,
    contents: Vec<PackContents>,
    extras: Vec<PackExtras>,
}

impl FunctionState {
    pub fn load(mut contents: Vec<PackContents>, lists: Option<&DataPackLists>) -> Self {
        contents.extend(built_in_contents());
        let packs = Packs::discover(&contents, lists);
        let mut state = Self {
            packs,
            contents,
            ..Self::default()
        };
        state.rebuild();
        state
    }

    pub fn reload(&mut self, mut contents: Vec<PackContents>) {
        contents.extend(built_in_contents());
        self.packs = self.packs.rediscover(&contents);
        self.contents = contents;
        self.rebuild();
    }

    pub fn reload_with(&mut self, contents: Vec<PackContents>, mut extras: Vec<PackExtras>) {
        extras.extend(built_in_extras());
        self.extras = extras;
        self.reload(contents);
    }

    pub fn set_extras(&mut self, mut extras: Vec<PackExtras>) {
        extras.extend(built_in_extras());
        self.extras = extras;
        self.rebuild();
    }

    pub fn apply(&mut self, packs: Packs) {
        self.packs = packs;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let enabled: Vec<&PackContents> = self
            .packs
            .enabled()
            .iter()
            .filter_map(|id| {
                self.contents
                    .iter()
                    .find(|pack| &folder_pack_id(&pack.name) == id)
            })
            .collect();
        let enabled_extras: Vec<&PackExtras> = self
            .packs
            .enabled()
            .iter()
            .filter_map(|id| {
                self.extras
                    .iter()
                    .find(|pack| &folder_pack_id(&pack.name) == id)
            })
            .collect();
        self.data = PackData::build(&enabled).with_registries(Registries::build(&enabled_extras));
        self.library = FunctionLibrary::build(enabled);
        self.data.activate();
        self.data.publish();
        publish_features(self.packs.features());
    }
}
