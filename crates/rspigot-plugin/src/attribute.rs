use rspigot_plugin_protocol::v1::{self, answer, entity_order, from_plugin, question};

use crate::Error;
use crate::link::Link;

macro_rules! attributes {
    ($($name:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Attribute {
            $($name),+
        }

        impl Attribute {
            pub const ALL: &'static [Self] = &[$(Self::$name),+];

            pub(crate) const fn to_wire(self) -> v1::Attribute {
                match self {
                    $(Self::$name => v1::Attribute::$name),+
                }
            }
        }
    };
}

attributes!(
    AirDragModifier,
    Armor,
    ArmorToughness,
    AttackDamage,
    AttackKnockback,
    AttackSpeed,
    BelowNameDistance,
    BlockBreakSpeed,
    BlockInteractionRange,
    Bounciness,
    BurningTime,
    CameraDistance,
    ExplosionKnockbackResistance,
    EntityInteractionRange,
    FallDamageMultiplier,
    FlyingSpeed,
    FollowRange,
    FrictionModifier,
    Gravity,
    JumpStrength,
    KnockbackResistance,
    Luck,
    MaxAbsorption,
    MaxHealth,
    MiningEfficiency,
    MovementEfficiency,
    MovementSpeed,
    NameTagDistance,
    OxygenBonus,
    SafeFallDistance,
    Scale,
    SneakingSpeed,
    SpawnReinforcements,
    StepHeight,
    SubmergedMiningSpeed,
    SweepingDamageRatio,
    TemptRange,
    WaterMovementEfficiency,
    WaypointTransmitRange,
    WaypointReceiveRange,
);

#[derive(Debug, Clone)]
pub struct EntityAttributesHandle {
    entity_id: i32,
    link: Link,
}

impl EntityAttributesHandle {
    pub(crate) const fn new(entity_id: i32, link: Link) -> Self {
        Self { entity_id, link }
    }

    pub fn set(&self, attribute: Attribute, value: f64) {
        self.link.order(from_plugin::Body::Entity(v1::EntityOrder {
            entity: self.entity_id,
            order: Some(entity_order::Order::SetAttribute(v1::SetAttribute {
                attribute: attribute.to_wire() as i32,
                value,
            })),
        }));
    }

    pub async fn get_value(&self, attribute: Attribute) -> Result<f64, Error> {
        self.link
            .ask(
                question::Question::AttributeValue(v1::AttributeQuery {
                    entity: self.entity_id,
                    attribute: attribute.to_wire() as i32,
                }),
                "an attribute value",
                |body| match body {
                    answer::Body::AttributeValue(value) => Some(value),
                    _ => None,
                },
            )
            .await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModifierOperation {
    AddNumber,
    AddScalar,
    MultiplyScalar1,
}

impl ModifierOperation {
    pub(crate) const fn to_wire(self) -> v1::AttributeOperation {
        match self {
            Self::AddNumber => v1::AttributeOperation::AddNumber,
            Self::AddScalar => v1::AttributeOperation::AddScalar,
            Self::MultiplyScalar1 => v1::AttributeOperation::MultiplyScalar1,
        }
    }

    fn from_wire(operation: i32) -> Result<Self, Error> {
        match v1::AttributeOperation::try_from(operation) {
            Ok(v1::AttributeOperation::AddNumber) => Ok(Self::AddNumber),
            Ok(v1::AttributeOperation::AddScalar) => Ok(Self::AddScalar),
            Ok(v1::AttributeOperation::MultiplyScalar1) => Ok(Self::MultiplyScalar1),
            Ok(v1::AttributeOperation::Unspecified) | Err(_) => Err(Error::Malformed(
                "an attribute modifier without an operation".to_owned(),
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModifierSpec {
    pub key: String,
    pub amount: f64,
    pub operation: ModifierOperation,
}

impl ModifierSpec {
    pub fn new(key: impl Into<String>, amount: f64, operation: ModifierOperation) -> Self {
        Self {
            key: key.into(),
            amount,
            operation,
        }
    }

    fn to_wire(&self) -> v1::AttributeModifierSpec {
        v1::AttributeModifierSpec {
            key: self.key.clone(),
            amount: self.amount,
            operation: self.operation.to_wire() as i32,
        }
    }

    fn from_wire(spec: v1::AttributeModifierSpec) -> Result<Self, Error> {
        Ok(Self {
            operation: ModifierOperation::from_wire(spec.operation)?,
            key: spec.key,
            amount: spec.amount,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttributeInstance {
    pub base: f64,
    pub value: f64,
    pub modifiers: Vec<ModifierSpec>,
}

impl EntityAttributesHandle {
    pub async fn add_modifier(
        &self,
        attribute: Attribute,
        modifier: ModifierSpec,
    ) -> Result<(), Error> {
        self.link
            .act(from_plugin::Body::Entity(v1::EntityOrder {
                entity: self.entity_id,
                order: Some(entity_order::Order::AddAttributeModifier(
                    v1::AddAttributeModifier {
                        attribute: attribute.to_wire() as i32,
                        modifier: Some(modifier.to_wire()),
                    },
                )),
            }))
            .await
    }

    pub async fn remove_modifier(&self, attribute: Attribute, key: &str) -> Result<(), Error> {
        self.link
            .act(from_plugin::Body::Entity(v1::EntityOrder {
                entity: self.entity_id,
                order: Some(entity_order::Order::RemoveAttributeModifier(
                    v1::RemoveAttributeModifier {
                        attribute: attribute.to_wire() as i32,
                        key: key.to_owned(),
                    },
                )),
            }))
            .await
    }

    pub async fn get_instance(&self, attribute: Attribute) -> Result<AttributeInstance, Error> {
        let state = self
            .link
            .ask(
                question::Question::AttributeInstance(v1::AttributeQuery {
                    entity: self.entity_id,
                    attribute: attribute.to_wire() as i32,
                }),
                "an attribute instance",
                |body| match body {
                    answer::Body::AttributeInstance(state) => Some(state),
                    _ => None,
                },
            )
            .await?;
        Ok(AttributeInstance {
            base: state.base,
            value: state.value,
            modifiers: state
                .modifiers
                .into_iter()
                .map(ModifierSpec::from_wire)
                .collect::<Result<_, _>>()?,
        })
    }
}
