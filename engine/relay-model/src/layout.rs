//! A relay's layout: where its cards sit on the canvas and which
//! lane each wire takes. It is a view of the relay, kept beside it as
//! `<slug>.layout.toml`; a relay without one is arranged when shown.

use serde::{Deserialize, Serialize};

use ahjo_core::Error;

/// 5: a wire's lane is under `[[wire]]`, was `[[edge]]` (ahjo-b5j.5).
pub const LAYOUT_SCHEMA: i64 = 5;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields, rename_all = "snake_case")]
pub struct Layout {
    pub schema: i64,
    pub relay_id: String,
    /// The relay revision the layout was last saved against.
    pub relay_rev: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub updated_at: String,
    /// The cards stand where a person (or an agent) put them, and the
    /// board keeps them there. Arrange's places, and a layout saved before
    /// this was written down, give way to rows laid out for the room.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    #[serde(rename = "card")]
    pub cards: Vec<LayoutCard>,
    #[serde(rename = "wire")]
    pub wires: Vec<LayoutWire>,
}

/// A card position, by card id.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutCard {
    pub id: String,
    pub x: i64,
    pub y: i64,
}

/// The lane a wire, by wire id, takes.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutWire {
    pub id: String,
    pub lane: String,
}

impl Layout {
    pub fn parse(text: &str) -> Result<Layout, Error> {
        let layout: Layout = toml::from_str(text)
            .map_err(|err| Error::new("invalid_definition_source", err.to_string()))?;
        if layout.schema != LAYOUT_SCHEMA {
            return Err(Error::new(
                "unsupported_schema",
                format!("layout schema {}", layout.schema),
            ));
        }
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_reads_places_and_lanes_strictly() {
        let text = "schema = 5\nrelay_id = \"msn_a\"\nrelay_rev = 3\n\n[[card]]\nid = \"step_a\"\nx = 40\ny = -20\n\n[[wire]]\nid = \"wire_a\"\nlane = \"top\"\n";
        let layout = Layout::parse(text).unwrap();
        assert_eq!(
            (layout.cards[0].y, layout.wires[0].lane.as_str()),
            (-20, "top")
        );
        let repeated = text.replace("x = 40", "x = 40\nx = 41");
        assert_eq!(
            Layout::parse(&repeated).unwrap_err().code,
            "invalid_definition_source"
        );
    }
}
