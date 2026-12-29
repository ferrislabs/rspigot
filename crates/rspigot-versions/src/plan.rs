#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncedEntries {
    pub registry: &'static str,
    pub entries: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagEntries {
    Ids(&'static [i32]),
    Names(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtraTag {
    pub name: &'static str,
    pub entries: TagEntries,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtraTags {
    pub registry: &'static str,
    pub tags: &'static [ExtraTag],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncedData {
    pub registry: &'static str,
    pub entry: &'static str,
    pub json: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistryGaps {
    pub skipped_registries: &'static [&'static str],
    pub entries_with_data: &'static [SyncedData],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigPlan {
    pub core_pack_versions: &'static [&'static str],
    pub extra_registries: &'static [SyncedEntries],
    pub extra_entries: &'static [SyncedEntries],
    pub extra_tags: &'static [ExtraTags],
}
