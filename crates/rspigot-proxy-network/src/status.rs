use rspigot_nbt::Tag;
use rspigot_protocol::Protocol;
use rspigot_protocol::types::{JsonText, Text};
use serde_json::json;
use uuid::Uuid;

use rspigot_proxy_core::ForcedHosts;

use crate::LiveSettings;

pub const UNREACHABLE_MOTD: &str = "§cCan't connect to server.";

pub fn motd_for<'a>(live: &'a LiveSettings, host: &str) -> &'a str {
    live.host_motds
        .get(&ForcedHosts::normalize(host))
        .map_or(live.motd.as_str(), String::as_str)
}

#[cfg(test)]
pub fn response_json(live: &LiveSettings, online: u32, sample: &[(String, Uuid)]) -> String {
    response_json_with(live, &live.motd, online, sample, Protocol::V26_3)
}

pub fn response_json_with(
    live: &LiveSettings,
    motd: &str,
    online: u32,
    sample: &[(String, Uuid)],
    protocol: Protocol,
) -> String {
    let sample: Vec<_> = sample
        .iter()
        .map(|(name, id)| json!({ "name": name, "id": id.to_string() }))
        .collect();
    let mut response = json!({
        "version": {
            "name": rspigot_data::VERSION_NAME,
            "protocol": protocol.number(),
        },
        "players": {
            "max": live.max_players,
            "online": online,
            "sample": sample,
        },
        "description": { "text": motd },
        "enforcesSecureChat": false,
    });
    if let Some(favicon) = &live.favicon {
        response["favicon"] = json!(favicon);
    }
    response.to_string()
}

pub fn text(message: &str) -> JsonText {
    JsonText(json!({ "text": message }).to_string())
}

pub fn nbt_text(message: &str) -> Text {
    Text(Tag::String(message.to_owned()))
}

pub fn translatable(key: &str) -> JsonText {
    JsonText(json!({ "translate": key }).to_string())
}

pub fn incompatible() -> JsonText {
    JsonText(
        json!({
            "translate": "multiplayer.disconnect.incompatible",
            "with": [rspigot_data::VERSION_NAME],
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::settings;

    #[test]
    fn the_status_shows_the_motd_version_and_player_count() {
        let value: serde_json::Value =
            serde_json::from_str(&response_json(&settings().live, 3, &[])).unwrap();
        assert_eq!(value["version"]["protocol"], rspigot_data::PROTOCOL_VERSION);
        assert_eq!(value["version"]["name"], rspigot_data::VERSION_NAME);
        assert_eq!(value["players"]["online"], 3);
        assert_eq!(value["players"]["max"], 100);
        assert_eq!(value["description"]["text"], "A proxy");
        assert!(value.get("favicon").is_none());
        assert_eq!(value["players"]["sample"], serde_json::json!([]));
    }

    #[test]
    fn the_status_sample_lists_name_and_id_pairs() {
        let id = Uuid::from_u128(5);
        let sample = [("Steve".to_owned(), id)];
        let value: serde_json::Value =
            serde_json::from_str(&response_json(&settings().live, 1, &sample)).unwrap();
        assert_eq!(
            value["players"]["sample"],
            serde_json::json!([{ "name": "Steve", "id": id.to_string() }])
        );
    }

    #[test]
    fn the_status_json_carries_the_protocol_it_is_given() {
        let json = response_json_with(&settings().live, "A proxy", 0, &[], Protocol::V26_3);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["version"]["protocol"], 777);
    }
}
