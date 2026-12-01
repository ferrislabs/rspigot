use std::path::Path;

use rspigot_proxy_core::ProxyHooks;
use rspigot_proxy_network::Shared;

use crate::config::ProxyFile;

pub fn apply<V, H: ProxyHooks>(
    shared: &Shared<V, H>,
    current: &ProxyFile,
    text: &str,
    root: &Path,
) -> anyhow::Result<(ProxyFile, Vec<&'static str>)> {
    let file = ProxyFile::parse(text)?;
    let live = file.live(root)?;
    shared.reload(live, file.servers.clone(), file.try_order.clone())?;
    let ignored = current.ignored_changes(&file);
    Ok((file, ignored))
}

#[cfg(test)]
mod tests {
    use rspigot_auth::MojangSessionVerifier;
    use rspigot_proxy_core::NoHooks;

    use super::*;
    use crate::config::DEFAULT;

    fn shared(file: &ProxyFile, root: &Path) -> Shared<MojangSessionVerifier, NoHooks> {
        Shared::new(
            file.settings(root).unwrap(),
            file.registry().unwrap(),
            MojangSessionVerifier::new(false),
            NoHooks,
        )
        .unwrap()
    }

    fn root() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("forwarding.secret"), "s").unwrap();
        dir
    }

    #[test]
    fn a_reload_applies_the_motd_slots_try_and_forced_hosts() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        let text = DEFAULT
            .replace("An rspigot proxy", "Reloaded")
            .replace("max_players = 100", "max_players = 7")
            .replace("try = [\"lobby\"]", "try = [\"game\", \"lobby\"]")
            .replace(
                "lobby = \"127.0.0.1:25566\"",
                "lobby = \"127.0.0.1:25566\"\ngame = \"127.0.0.1:25567\"",
            )
            .replace(
                "[forced_hosts]\n",
                "[forced_hosts]\n\"game.test\" = [\"game\"]\n",
            );
        let (next, ignored) = apply(&shared, &file, &text, dir.path()).unwrap();
        let live = shared.live();
        assert_eq!(live.motd, "Reloaded");
        assert_eq!(live.max_players, 7);
        assert_eq!(
            live.forced_hosts.servers_for("game.test"),
            Some(&["game".to_owned()][..])
        );
        let names: Vec<String> = shared
            .state()
            .registry
            .join_candidates()
            .into_iter()
            .map(|server| server.name)
            .collect();
        assert_eq!(names, ["game", "lobby"]);
        assert!(ignored.is_empty());
        assert_eq!(next.max_players, 7);
    }

    #[test]
    fn changing_bind_or_online_mode_is_reported_and_not_applied() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        let text = DEFAULT
            .replace("0.0.0.0:25565", "0.0.0.0:1")
            .replace("online_mode = true", "online_mode = false")
            .replace("max_players = 100", "max_players = 5");
        let (_, ignored) = apply(&shared, &file, &text, dir.path()).unwrap();
        assert_eq!(ignored, ["bind", "online_mode"]);
        assert_eq!(shared.live().max_players, 5);
    }

    #[test]
    fn changing_the_shutdown_settings_is_reported_and_not_applied() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        let text = DEFAULT
            .replace("come back in a moment.", "later.")
            .replace("shutdown_timeout_secs = 10", "shutdown_timeout_secs = 3");
        let (_, ignored) = apply(&shared, &file, &text, dir.path()).unwrap();
        assert_eq!(ignored, ["shutdown_message", "shutdown_timeout_secs"]);
    }

    #[test]
    fn an_invalid_text_is_an_error_and_changes_nothing() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        let broken = DEFAULT.replace("max_players = 100", "max_players = 5");
        let unknown_try = broken.replace("try = [\"lobby\"]", "try = [\"nope\"]");
        assert!(apply(&shared, &file, &unknown_try, dir.path()).is_err());
        assert!(apply(&shared, &file, "not toml [", dir.path()).is_err());
        assert_eq!(shared.live().max_players, 100);
        assert_eq!(shared.live().motd, "An rspigot proxy");
    }
}
