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
    let live = file.live_with_connection(root)?;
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
    fn changing_the_bind_is_reported_and_not_applied_while_online_mode_is() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        let text = DEFAULT
            .replace("0.0.0.0:25565", "0.0.0.0:1")
            .replace("online_mode = true", "online_mode = false")
            .replace("max_players = 100", "max_players = 5");
        let (_, ignored) = apply(&shared, &file, &text, dir.path()).unwrap();
        assert_eq!(ignored, ["bind"]);
        assert_eq!(shared.live().max_players, 5);
        assert!(!shared.connection().online_mode);
    }

    #[test]
    fn changing_the_shutdown_settings_is_applied() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        let text = DEFAULT
            .replace("come back in a moment.", "later.")
            .replace("shutdown_timeout_secs = 10", "shutdown_timeout_secs = 3");
        let (_, ignored) = apply(&shared, &file, &text, dir.path()).unwrap();
        assert!(ignored.is_empty());
        let live = shared.live();
        assert_eq!(live.shutdown_message, "The proxy is restarting, later.");
        assert_eq!(live.shutdown_timeout, std::time::Duration::from_secs(3));
    }

    #[test]
    fn a_reload_applies_the_secret_timeouts_compression_and_transfer_target() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        std::fs::write(dir.path().join("forwarding.secret"), "rotated\n").unwrap();
        let text = DEFAULT
            .replace("login_timeout_secs = 30", "login_timeout_secs = 11")
            .replace("connect_timeout_secs = 5", "connect_timeout_secs = 2")
            .replace("read_timeout_secs = 30", "read_timeout_secs = 9")
            .replace("compression_threshold = 256", "compression_threshold = -1")
            .replace("compression_level = 6", "compression_level = 3")
            .replace("proxy_protocol = false", "proxy_protocol = true")
            .replace(
                "shutdown_transfer = \"\"",
                "shutdown_transfer = \"other.example.com:25565\"",
            );
        let (_, ignored) = apply(&shared, &file, &text, dir.path()).unwrap();
        assert!(ignored.is_empty());
        let connection = shared.connection();
        assert_eq!(connection.forwarding_secret, b"rotated");
        assert_eq!(connection.login_timeout, std::time::Duration::from_secs(11));
        assert_eq!(
            connection.connect_timeout,
            std::time::Duration::from_secs(2)
        );
        assert_eq!(connection.read_timeout, std::time::Duration::from_secs(9));
        assert_eq!(connection.compression_threshold, None);
        assert_eq!(connection.compression_level, 3);
        assert!(connection.proxy_protocol);
        assert_eq!(
            shared.live().shutdown_transfer.as_ref().map(|t| t.port),
            Some(25565)
        );
    }

    #[test]
    fn the_settings_that_need_a_restart_are_named() {
        let dir = root();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let shared = shared(&file, dir.path());
        let text = DEFAULT
            .replace("max_connections = 4096", "max_connections = 8")
            .replace("glist = true", "glist = false")
            .replace("bind = \"127.0.0.1:9100\"", "bind = \"127.0.0.1:9101\"")
            .replace("decide_timeout_ms = 1000", "decide_timeout_ms = 5");
        let (_, ignored) = apply(&shared, &file, &text, dir.path()).unwrap();
        assert_eq!(
            ignored,
            ["max_connections", "commands", "plugins", "metrics"]
        );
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
