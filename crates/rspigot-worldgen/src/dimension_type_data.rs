use rspigot_domain::Identifier;
use serde_json::Value;

const MAX_LOGICAL_HEIGHT: i64 = 4064;
const DEFAULT_INFINIBURN: &str = "#minecraft:infiniburn_overworld";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DimensionTypeData {
    pub logical_height: i32,
    pub infiniburn: String,
    pub has_ender_dragon_fight: bool,
    pub default_clock: Option<String>,
}

impl DimensionTypeData {
    pub(crate) fn read(value: &Value, height: i32) -> Result<Self, String> {
        let logical_height = match value.get("logical_height") {
            None => height,
            Some(raw) => raw
                .as_i64()
                .filter(|n| (0..=MAX_LOGICAL_HEIGHT).contains(n))
                .and_then(|n| i32::try_from(n).ok())
                .ok_or_else(|| {
                    format!("logical_height {raw} is not between 0 and {MAX_LOGICAL_HEIGHT}")
                })?,
        };
        if logical_height > height {
            return Err("logical_height cannot be higher than height".to_owned());
        }
        let infiniburn = match value.get("infiniburn") {
            None => DEFAULT_INFINIBURN.to_owned(),
            Some(raw) => raw
                .as_str()
                .and_then(|text| text.strip_prefix('#'))
                .filter(|name| Identifier::parse(name).is_ok())
                .map(|_| raw.as_str().unwrap_or_default().to_owned())
                .ok_or_else(|| format!("infiniburn {raw} is not a block tag"))?,
        };
        let has_ender_dragon_fight = match value.get("has_ender_dragon_fight") {
            None => false,
            Some(raw) => raw
                .as_bool()
                .ok_or_else(|| format!("has_ender_dragon_fight {raw} is not a boolean"))?,
        };
        let default_clock = match value.get("default_clock") {
            None => None,
            Some(raw) => Some(
                raw.as_str()
                    .filter(|name| Identifier::parse(name).is_ok())
                    .ok_or_else(|| format!("default_clock {raw} is not a world clock id"))?
                    .to_owned(),
            ),
        };
        Ok(Self {
            logical_height,
            infiniburn,
            has_ender_dragon_fight,
            default_clock,
        })
    }

    pub(crate) fn published(&self) -> rspigot_domain::dimension_type_info::DimensionTypeInfo {
        let leak = |text: &str| -> &'static str { Box::leak(text.to_owned().into_boxed_str()) };
        rspigot_domain::dimension_type_info::DimensionTypeInfo {
            logical_height: self.logical_height,
            infiniburn: leak(self.infiniburn_tag()),
            has_ender_dragon_fight: self.has_ender_dragon_fight,
            default_clock: self.default_clock.as_deref().map(leak),
        }
    }

    pub fn infiniburn_tag(&self) -> &str {
        self.infiniburn
            .strip_prefix('#')
            .unwrap_or(&self.infiniburn)
    }
}

pub(crate) fn vanilla(type_id: &str) -> Option<DimensionTypeData> {
    let info = rspigot_domain::dimension_type_info::vanilla(type_id)?;
    Some(DimensionTypeData {
        logical_height: info.logical_height,
        infiniburn: format!("#{}", info.infiniburn),
        has_ender_dragon_fight: info.has_ender_dragon_fight,
        default_clock: info.default_clock.map(str::to_owned),
    })
}
