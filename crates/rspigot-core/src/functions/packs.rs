use std::sync::{PoisonError, RwLock};

use crate::ports::PackContents;

pub const VANILLA_PACK: &str = "vanilla";
pub const BUILT_IN_PREFIX: &str = "built_in/";
pub const VANILLA_FEATURE: &str = "minecraft:vanilla";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltInPack {
    pub id: &'static str,
    pub flag: &'static str,
    pub unsupported: Option<&'static str>,
}

pub const BUILT_IN_PACKS: [BuiltInPack; 3] = [
    BuiltInPack {
        id: "minecart_improvements",
        flag: "minecraft:minecart_improvements",
        unsupported: Some("the improved minecart movement it turns on is not implemented"),
    },
    BuiltInPack {
        id: "redstone_experiments",
        flag: "minecraft:redstone_experiments",
        unsupported: Some("the redstone experiments it turns on are not implemented"),
    },
    BuiltInPack {
        id: "trade_rebalance",
        flag: "minecraft:trade_rebalance",
        unsupported: None,
    },
];

pub fn built_in_pack(id: &str) -> Option<&'static BuiltInPack> {
    BUILT_IN_PACKS.iter().find(|pack| pack.id == id)
}

static FEATURES: RwLock<Vec<String>> = RwLock::new(Vec::new());

pub fn publish_features(features: Vec<String>) {
    *FEATURES.write().unwrap_or_else(PoisonError::into_inner) = features;
}

pub fn enabled_features() -> Vec<String> {
    let published = FEATURES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if published.is_empty() {
        vec![VANILLA_FEATURE.to_owned()]
    } else {
        published
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DataPackLists {
    pub enabled: Vec<String>,
    pub disabled: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackSource {
    BuiltIn,
    Feature,
    World,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInfo {
    pub id: String,
    pub description: String,
    pub source: PackSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    First,
    Last,
    Before(String),
    After(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackProblem {
    Unknown(String),
    AlreadyEnabled(String),
    NotEnabled(String),
    MissingFeatures { pack: String, missing: Vec<String> },
    FeatureStillEnabled(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRefusal {
    pub pack: String,
    pub flag: &'static str,
    pub reason: &'static str,
}

impl PackRefusal {
    pub fn message(&self) -> String {
        format!(
            "Data pack {} was not enabled: its feature flag {} would promise behaviour this server lacks, because {}",
            self.pack, self.flag, self.reason
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packs {
    available: Vec<PackInfo>,
    enabled: Vec<String>,
    foreign: DataPackLists,
    refused: Vec<PackRefusal>,
}

impl Default for Packs {
    fn default() -> Self {
        Self::discover(&[], None)
    }
}

pub fn folder_pack_id(name: &str) -> String {
    match name.strip_prefix(BUILT_IN_PREFIX) {
        Some(id) => id.to_owned(),
        None => format!("file/{name}"),
    }
}

pub fn built_in_contents_name(id: &str) -> String {
    format!("{BUILT_IN_PREFIX}{id}")
}

impl Packs {
    pub fn discover(contents: &[PackContents], lists: Option<&DataPackLists>) -> Self {
        let mut available = vec![PackInfo {
            id: VANILLA_PACK.to_owned(),
            description: String::new(),
            source: PackSource::BuiltIn,
        }];
        for built_in in &BUILT_IN_PACKS {
            available.push(PackInfo {
                id: built_in.id.to_owned(),
                description: String::new(),
                source: PackSource::Feature,
            });
        }
        for pack in contents
            .iter()
            .filter(|pack| !pack.name.starts_with(BUILT_IN_PREFIX))
        {
            available.push(PackInfo {
                id: folder_pack_id(&pack.name),
                description: pack.meta.description.clone(),
                source: PackSource::World,
            });
        }
        let known = |id: &str| available.iter().any(|pack| pack.id == id);
        let mut enabled = vec![VANILLA_PACK.to_owned()];
        let mut refused = Vec::new();
        if let Some(lists) = lists {
            for id in &lists.enabled {
                if !known(id) || enabled.contains(id) {
                    continue;
                }
                let unsupported = built_in_pack(id)
                    .and_then(|built_in| built_in.unsupported.map(|reason| (built_in, reason)));
                match unsupported {
                    Some((built_in, reason)) => {
                        let refusal = PackRefusal {
                            pack: id.clone(),
                            flag: built_in.flag,
                            reason,
                        };
                        tracing::warn!("{}", refusal.message());
                        refused.push(refusal);
                    }
                    None => enabled.push(id.clone()),
                }
            }
        }
        for pack in available
            .iter()
            .filter(|pack| pack.source == PackSource::World)
        {
            let listed = lists.is_some_and(|lists| lists.disabled.contains(&pack.id));
            if !listed && !enabled.contains(&pack.id) {
                enabled.push(pack.id.clone());
            }
        }
        let foreign = lists.map_or_else(DataPackLists::default, |lists| {
            let foreign = |names: &[String]| {
                names
                    .iter()
                    .filter(|id| !id.starts_with("file/") && !known(id))
                    .cloned()
                    .collect()
            };
            DataPackLists {
                enabled: foreign(&lists.enabled),
                disabled: foreign(&lists.disabled),
            }
        });
        Self {
            available,
            enabled,
            foreign,
            refused,
        }
    }

    pub fn rediscover(&self, contents: &[PackContents]) -> Self {
        let lists = DataPackLists {
            enabled: self
                .enabled
                .iter()
                .chain(&self.foreign.enabled)
                .cloned()
                .collect(),
            disabled: contents
                .iter()
                .filter(|pack| !pack.name.starts_with(BUILT_IN_PREFIX))
                .map(|pack| folder_pack_id(&pack.name))
                .filter(|id| !self.is_enabled(id))
                .chain(self.foreign.disabled.iter().cloned())
                .collect(),
        };
        Self::discover(contents, Some(&lists))
    }

    pub fn available(&self) -> &[PackInfo] {
        &self.available
    }

    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    pub fn info(&self, id: &str) -> Option<&PackInfo> {
        self.available.iter().find(|pack| pack.id == id)
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled.iter().any(|enabled| enabled == id)
    }

    pub fn disabled(&self) -> impl Iterator<Item = &PackInfo> {
        self.available
            .iter()
            .filter(|pack| !self.is_enabled(&pack.id) && pack.source != PackSource::Feature)
    }

    pub fn refused(&self) -> &[PackRefusal] {
        &self.refused
    }

    pub fn features(&self) -> Vec<String> {
        let mut features = vec![VANILLA_FEATURE.to_owned()];
        for id in &self.enabled {
            if let Some(built_in) = built_in_pack(id) {
                features.push(built_in.flag.to_owned());
            }
        }
        features
    }

    pub fn lists(&self) -> DataPackLists {
        DataPackLists {
            enabled: self
                .enabled
                .iter()
                .chain(&self.foreign.enabled)
                .cloned()
                .collect(),
            disabled: self
                .disabled()
                .map(|pack| pack.id.clone())
                .chain(self.foreign.disabled.iter().cloned())
                .collect(),
        }
    }

    pub fn enable(&mut self, id: &str, placement: &Placement) -> Result<(), PackProblem> {
        if self.info(id).is_none() {
            return Err(PackProblem::Unknown(id.to_owned()));
        }
        if self.is_enabled(id) {
            return Err(PackProblem::AlreadyEnabled(id.to_owned()));
        }
        if let Some(built_in) = built_in_pack(id) {
            return Err(PackProblem::MissingFeatures {
                pack: id.to_owned(),
                missing: vec![built_in.flag.to_owned()],
            });
        }
        let index = match placement {
            Placement::First => 0,
            Placement::Last => self.enabled.len(),
            Placement::Before(other) => self.position_of(other)?,
            Placement::After(other) => self.position_of(other)? + 1,
        };
        self.enabled.insert(index, id.to_owned());
        Ok(())
    }

    pub fn disable(&mut self, id: &str) -> Result<(), PackProblem> {
        if self.info(id).is_none() {
            return Err(PackProblem::Unknown(id.to_owned()));
        }
        if id == VANILLA_PACK || !self.is_enabled(id) {
            return Err(PackProblem::NotEnabled(id.to_owned()));
        }
        if built_in_pack(id).is_some() {
            return Err(PackProblem::FeatureStillEnabled(id.to_owned()));
        }
        self.enabled.retain(|enabled| enabled != id);
        Ok(())
    }

    fn position_of(&self, id: &str) -> Result<usize, PackProblem> {
        self.enabled
            .iter()
            .position(|enabled| enabled == id)
            .ok_or_else(|| PackProblem::Unknown(id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::PackMeta;

    fn pack(name: &str) -> PackContents {
        PackContents {
            name: name.to_owned(),
            meta: PackMeta::default(),
            functions: Vec::new(),
            function_tags: Vec::new(),
            ..PackContents::default()
        }
    }

    fn ids(packs: &Packs) -> Vec<&str> {
        packs.enabled().iter().map(String::as_str).collect()
    }

    #[test]
    fn new_folders_are_enabled_after_vanilla_in_order() {
        let packs = Packs::discover(&[pack("a"), pack("b")], None);
        assert_eq!(ids(&packs), ["vanilla", "file/a", "file/b"]);
        assert_eq!(packs.lists().disabled, Vec::<String>::new());
    }

    #[test]
    fn the_saved_lists_decide_enabled_order_and_disabled_packs() {
        let lists = DataPackLists {
            enabled: vec![
                "vanilla".to_owned(),
                "file/b".to_owned(),
                "file/gone".to_owned(),
            ],
            disabled: vec!["file/a".to_owned()],
        };
        let packs = Packs::discover(&[pack("a"), pack("b"), pack("c")], Some(&lists));
        assert_eq!(ids(&packs), ["vanilla", "file/b", "file/c"]);
        assert_eq!(packs.lists().disabled, ["file/a"]);
    }

    #[test]
    fn built_in_pack_ids_this_server_does_not_know_stay_in_the_lists() {
        let lists = DataPackLists {
            enabled: vec!["vanilla".to_owned(), "minecraft:trade_rebalance".to_owned()],
            disabled: vec![
                "minecraft:redstone_experiments".to_owned(),
                "file/gone".to_owned(),
            ],
        };
        let packs = Packs::discover(&[pack("a")], Some(&lists));
        let kept = packs.lists();
        assert_eq!(
            kept.enabled,
            ["vanilla", "file/a", "minecraft:trade_rebalance"]
        );
        assert_eq!(kept.disabled, ["minecraft:redstone_experiments"]);
        let again = packs.rediscover(&[pack("a")]).lists();
        assert_eq!(again, kept);
    }

    #[test]
    fn enable_places_a_pack_and_disable_removes_it() {
        let lists = DataPackLists {
            enabled: vec!["vanilla".to_owned()],
            disabled: vec![
                "file/a".to_owned(),
                "file/b".to_owned(),
                "file/c".to_owned(),
            ],
        };
        let mut packs = Packs::discover(&[pack("a"), pack("b"), pack("c")], Some(&lists));
        packs.enable("file/a", &Placement::Last).unwrap();
        packs.enable("file/b", &Placement::First).unwrap();
        packs
            .enable("file/c", &Placement::Before("file/a".to_owned()))
            .unwrap();
        assert_eq!(ids(&packs), ["file/b", "vanilla", "file/c", "file/a"]);
        assert_eq!(
            packs.enable("file/a", &Placement::Last),
            Err(PackProblem::AlreadyEnabled("file/a".to_owned()))
        );
        packs.disable("file/c").unwrap();
        assert_eq!(ids(&packs), ["file/b", "vanilla", "file/a"]);
        assert_eq!(packs.lists().disabled, ["file/c"]);
        assert_eq!(
            packs.disable("file/c"),
            Err(PackProblem::NotEnabled("file/c".to_owned()))
        );
        assert_eq!(
            packs.enable("file/zzz", &Placement::Last),
            Err(PackProblem::Unknown("file/zzz".to_owned()))
        );
        assert_eq!(
            packs.disable("vanilla"),
            Err(PackProblem::NotEnabled("vanilla".to_owned()))
        );
    }

    fn lists(enabled: &[&str]) -> DataPackLists {
        DataPackLists {
            enabled: enabled.iter().map(|id| (*id).to_owned()).collect(),
            disabled: Vec::new(),
        }
    }

    #[test]
    fn trade_rebalance_listed_as_initial_is_enabled_with_its_flag() {
        let packs = Packs::discover(&[], Some(&lists(&["vanilla", "trade_rebalance"])));
        assert_eq!(ids(&packs), ["vanilla", "trade_rebalance"]);
        assert_eq!(
            packs.features(),
            ["minecraft:vanilla", "minecraft:trade_rebalance"]
        );
        assert!(packs.refused().is_empty());
    }

    #[test]
    fn packs_whose_flag_promises_missing_behaviour_are_refused_with_a_message() {
        let packs = Packs::discover(
            &[],
            Some(&lists(&[
                "vanilla",
                "minecart_improvements",
                "redstone_experiments",
            ])),
        );
        assert_eq!(ids(&packs), ["vanilla"]);
        let refused = packs.refused();
        assert_eq!(refused.len(), 2);
        assert_eq!(refused[0].flag, "minecraft:minecart_improvements");
        assert!(refused[0].message().contains("minecart_improvements"));
        assert!(refused[0].message().contains("not implemented"));
        assert_eq!(packs.features(), ["minecraft:vanilla"]);
    }

    #[test]
    fn feature_packs_are_never_enabled_automatically_or_enabled_by_command() {
        let mut packs = Packs::discover(&[], None);
        assert_eq!(ids(&packs), ["vanilla"]);
        assert_eq!(
            packs.enable("trade_rebalance", &Placement::Last),
            Err(PackProblem::MissingFeatures {
                pack: "trade_rebalance".to_owned(),
                missing: vec!["minecraft:trade_rebalance".to_owned()],
            })
        );
        assert_eq!(packs.disabled().count(), 0);
    }

    #[test]
    fn an_enabled_feature_pack_cannot_be_disabled_and_survives_a_rediscovery() {
        let mut packs = Packs::discover(&[], Some(&lists(&["vanilla", "trade_rebalance"])));
        assert_eq!(
            packs.disable("trade_rebalance"),
            Err(PackProblem::FeatureStillEnabled(
                "trade_rebalance".to_owned()
            ))
        );
        let again = packs.rediscover(&[]);
        assert_eq!(ids(&again), ["vanilla", "trade_rebalance"]);
    }
}
