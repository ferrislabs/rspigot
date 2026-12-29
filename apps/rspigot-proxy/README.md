# rspigot-proxy

A proxy for Minecraft Java 26.2, 26.3, 26.4 and 26.4.1 (protocols 776 to 779) in front of rspigot servers, in the spirit of Velocity.
Spec: ferrislabs/rspigot#453.

## Run

```sh
cargo run --release -p rspigot-proxy -- <directory>
```

The first start writes a default `proxy.toml` in the directory. Put the forwarding secret in `forwarding.secret`, the same value as `settings.velocity.secret` in the backend's `spigot.yml` (with `settings.velocity.enabled: true`). Run the backends in offline mode.

## proxy.toml

| Key | Meaning |
|---|---|
| `bind` | Address the proxy listens on. |
| `online_mode` | Verify players with Mojang and encrypt the client connection. |
| `motd`, `max_players`, `favicon` | What the server list shows. `favicon` is a 64x64 PNG, skipped when missing. |
| `forwarding_secret_file` | File holding the modern forwarding secret. |
| `compression_threshold` | Packet size above which the client connection is compressed. `-1` turns it off. |
| `compression_level` | zlib level, 0 to 9. |
| `login_timeout_secs` | Time a client has to finish the handshake and login. |
| `connect_timeout_secs` | Time the proxy waits for a backend before trying the next `try` server. Default 5. |
| `read_timeout_secs` | Silence tolerated from the client or the backend in play before the session ends. Default 30, at least 1. |
| `max_connections` | Simultaneous connections accepted. `0` means no limit. Default 4096. |
| `login_ratelimit_ms` | Minimum time between two logins from the same IP. `0` turns it off. Default 0: behind a load balancer without `proxy_protocol`, every client shares one address. Velocity uses 3000. |
| `proxy_protocol` | Expect a PROXY protocol v1 or v2 header on every connection (behind a load balancer). Default false. |
| `failover_on_kick` | Move a player to another server when the backend kicks them, instead of disconnecting them. Default true, as before. |
| `failover_on_unexpected_disconnect` | Move a player to another server when the backend connection drops. Default true. |
| `[forced_hosts]` | Maps the hostname a client typed to the servers tried first, for example `"game.example.com" = ["game"]`. Every server must exist. |
| `[commands]` | `server`, `glist` and `send` turn the built-in commands on or off. Default true. |
| `try` | Servers tried in order when a player joins. |
| `shutdown_message` | Shown to every player when the proxy stops (SIGTERM or Ctrl-C). |
| `shutdown_timeout_secs` | How long the proxy waits for players to leave before it exits. Default 10. |
| `[servers]` | Backend names and their `host:port`. |
| `[plugins]` | Optional. Starts the gRPC host for proxy plugins (`rspigot.proxy.v1`). |
| `plugins.bind` | Address of the plugin host. Keep it on loopback or a private network. |
| `plugins.token_file` | File holding the token plugins must send in their hello. Empty means no token. |
| `plugins.decide_timeout_ms` | How long the proxy waits for a plugin to decide on a hook before it goes on with the default. |

A joining player goes to the first `try` server that answers. A backend refusal (ban, whitelist, full) is shown to the player and the next server is not tried. If the backend goes down, the player gets a disconnect message; moving them to another server comes with milestone M3. The same account cannot join twice.

## Metrics and health

With a `[metrics]` section, the proxy serves on `metrics.bind`:

- `/metrics` in the Prometheus text format: logins, refusals, switches, kicks, lost backends, unreachable backends, proxy commands, relayed packets, players in total and per server, connected plugins, and whether the proxy is draining.
- `/health/live`, which is always 200.
- `/health/ready`, which is 200 until the proxy starts stopping, then 503 so a load balancer stops sending players.

On SIGTERM or Ctrl-C the proxy stops accepting logins, sends `shutdown_message` to every player and waits up to `shutdown_timeout_secs` for them to leave.

## Reloading

`SIGHUP` re-reads `proxy.toml` without dropping players. It applies `motd`, `max_players`, `favicon`, `login_ratelimit_ms`, `failover_on_kick`, `failover_on_unexpected_disconnect`, `[forced_hosts]`, `[servers]` and `try`. Servers registered by plugins and their fallback place are kept. Other keys (`bind`, `online_mode`, timeouts, `proxy_protocol`, `max_connections`, `[commands]`, `[plugins]`, `[metrics]`, ...) need a restart: the proxy logs a warning naming them. An invalid file is logged as an error and nothing changes.
