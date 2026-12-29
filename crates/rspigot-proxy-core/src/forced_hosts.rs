use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForcedHosts(BTreeMap<String, Vec<String>>);

impl ForcedHosts {
    pub fn new(map: BTreeMap<String, Vec<String>>) -> Self {
        Self(
            map.into_iter()
                .map(|(host, servers)| (Self::normalize(&host), servers))
                .collect(),
        )
    }

    pub fn servers_for(&self, host: &str) -> Option<&[String]> {
        self.0.get(&Self::normalize(host)).map(Vec::as_slice)
    }

    pub fn normalize(host: &str) -> String {
        let host = host.split(['\0', '?']).next().unwrap_or_default();
        host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase()
    }

    pub fn servers(&self) -> impl Iterator<Item = &str> {
        self.0.values().flatten().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn hosts() -> ForcedHosts {
        ForcedHosts::new(BTreeMap::from([(
            "sw.example.com".to_owned(),
            vec!["sheepwars".to_owned()],
        )]))
    }

    #[test]
    fn a_host_matches_ignoring_case_and_trailing_dot() {
        assert_eq!(
            hosts().servers_for("SW.Example.com."),
            Some(["sheepwars".to_owned()].as_slice())
        );
    }

    #[test]
    fn a_forge_marker_after_nul_is_ignored() {
        assert_eq!(
            hosts().servers_for("sw.example.com\0FML3\0"),
            Some(["sheepwars".to_owned()].as_slice())
        );
    }

    #[test]
    fn a_query_after_the_host_is_ignored() {
        assert_eq!(
            hosts().servers_for("sw.example.com?key=value"),
            hosts().servers_for("sw.example.com")
        );
        assert_eq!(
            ForcedHosts::normalize("SW.example.com.?a=1&b=2"),
            "sw.example.com"
        );
    }

    #[test]
    fn an_unknown_host_has_no_servers() {
        assert_eq!(hosts().servers_for("other.example.com"), None);
    }

    #[test]
    fn keys_are_normalized_and_servers_listed() {
        let hosts = ForcedHosts::new(BTreeMap::from([(
            "GAME.Test.".to_owned(),
            vec!["a".to_owned(), "b".to_owned()],
        )]));
        assert!(hosts.servers_for("game.test").is_some());
        assert_eq!(hosts.servers().collect::<Vec<_>>(), ["a", "b"]);
    }
}
