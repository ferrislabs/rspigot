use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchSettings {
    pub properties_file: Option<PathBuf>,
    pub bukkit_file: Option<PathBuf>,
    pub spigot_file: Option<PathBuf>,
    pub commands_file: Option<PathBuf>,
    pub overrides: Vec<(&'static str, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Run,
    Print(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub action: Action,
    pub root: PathBuf,
    pub settings: LaunchSettings,
    pub pid_file: Option<PathBuf>,
    pub init_only: bool,
    pub no_console: bool,
    pub safe_mode: bool,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arity {
    Flag,
    Value,
}

#[derive(Debug, Clone, Copy)]
enum Effect {
    Help,
    Version,
    Property(&'static str),
    Root,
    PropertiesFile,
    BukkitFile,
    SpigotFile,
    CommandsFile,
    PidFile,
    InitSettings,
    NoConsole,
    SafeMode,
    Accepted,
    Inert(&'static str),
}

struct Spec {
    names: &'static [&'static str],
    arity: Arity,
    effect: Effect,
}

const NO_PLUGIN_DIRECTORY: &str = "plugins run out of process, there is no plugin directory";
const NO_JAVA_LOGGER: &str = "logging does not go through the Java logger these options set up";
const NO_WORLD_UPGRADE: &str = "there is no world upgrade step";

const SPECS: [Spec; 31] = [
    Spec {
        names: &["-?", "--help"],
        arity: Arity::Flag,
        effect: Effect::Help,
    },
    Spec {
        names: &["-v", "--version"],
        arity: Arity::Flag,
        effect: Effect::Version,
    },
    Spec {
        names: &["-c", "--config"],
        arity: Arity::Value,
        effect: Effect::PropertiesFile,
    },
    Spec {
        names: &["-b", "--bukkit-settings"],
        arity: Arity::Value,
        effect: Effect::BukkitFile,
    },
    Spec {
        names: &["-S", "--spigot-settings"],
        arity: Arity::Value,
        effect: Effect::SpigotFile,
    },
    Spec {
        names: &["-C", "--commands-settings"],
        arity: Arity::Value,
        effect: Effect::CommandsFile,
    },
    Spec {
        names: &["-P", "--plugins"],
        arity: Arity::Value,
        effect: Effect::Inert(NO_PLUGIN_DIRECTORY),
    },
    Spec {
        names: &["-h", "--host", "--server-ip"],
        arity: Arity::Value,
        effect: Effect::Property("server-ip"),
    },
    Spec {
        names: &["-W", "--universe", "--world-container", "--world-dir"],
        arity: Arity::Value,
        effect: Effect::Root,
    },
    Spec {
        names: &["-w", "--world", "--level-name"],
        arity: Arity::Value,
        effect: Effect::Property("level-name"),
    },
    Spec {
        names: &["-p", "--port", "--server-port"],
        arity: Arity::Value,
        effect: Effect::Property("server-port"),
    },
    Spec {
        names: &["-o", "--online-mode"],
        arity: Arity::Value,
        effect: Effect::Property("online-mode"),
    },
    Spec {
        names: &["-s", "--size", "--max-players"],
        arity: Arity::Value,
        effect: Effect::Property("max-players"),
    },
    Spec {
        names: &["--pidFile"],
        arity: Arity::Value,
        effect: Effect::PidFile,
    },
    Spec {
        names: &["--initSettings"],
        arity: Arity::Flag,
        effect: Effect::InitSettings,
    },
    Spec {
        names: &["--noconsole"],
        arity: Arity::Flag,
        effect: Effect::NoConsole,
    },
    Spec {
        names: &["--safeMode"],
        arity: Arity::Flag,
        effect: Effect::SafeMode,
    },
    Spec {
        names: &["--nogui"],
        arity: Arity::Flag,
        effect: Effect::Accepted,
    },
    Spec {
        names: &["--nojline"],
        arity: Arity::Flag,
        effect: Effect::Accepted,
    },
    Spec {
        names: &["--forceUpgrade"],
        arity: Arity::Flag,
        effect: Effect::Inert(NO_WORLD_UPGRADE),
    },
    Spec {
        names: &["--eraseCache"],
        arity: Arity::Flag,
        effect: Effect::Inert(NO_WORLD_UPGRADE),
    },
    Spec {
        names: &["--recreateRegionFiles"],
        arity: Arity::Flag,
        effect: Effect::Inert(NO_WORLD_UPGRADE),
    },
    Spec {
        names: &["--demo"],
        arity: Arity::Flag,
        effect: Effect::Inert("there is no demo mode"),
    },
    Spec {
        names: &["--serverId"],
        arity: Arity::Value,
        effect: Effect::Inert("there is no server id to set"),
    },
    Spec {
        names: &["--jfrProfile"],
        arity: Arity::Flag,
        effect: Effect::Inert("there is no JFR profiling"),
    },
    Spec {
        names: &["-d", "--date-format"],
        arity: Arity::Value,
        effect: Effect::Inert(NO_JAVA_LOGGER),
    },
    Spec {
        names: &["--log-pattern"],
        arity: Arity::Value,
        effect: Effect::Inert(NO_JAVA_LOGGER),
    },
    Spec {
        names: &["--log-limit"],
        arity: Arity::Value,
        effect: Effect::Inert(NO_JAVA_LOGGER),
    },
    Spec {
        names: &["--log-count"],
        arity: Arity::Value,
        effect: Effect::Inert(NO_JAVA_LOGGER),
    },
    Spec {
        names: &["--log-append"],
        arity: Arity::Value,
        effect: Effect::Inert(NO_JAVA_LOGGER),
    },
    Spec {
        names: &["--log-strip-color"],
        arity: Arity::Flag,
        effect: Effect::Inert(NO_JAVA_LOGGER),
    },
];

pub fn usage() -> String {
    let mut text = String::from("Usage: rspigot [options]\n");
    for spec in &SPECS {
        let value = if spec.arity == Arity::Value {
            " <value>"
        } else {
            ""
        };
        text.push_str(&format!("  {}{value}\n", spec.names.join(", ")));
    }
    text
}

fn find(name: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.names.contains(&name))
}

struct Parsed<'a> {
    spec: &'static Spec,
    shown: &'a str,
    inline: Option<String>,
}

fn recognise(token: &str) -> Result<Parsed<'_>, String> {
    if let Some(long) = token.strip_prefix("--") {
        let (name, inline) = match long.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (long, None),
        };
        let flag = &token[..2 + name.len()];
        return find(flag)
            .map(|spec| Parsed {
                spec,
                shown: flag,
                inline,
            })
            .ok_or_else(|| format!("unknown option {flag}, ignored"));
    }
    let mut chars = token.chars();
    chars.next();
    let letter = chars
        .next()
        .ok_or_else(|| format!("unknown option {token}, ignored"))?;
    let flag = format!("-{letter}");
    let rest: String = chars.collect();
    let spec = SPECS
        .iter()
        .find(|spec| spec.names.contains(&flag.as_str()))
        .ok_or_else(|| format!("unknown option {token}, ignored"))?;
    let shown = spec
        .names
        .iter()
        .find(|name| **name == flag)
        .copied()
        .unwrap_or(token);
    let inline = (!rest.is_empty()).then(|| rest.trim_start_matches('=').to_owned());
    Ok(Parsed {
        spec,
        shown,
        inline,
    })
}

fn checked(key: &'static str, value: String) -> Result<String, String> {
    match key {
        "server-port" => value
            .parse::<u16>()
            .map(|port| port.to_string())
            .map_err(|_| format!("{value} is not a port number")),
        "max-players" => value
            .parse::<i32>()
            .map(|size| size.to_string())
            .map_err(|_| format!("{value} is not a number of players")),
        "online-mode" => Ok(value.eq_ignore_ascii_case("true").to_string()),
        _ => Ok(value),
    }
}

pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Launch {
    let mut launch = Launch {
        action: Action::Run,
        root: PathBuf::from("."),
        settings: LaunchSettings::default(),
        pid_file: None,
        init_only: false,
        no_console: false,
        safe_mode: false,
        notices: Vec::new(),
    };
    let mut tokens = args.into_iter().peekable();
    let mut options_ended = false;
    while let Some(token) = tokens.next() {
        if options_ended || !token.starts_with('-') || token == "-" {
            launch
                .notices
                .push(format!("argument {token} is not an option, ignored"));
            continue;
        }
        if token == "--" {
            options_ended = true;
            continue;
        }
        let parsed = match recognise(&token) {
            Ok(parsed) => parsed,
            Err(notice) => {
                launch.notices.push(notice);
                continue;
            }
        };
        let value = if parsed.spec.arity == Arity::Value {
            match parsed.inline.or_else(|| tokens.next()) {
                Some(value) => Some(value),
                None => {
                    launch
                        .notices
                        .push(format!("option {} needs a value, ignored", parsed.shown));
                    continue;
                }
            }
        } else {
            None
        };
        apply(&mut launch, parsed.spec.effect, parsed.shown, value);
    }
    launch
}

fn apply(launch: &mut Launch, effect: Effect, shown: &str, value: Option<String>) {
    let text = value.unwrap_or_default();
    match effect {
        Effect::Help => launch.action = Action::Print(usage()),
        Effect::Version => {
            launch.action = Action::Print(format!(
                "rspigot {} (Spigot {} compatible)\n",
                env!("CARGO_PKG_VERSION"),
                rspigot_data::VERSION_NAME
            ));
        }
        Effect::Property(key) => match checked(key, text) {
            Ok(value) => launch.settings.overrides.push((key, value)),
            Err(reason) => launch
                .notices
                .push(format!("option {shown}: {reason}, ignored")),
        },
        Effect::Root => launch.root = PathBuf::from(text),
        Effect::PropertiesFile => launch.settings.properties_file = Some(PathBuf::from(text)),
        Effect::BukkitFile => launch.settings.bukkit_file = Some(PathBuf::from(text)),
        Effect::SpigotFile => launch.settings.spigot_file = Some(PathBuf::from(text)),
        Effect::CommandsFile => launch.settings.commands_file = Some(PathBuf::from(text)),
        Effect::PidFile => launch.pid_file = Some(PathBuf::from(text)),
        Effect::InitSettings => launch.init_only = true,
        Effect::NoConsole => launch.no_console = true,
        Effect::SafeMode => launch.safe_mode = true,
        Effect::Accepted => {}
        Effect::Inert(reason) => launch
            .notices
            .push(format!("option {shown} has no effect in rspigot: {reason}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Launch {
        parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    fn overrides(launch: &Launch) -> Vec<(&'static str, &str)> {
        launch
            .settings
            .overrides
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect()
    }

    #[test]
    fn no_arguments_run_the_server_in_the_current_folder() {
        let launch = run(&[]);
        assert_eq!(launch.action, Action::Run);
        assert_eq!(launch.root, PathBuf::from("."));
        assert!(launch.notices.is_empty());
        assert_eq!(launch.settings, LaunchSettings::default());
    }

    #[test]
    fn the_server_properties_options_become_overrides_in_every_spelling() {
        let launch = run(&[
            "--port",
            "25570",
            "-s",
            "7",
            "--online-mode=false",
            "-wnether_test",
            "--host",
            "10.0.0.2",
        ]);
        assert_eq!(
            overrides(&launch),
            [
                ("server-port", "25570"),
                ("max-players", "7"),
                ("online-mode", "false"),
                ("level-name", "nether_test"),
                ("server-ip", "10.0.0.2"),
            ]
        );
        assert!(launch.notices.is_empty(), "{:?}", launch.notices);
    }

    #[test]
    fn the_aliases_of_one_option_do_the_same_thing() {
        for name in ["--server-port", "--port", "-p"] {
            assert_eq!(overrides(&run(&[name, "1234"])), [("server-port", "1234")]);
        }
        for name in ["--universe", "--world-container", "--world-dir", "-W"] {
            assert_eq!(run(&[name, "worlds"]).root, PathBuf::from("worlds"));
        }
        for name in ["--max-players", "--size", "-s"] {
            assert_eq!(overrides(&run(&[name, "3"])), [("max-players", "3")]);
        }
    }

    #[test]
    fn the_settings_file_options_choose_the_files() {
        let launch = run(&[
            "-c",
            "a.properties",
            "--bukkit-settings",
            "b.yml",
            "-S",
            "s.yml",
            "--commands-settings=c.yml",
        ]);
        assert_eq!(
            launch.settings.properties_file,
            Some(PathBuf::from("a.properties"))
        );
        assert_eq!(launch.settings.bukkit_file, Some(PathBuf::from("b.yml")));
        assert_eq!(launch.settings.spigot_file, Some(PathBuf::from("s.yml")));
        assert_eq!(launch.settings.commands_file, Some(PathBuf::from("c.yml")));
    }

    #[test]
    fn the_switches_that_change_the_start_are_recorded() {
        let launch = run(&[
            "--initSettings",
            "--noconsole",
            "--safeMode",
            "--pidFile",
            "server.pid",
        ]);
        assert!(launch.init_only && launch.no_console && launch.safe_mode);
        assert_eq!(launch.pid_file, Some(PathBuf::from("server.pid")));
        assert!(launch.notices.is_empty());
    }

    #[test]
    fn nogui_and_nojline_are_accepted_without_a_word() {
        assert!(run(&["--nogui", "--nojline"]).notices.is_empty());
    }

    #[test]
    fn help_and_version_print_instead_of_running() {
        let Action::Print(help) = run(&["--help"]).action else {
            panic!("help prints");
        };
        assert!(help.contains("--port") && help.contains("--bukkit-settings"));
        let Action::Print(version) = run(&["-v"]).action else {
            panic!("version prints");
        };
        assert!(version.contains(rspigot_data::VERSION_NAME));
        assert!(matches!(run(&["-?"]).action, Action::Print(_)));
    }

    #[test]
    fn an_unknown_option_is_reported_and_the_rest_still_applies() {
        let launch = run(&["--frobnicate", "--port", "1"]);
        assert_eq!(launch.notices, ["unknown option --frobnicate, ignored"]);
        assert_eq!(overrides(&launch), [("server-port", "1")]);
        let launch = run(&["-Z"]);
        assert_eq!(launch.notices, ["unknown option -Z, ignored"]);
    }

    #[test]
    fn an_option_with_no_effect_here_says_so_and_still_takes_its_value() {
        let launch = run(&["--plugins", "mods", "--forceUpgrade", "--port", "9"]);
        assert_eq!(launch.notices.len(), 2);
        assert!(launch.notices[0].contains("--plugins has no effect"));
        assert!(launch.notices[1].contains("--forceUpgrade has no effect"));
        assert_eq!(overrides(&launch), [("server-port", "9")]);
    }

    #[test]
    fn a_missing_or_bad_value_is_reported() {
        let launch = run(&["--port"]);
        assert_eq!(launch.notices, ["option --port needs a value, ignored"]);
        let launch = run(&["--port", "abc", "--max-players", "many"]);
        assert_eq!(launch.notices.len(), 2);
        assert!(launch.settings.overrides.is_empty());
    }

    #[test]
    fn a_stray_argument_is_reported() {
        let launch = run(&["nogui"]);
        assert_eq!(launch.notices, ["argument nogui is not an option, ignored"]);
    }

    #[test]
    fn online_mode_reads_a_boolean_like_java_does() {
        assert_eq!(overrides(&run(&["-o", "TRUE"])), [("online-mode", "true")]);
        assert_eq!(overrides(&run(&["-o", "yes"])), [("online-mode", "false")]);
    }
}
