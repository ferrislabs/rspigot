use rspigot_domain::player::PlayerId;

#[derive(Debug, Clone, PartialEq, Eq)]
struct NodeGrant {
    connection: u64,
    player: PlayerId,
    node: String,
    value: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GroupGrant {
    connection: u64,
    player: PlayerId,
    group: String,
}

#[derive(Debug, Default)]
pub(crate) struct Attachments {
    nodes: Vec<NodeGrant>,
    groups: Vec<GroupGrant>,
    epoch: u64,
}

impl Attachments {
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    pub(crate) fn set(&mut self, connection: u64, player: PlayerId, node: &str, value: bool) {
        let unchanged = self
            .nodes
            .iter()
            .rev()
            .find(|grant| grant.player == player)
            .is_some_and(|grant| {
                grant.connection == connection && grant.node == node && grant.value == value
            });
        if unchanged {
            return;
        }
        self.unset(connection, player, node);
        self.nodes.push(NodeGrant {
            connection,
            player,
            node: node.to_owned(),
            value,
        });
        self.epoch += 1;
    }

    pub(crate) fn unset(&mut self, connection: u64, player: PlayerId, node: &str) {
        let before = self.nodes.len();
        self.nodes.retain(|grant| {
            !(grant.connection == connection && grant.player == player && grant.node == node)
        });
        if before != self.nodes.len() {
            self.epoch += 1;
        }
    }

    pub(crate) fn add_group(&mut self, connection: u64, player: PlayerId, group: &str) {
        let unchanged = self
            .groups
            .iter()
            .rev()
            .find(|grant| grant.player == player)
            .is_some_and(|grant| grant.connection == connection && grant.group == group);
        if unchanged {
            return;
        }
        self.remove_group(connection, player, group);
        self.groups.push(GroupGrant {
            connection,
            player,
            group: group.to_owned(),
        });
        self.epoch += 1;
    }

    pub(crate) fn remove_group(&mut self, connection: u64, player: PlayerId, group: &str) {
        let before = self.groups.len();
        self.groups.retain(|grant| {
            !(grant.connection == connection && grant.player == player && grant.group == group)
        });
        if before != self.groups.len() {
            self.epoch += 1;
        }
    }

    pub(crate) fn forget_player(&mut self, player: PlayerId) {
        let before = self.nodes.len() + self.groups.len();
        self.nodes.retain(|grant| grant.player != player);
        self.groups.retain(|grant| grant.player != player);
        if before != self.nodes.len() + self.groups.len() {
            self.epoch += 1;
        }
    }

    pub(crate) fn forget_plugin(&mut self, connection: u64) -> bool {
        let before = self.nodes.len() + self.groups.len();
        self.nodes.retain(|grant| grant.connection != connection);
        self.groups.retain(|grant| grant.connection != connection);
        let changed = before != self.nodes.len() + self.groups.len();
        if changed {
            self.epoch += 1;
        }
        changed
    }

    pub(crate) fn groups_of(&self, player: PlayerId) -> Vec<&str> {
        self.groups
            .iter()
            .filter(|grant| grant.player == player)
            .map(|grant| grant.group.as_str())
            .collect()
    }

    pub(crate) fn nodes_of(&self, player: PlayerId) -> impl Iterator<Item = String> + '_ {
        self.nodes
            .iter()
            .filter(move |grant| grant.player == player)
            .map(|grant| {
                if grant.value {
                    grant.node.clone()
                } else {
                    format!("-{}", grant.node)
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steve() -> PlayerId {
        PlayerId::offline("Steve")
    }

    #[test]
    fn a_second_set_replaces_the_first_of_the_same_plugin() {
        let mut grants = Attachments::default();
        grants.set(1, steve(), "kit.use", false);
        grants.set(1, steve(), "kit.use", true);
        assert_eq!(grants.nodes_of(steve()).collect::<Vec<_>>(), ["kit.use"]);
    }

    #[test]
    fn two_plugins_keep_their_own_entries() {
        let mut grants = Attachments::default();
        grants.set(1, steve(), "kit.use", true);
        grants.set(2, steve(), "kit.use", false);
        grants.unset(2, steve(), "kit.use");
        assert_eq!(grants.nodes_of(steve()).collect::<Vec<_>>(), ["kit.use"]);
    }

    #[test]
    fn a_plugin_leaving_drops_its_nodes_and_groups_only() {
        let mut grants = Attachments::default();
        grants.set(1, steve(), "a", true);
        grants.add_group(1, steve(), "vip");
        grants.set(2, steve(), "b", true);
        assert!(grants.forget_plugin(1));
        assert!(!grants.forget_plugin(1));
        assert_eq!(grants.nodes_of(steve()).collect::<Vec<_>>(), ["b"]);
        assert!(grants.groups_of(steve()).is_empty());
    }

    #[test]
    fn every_mutating_method_raises_the_epoch_when_it_changes_something() {
        let mut grants = Attachments::default();
        let mut last = grants.epoch();
        let mut raised = |grants: &Attachments| {
            let now = grants.epoch();
            let up = now > last;
            last = now;
            up
        };
        grants.set(1, steve(), "a", true);
        assert!(raised(&grants));
        grants.unset(1, steve(), "a");
        assert!(raised(&grants));
        grants.add_group(1, steve(), "vip");
        assert!(raised(&grants));
        grants.remove_group(1, steve(), "vip");
        assert!(raised(&grants));
        grants.set(1, steve(), "a", true);
        grants.add_group(1, steve(), "vip");
        raised(&grants);
        grants.forget_player(steve());
        assert!(raised(&grants));
        grants.set(1, steve(), "a", true);
        raised(&grants);
        assert!(grants.forget_plugin(1));
        assert!(raised(&grants));
    }

    #[test]
    fn a_call_that_changes_nothing_leaves_the_epoch_alone() {
        let mut grants = Attachments::default();
        grants.forget_player(steve());
        grants.forget_plugin(9);
        grants.unset(1, steve(), "a");
        grants.remove_group(1, steve(), "vip");
        assert_eq!(grants.epoch(), 0);
        grants.set(1, steve(), "a", true);
        grants.add_group(1, steve(), "vip");
        let seen = grants.epoch();
        grants.set(1, steve(), "a", true);
        grants.add_group(1, steve(), "vip");
        grants.forget_player(PlayerId::offline("Alex"));
        assert_eq!(grants.epoch(), seen);
    }

    #[test]
    fn a_repeated_set_that_changes_the_order_raises_the_epoch() {
        let mut grants = Attachments::default();
        grants.set(1, steve(), "a", true);
        grants.set(1, steve(), "b", true);
        let seen = grants.epoch();
        grants.set(1, steve(), "a", true);
        assert!(grants.epoch() > seen);
        assert_eq!(grants.nodes_of(steve()).collect::<Vec<_>>(), ["b", "a"]);
    }

    #[test]
    fn a_negation_is_written_with_a_dash() {
        let mut grants = Attachments::default();
        grants.set(1, steve(), "kit.ban", false);
        assert_eq!(grants.nodes_of(steve()).collect::<Vec<_>>(), ["-kit.ban"]);
    }
}
