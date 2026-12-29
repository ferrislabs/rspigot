#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncedEntries {
    pub registry: &'static str,
    pub entries: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigPlan {
    pub core_pack_versions: &'static [&'static str],
    pub extra_registries: &'static [SyncedEntries],
    pub extra_entries: &'static [SyncedEntries],
}
