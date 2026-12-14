use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use base64::Engine;
use rspigot_proxy_core::{AdminCommands, BuiltinCommands, ForcedHosts, ServerRegistry};
use rspigot_proxy_network::{ConnectionSettings, LiveSettings, ProxySettings, TransferTarget};
use serde::Deserialize;

pub const FILE: &str = "proxy.toml";

pub const DEFAULT: &str = r#"bind = "0.0.0.0:25565"
online_mode = true
motd = "An rspigot proxy"
max_players = 100
favicon = "server-icon.png"
forwarding_secret_file = "forwarding.secret"
compression_threshold = 256
compression_level = 6
login_timeout_secs = 30
connect_timeout_secs = 5
read_timeout_secs = 30
max_connections = 4096
login_ratelimit_ms = 4000
login_throttle_limit = 3
max_connections_per_ip = 64
proxy_protocol = false
ping_passthrough = false
failover_on_kick = true
failover_on_unexpected_disconnect = true
shutdown_message = "The proxy is restarting, come back in a moment."
shutdown_timeout_secs = 10
shutdown_transfer = ""
try = ["lobby"]

[servers]
lobby = "127.0.0.1:25566"

[forced_hosts]

[forced_host_motds]

[commands]
server = true
glist = true
send = true

[commands.admin]
end = true
ip = true
alert = true
alertraw = true
find = true
greload = true
perms = true
bungee = true

[plugins]
bind = "127.0.0.1:25579"
token_file = ""
decide_timeout_ms = 1000

[metrics]
bind = "127.0.0.1:9100"
"#;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProxyFile {
    pub bind: String,
    pub online_mode: bool,
    pub motd: String,
    pub max_players: u32,
    #[serde(default)]
    pub favicon: Option<String>,
    pub forwarding_secret_file: String,
    pub compression_threshold: i64,
    pub compression_level: u32,
    pub login_timeout_secs: u64,
    #[serde(default = "default_connect_timeout")]
    pub connect_timeout_secs: u64,
    #[serde(default = "default_shutdown_message")]
    pub shutdown_message: String,
    #[serde(default = "default_shutdown_timeout")]
    pub shutdown_timeout_secs: u64,
    #[serde(default)]
    pub shutdown_transfer: String,
    #[serde(rename = "try")]
    pub try_order: Vec<String>,
    pub servers: BTreeMap<String, String>,
    #[serde(default = "default_read_timeout")]
    pub read_timeout_secs: u64,
    #[serde(default = "default_max_connections")]
    pub max_connections: usize,
    #[serde(default = "default_login_ratelimit")]
    pub login_ratelimit_ms: u64,
    #[serde(default = "default_login_throttle_limit")]
    pub login_throttle_limit: u32,
    #[serde(default = "default_max_connections_per_ip")]
    pub max_connections_per_ip: u32,
    #[serde(default)]
    pub proxy_protocol: bool,
    #[serde(default)]
    pub ping_passthrough: bool,
    #[serde(default)]
    pub forced_host_motds: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub failover_on_kick: bool,
    #[serde(default = "default_true")]
    pub failover_on_unexpected_disconnect: bool,
    #[serde(default)]
    pub forced_hosts: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub commands: CommandsFile,
    #[serde(default)]
    pub plugins: Option<PluginsFile>,
    #[serde(default)]
    pub metrics: Option<MetricsFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricsFile {
    pub bind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandsFile {
    #[serde(default = "default_true")]
    pub server: bool,
    #[serde(default = "default_true")]
    pub glist: bool,
    #[serde(default = "default_true")]
    pub send: bool,
    #[serde(default)]
    pub admin: AdminFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminFile {
    #[serde(default = "default_true")]
    pub end: bool,
    #[serde(default = "default_true")]
    pub ip: bool,
    #[serde(default = "default_true")]
    pub alert: bool,
    #[serde(default = "default_true")]
    pub alertraw: bool,
    #[serde(default = "default_true")]
    pub find: bool,
    #[serde(default = "default_true")]
    pub greload: bool,
    #[serde(default = "default_true")]
    pub perms: bool,
    #[serde(default = "default_true")]
    pub bungee: bool,
}

impl Default for AdminFile {
    fn default() -> Self {
        Self {
            end: true,
            ip: true,
            alert: true,
            alertraw: true,
            find: true,
            greload: true,
            perms: true,
            bungee: true,
        }
    }
}

impl AdminFile {
    pub fn commands(&self) -> AdminCommands {
        AdminCommands {
            end: self.end,
            ip: self.ip,
            alert: self.alert,
            alertraw: self.alertraw,
            find: self.find,
            greload: self.greload,
            perms: self.perms,
            bungee: self.bungee,
        }
    }
}

impl Default for CommandsFile {
    fn default() -> Self {
        Self {
            server: true,
            glist: true,
            send: true,
            admin: AdminFile::default(),
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_read_timeout() -> u64 {
    30
}

const fn default_max_connections() -> usize {
    4096
}

const fn default_login_ratelimit() -> u64 {
    4000
}

const fn default_login_throttle_limit() -> u32 {
    3
}

const fn default_max_connections_per_ip() -> u32 {
    64
}

fn default_shutdown_message() -> String {
    "The proxy is restarting, come back in a moment.".to_owned()
}

const fn default_shutdown_timeout() -> u64 {
    10
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginsFile {
    pub bind: String,
    #[serde(default)]
    pub token_file: String,
    #[serde(default = "default_decide_timeout")]
    pub decide_timeout_ms: u64,
}

impl PluginsFile {
    pub fn token(&self, root: &Path) -> anyhow::Result<Option<String>> {
        if self.token_file.is_empty() {
            return Ok(None);
        }
        let path = root.join(&self.token_file);
        let token = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read the plugin token {}", path.display()))?;
        let token = token.trim();
        if token.is_empty() {
            bail!("the plugin token {} is empty", path.display());
        }
        Ok(Some(token.to_owned()))
    }

    pub fn decide_timeout(&self) -> Duration {
        Duration::from_millis(self.decide_timeout_ms)
    }
}

const fn default_decide_timeout() -> u64 {
    1000
}

const fn default_connect_timeout() -> u64 {
    5
}

impl ProxyFile {
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let file: Self = toml::from_str(text).context("proxy.toml is invalid")?;
        file.registry()?;
        if file.read_timeout_secs == 0 {
            bail!("read_timeout_secs must be at least 1");
        }
        for server in file.forced_hosts.values().flatten() {
            if !file.servers.contains_key(server) {
                bail!("forced_hosts names the unknown server {server}");
            }
        }
        file.transfer_target()?;
        for host in file.forced_host_motds.keys() {
            if !file
                .forced_hosts
                .keys()
                .any(|known| ForcedHosts::normalize(known) == ForcedHosts::normalize(host))
            {
                bail!("forced_host_motds names the host {host} which is not in forced_hosts");
            }
        }
        if file.compression_level > 9 {
            bail!("compression_level must be between 0 and 9");
        }
        Ok(file)
    }

    pub fn transfer_target(&self) -> anyhow::Result<Option<TransferTarget>> {
        let text = self.shutdown_transfer.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let invalid = || format!("shutdown_transfer must be host:port, got {text}");
        let (host, port) = text.rsplit_once(':').with_context(invalid)?;
        let port: u16 = port.parse().with_context(invalid)?;
        if host.is_empty() {
            bail!("{}", invalid());
        }
        Ok(Some(TransferTarget {
            host: host.to_owned(),
            port,
        }))
    }

    pub fn connection(&self, root: &Path) -> anyhow::Result<ConnectionSettings> {
        let secret_path = root.join(&self.forwarding_secret_file);
        let secret = std::fs::read_to_string(&secret_path).with_context(|| {
            format!(
                "cannot read the forwarding secret {}",
                secret_path.display()
            )
        })?;
        let secret = secret.trim();
        if secret.is_empty() {
            bail!("the forwarding secret {} is empty", secret_path.display());
        }
        Ok(ConnectionSettings {
            online_mode: self.online_mode,
            compression_threshold: usize::try_from(self.compression_threshold).ok(),
            compression_level: self.compression_level,
            forwarding_secret: secret.as_bytes().to_vec(),
            login_timeout: Duration::from_secs(self.login_timeout_secs),
            connect_timeout: Duration::from_secs(self.connect_timeout_secs),
            read_timeout: Duration::from_secs(self.read_timeout_secs),
            proxy_protocol: self.proxy_protocol,
        })
    }

    pub fn settings(&self, root: &Path) -> anyhow::Result<ProxySettings> {
        let connection = self.connection(root)?;
        Ok(ProxySettings {
            online_mode: connection.online_mode,
            compression_threshold: connection.compression_threshold,
            compression_level: connection.compression_level,
            forwarding_secret: connection.forwarding_secret.clone(),
            login_timeout: connection.login_timeout,
            connect_timeout: connection.connect_timeout,
            read_timeout: connection.read_timeout,
            proxy_protocol: connection.proxy_protocol,
            max_connections: self.max_connections,
            builtin_commands: BuiltinCommands {
                server: self.commands.server,
                glist: self.commands.glist,
                send: self.commands.send,
            },
            live: self.live_with_connection(root)?,
        })
    }

    pub fn live(&self, root: &Path) -> anyhow::Result<LiveSettings> {
        Ok(LiveSettings {
            motd: self.motd.clone(),
            max_players: self.max_players,
            favicon: self.favicon(root)?,
            login_ratelimit: Duration::from_millis(self.login_ratelimit_ms),
            login_throttle_limit: self.login_throttle_limit,
            max_connections_per_ip: self.max_connections_per_ip,
            failover_on_kick: self.failover_on_kick,
            failover_on_unexpected_disconnect: self.failover_on_unexpected_disconnect,
            forced_hosts: ForcedHosts::new(self.forced_hosts.clone()),
            ping_passthrough: self.ping_passthrough,
            host_motds: self
                .forced_host_motds
                .iter()
                .map(|(host, motd)| (ForcedHosts::normalize(host), motd.clone()))
                .collect(),
            connection: None,
            shutdown_message: self.shutdown_message.clone(),
            shutdown_timeout: Duration::from_secs(self.shutdown_timeout_secs),
            shutdown_transfer: self.transfer_target()?,
        })
    }

    pub fn live_with_connection(&self, root: &Path) -> anyhow::Result<LiveSettings> {
        let mut live = self.live(root)?;
        live.connection = Some(Arc::new(self.connection(root)?));
        Ok(live)
    }

    pub fn ignored_changes(&self, next: &Self) -> Vec<&'static str> {
        let changed = [
            ("bind", self.bind != next.bind),
            (
                "max_connections",
                self.max_connections != next.max_connections,
            ),
            ("commands", self.commands != next.commands),
            ("plugins", self.plugins != next.plugins),
            ("metrics", self.metrics != next.metrics),
        ];
        changed
            .into_iter()
            .filter_map(|(key, differs)| differs.then_some(key))
            .collect()
    }

    pub fn registry(&self) -> anyhow::Result<ServerRegistry> {
        Ok(ServerRegistry::new(
            self.servers.clone(),
            self.try_order.clone(),
        )?)
    }

    fn favicon(&self, root: &Path) -> anyhow::Result<Option<String>> {
        let Some(name) = &self.favicon else {
            return Ok(None);
        };
        let path = root.join(name);
        match std::fs::read(&path) {
            Ok(png) => Ok(Some(format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            ))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use rspigot_proxy_core::{BuiltinCommands, ForcedHosts};

    use super::*;

    #[test]
    fn the_default_file_is_valid_and_points_at_the_lobby() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("forwarding.secret"), "s3cret\n").unwrap();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let settings = file.settings(dir.path()).unwrap();
        let candidates = file.registry().unwrap().join_candidates();
        assert_eq!(candidates[0].address, "127.0.0.1:25566");
        assert_eq!(settings.connect_timeout, Duration::from_secs(5));
        assert_eq!(settings.forwarding_secret, b"s3cret");
        assert_eq!(settings.compression_threshold, Some(256));
        assert!(settings.online_mode);
        assert_eq!(settings.live.favicon, None);
    }

    #[test]
    fn the_default_plugin_host_listens_on_loopback_without_a_token() {
        let dir = tempfile::tempdir().unwrap();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        let plugins = file.plugins.unwrap();
        assert_eq!(plugins.bind, "127.0.0.1:25579");
        assert_eq!(plugins.token(dir.path()).unwrap(), None);
        assert_eq!(plugins.decide_timeout(), Duration::from_secs(1));
        let without = DEFAULT.split("[plugins]").next().unwrap();
        assert!(ProxyFile::parse(without).unwrap().plugins.is_none());
    }

    #[test]
    fn a_plugin_token_file_is_read_and_trimmed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("plugins.token"), "abc\n").unwrap();
        let text = DEFAULT.replace("token_file = \"\"", "token_file = \"plugins.token\"");
        let plugins = ProxyFile::parse(&text).unwrap().plugins.unwrap();
        assert_eq!(plugins.token(dir.path()).unwrap().as_deref(), Some("abc"));
    }

    #[test]
    fn the_default_file_serves_metrics_and_drains_for_ten_seconds() {
        let file = ProxyFile::parse(DEFAULT).unwrap();
        assert_eq!(file.metrics.unwrap().bind, "127.0.0.1:9100");
        assert_eq!(file.shutdown_timeout_secs, 10);
        assert!(file.shutdown_message.contains("restarting"));
    }

    #[test]
    fn shutdown_transfer_is_off_by_default_and_parses_host_and_port() {
        let file = ProxyFile::parse(DEFAULT).unwrap();
        assert_eq!(file.transfer_target().unwrap(), None);
        let text = DEFAULT.replace(
            "shutdown_transfer = \"\"",
            "shutdown_transfer = \"proxy-2.example.com:25570\"",
        );
        let target = ProxyFile::parse(&text).unwrap().transfer_target().unwrap();
        assert_eq!(
            target,
            Some(TransferTarget {
                host: "proxy-2.example.com".to_owned(),
                port: 25570,
            })
        );
        for bad in ["nohost", ":25565", "host:notaport", "host:70000"] {
            let text = DEFAULT.replace(
                "shutdown_transfer = \"\"",
                &format!("shutdown_transfer = \"{bad}\""),
            );
            assert!(ProxyFile::parse(&text).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_negative_threshold_turns_compression_off() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("forwarding.secret"), "s").unwrap();
        let text = DEFAULT.replace("compression_threshold = 256", "compression_threshold = -1");
        let settings = ProxyFile::parse(&text)
            .unwrap()
            .settings(dir.path())
            .unwrap();
        assert_eq!(settings.compression_threshold, None);
    }

    #[test]
    fn try_must_name_known_servers() {
        let text = DEFAULT.replace("try = [\"lobby\"]", "try = [\"hub\"]");
        assert!(ProxyFile::parse(&text).is_err());
        let text = DEFAULT.replace("try = [\"lobby\"]", "try = []");
        assert!(ProxyFile::parse(&text).is_err());
    }

    #[test]
    fn a_missing_or_empty_secret_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = ProxyFile::parse(DEFAULT).unwrap();
        assert!(file.settings(dir.path()).is_err());
        std::fs::write(dir.path().join("forwarding.secret"), "  \n").unwrap();
        assert!(file.settings(dir.path()).is_err());
    }

    #[test]
    fn a_favicon_file_is_sent_as_a_data_url() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("forwarding.secret"), "s").unwrap();
        std::fs::write(dir.path().join("server-icon.png"), [0x89, b'P', b'N', b'G']).unwrap();
        let settings = ProxyFile::parse(DEFAULT)
            .unwrap()
            .settings(dir.path())
            .unwrap();
        assert_eq!(
            settings.live.favicon.as_deref(),
            Some("data:image/png;base64,iVBORw==")
        );
    }

    const NEW_KEYS: [&str; 10] = [
        "max_connections",
        "login_ratelimit_ms",
        "login_throttle_limit",
        "max_connections_per_ip",
        "proxy_protocol",
        "read_timeout_secs",
        "failover_on_kick",
        "failover_on_unexpected_disconnect",
        "[forced_hosts]",
        "[commands]",
    ];

    fn without_new_keys() -> String {
        DEFAULT
            .lines()
            .filter(|line| !NEW_KEYS.iter().any(|key| line.starts_with(key)))
            .filter(|line| !line.starts_with("server = ") && !line.starts_with("glist = "))
            .filter(|line| !line.starts_with("send = "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn check_defaults(text: &str) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("forwarding.secret"), "s").unwrap();
        let file = ProxyFile::parse(text).unwrap();
        let settings = file.settings(dir.path()).unwrap();
        assert_eq!(settings.max_connections, 4096);
        assert_eq!(settings.live.login_ratelimit, Duration::from_millis(4000));
        assert_eq!(settings.live.login_throttle_limit, 3);
        assert_eq!(settings.live.max_connections_per_ip, 64);
        assert!(!settings.proxy_protocol);
        assert_eq!(settings.read_timeout, Duration::from_secs(30));
        assert!(settings.live.failover_on_kick);
        assert!(settings.live.failover_on_unexpected_disconnect);
        assert_eq!(settings.builtin_commands, BuiltinCommands::all());
        assert_eq!(settings.live.forced_hosts, ForcedHosts::default());
    }

    #[test]
    fn the_default_file_carries_the_admission_defaults() {
        for key in NEW_KEYS {
            assert!(DEFAULT.contains(key), "{key}");
        }
        check_defaults(DEFAULT);
    }

    #[test]
    fn a_file_without_the_new_keys_gets_the_same_defaults() {
        let text = without_new_keys();
        assert!(!text.contains("max_connections"));
        assert!(!text.contains("[commands]"));
        check_defaults(&text);
    }

    #[test]
    fn a_forced_host_must_name_a_known_server() {
        let with = |server: &str| {
            DEFAULT.replace(
                "[forced_hosts]\n",
                &format!("[forced_hosts]\n\"game.test\" = [\"{server}\"]\n"),
            )
        };
        assert!(ProxyFile::parse(&with("nope")).is_err());
        let file = ProxyFile::parse(&with("lobby")).unwrap();
        let live = file.live(std::path::Path::new(".")).unwrap();
        assert_eq!(
            live.forced_hosts.servers_for("GAME.test."),
            Some(&["lobby".to_owned()][..])
        );
    }

    #[test]
    fn forced_host_motds_and_passthrough_reach_the_live_settings() {
        let text = DEFAULT
            .replace(
                "[forced_hosts]\n",
                "[forced_hosts]\n\"Game.test\" = [\"lobby\"]\n",
            )
            .replace(
                "[forced_host_motds]\n",
                "[forced_host_motds]\n\"game.TEST.\" = \"Game time\"\n",
            )
            .replace("ping_passthrough = false", "ping_passthrough = true");
        let live = ProxyFile::parse(&text)
            .unwrap()
            .live(std::path::Path::new("."))
            .unwrap();
        assert!(live.ping_passthrough);
        assert_eq!(
            live.host_motds.get("game.test").map(String::as_str),
            Some("Game time")
        );
        let without = DEFAULT.replace(
            "[forced_host_motds]\n",
            "[forced_host_motds]\n\"nowhere.test\" = \"x\"\n",
        );
        assert!(ProxyFile::parse(&without).is_err());
        let defaults = ProxyFile::parse(DEFAULT)
            .unwrap()
            .live(std::path::Path::new("."))
            .unwrap();
        assert!(!defaults.ping_passthrough);
        assert!(defaults.host_motds.is_empty());
    }

    #[test]
    fn a_zero_read_timeout_is_an_error() {
        let text = DEFAULT.replace("read_timeout_secs = 30", "read_timeout_secs = 0");
        assert!(ProxyFile::parse(&text).is_err());
    }

    #[test]
    fn the_admin_commands_are_on_by_default_and_can_be_turned_off() {
        let file = ProxyFile::parse(DEFAULT).unwrap();
        assert_eq!(file.commands.admin.commands(), AdminCommands::all());
        let text = DEFAULT.replace("\nend = true", "\nend = false");
        let file = ProxyFile::parse(&text).unwrap();
        assert!(!file.commands.admin.commands().end);
        assert!(file.commands.admin.commands().ip);
        let without = DEFAULT.replace("[commands.admin]", "[commands.admin]\nbogus = 1");
        assert!(ProxyFile::parse(&without).is_err());
    }

    #[test]
    fn the_commands_section_turns_builtin_commands_off() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("forwarding.secret"), "s").unwrap();
        let text = DEFAULT.replace("glist = true", "glist = false");
        let settings = ProxyFile::parse(&text)
            .unwrap()
            .settings(dir.path())
            .unwrap();
        assert!(settings.builtin_commands.server);
        assert!(!settings.builtin_commands.glist);
        assert!(settings.builtin_commands.send);
    }
}
