use rspigot_core::plugins::generation::{
    GeneratedBiomes, GeneratedBlocks, GeneratedChunk, GeneratedSection,
};
use rspigot_plugin_protocol::v1;

use super::Malformed;
use super::block;
use super::shared::required;
use crate::generation::Outcome;

pub(crate) fn generated(chunk: v1::GeneratedChunk) -> Result<Outcome, Malformed> {
    if let Some(reason) = chunk.failure {
        return Ok(Outcome::Failed(reason));
    }
    let sections = chunk
        .sections
        .into_iter()
        .map(section)
        .collect::<Result<_, _>>()?;
    Ok(Outcome::Chunk(GeneratedChunk { sections }))
}

fn section(section: v1::GeneratedSection) -> Result<GeneratedSection, Malformed> {
    let blocks = required(section.blocks)?;
    let biomes = required(section.biomes)?;
    Ok(GeneratedSection {
        blocks: GeneratedBlocks {
            palette: blocks.palette.into_iter().map(block::state).collect(),
            indices: blocks.indices,
        },
        biomes: GeneratedBiomes {
            palette: biomes.palette,
            indices: biomes.indices,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire_section() -> v1::GeneratedSection {
        v1::GeneratedSection {
            blocks: Some(v1::GeneratedBlocks {
                palette: vec![v1::BlockState {
                    block: "minecraft:oak_log".to_owned(),
                    properties: vec![v1::Property {
                        name: "axis".to_owned(),
                        value: "y".to_owned(),
                    }],
                }],
                indices: Vec::new(),
            }),
            biomes: Some(v1::GeneratedBiomes {
                palette: vec!["minecraft:plains".to_owned()],
                indices: Vec::new(),
            }),
        }
    }

    #[test]
    fn a_reply_keeps_its_palettes_and_indices() {
        let Ok(Outcome::Chunk(chunk)) = generated(v1::GeneratedChunk {
            request: 1,
            sections: vec![wire_section()],
            failure: None,
        }) else {
            panic!("expected a chunk");
        };
        let section = &chunk.sections[0];
        assert_eq!(section.blocks.palette[0].kind, "minecraft:oak_log");
        assert_eq!(
            section.blocks.palette[0].properties,
            vec![("axis".to_owned(), "y".to_owned())]
        );
        assert_eq!(section.biomes.palette, vec!["minecraft:plains".to_owned()]);
    }

    #[test]
    fn a_reported_failure_wins_over_the_sections() {
        let outcome = generated(v1::GeneratedChunk {
            request: 1,
            sections: vec![wire_section()],
            failure: Some("boom".to_owned()),
        });
        assert!(matches!(outcome, Ok(Outcome::Failed(reason)) if reason == "boom"));
    }

    #[test]
    fn a_section_without_blocks_or_biomes_is_malformed() {
        for broken in [
            v1::GeneratedSection {
                blocks: None,
                ..wire_section()
            },
            v1::GeneratedSection {
                biomes: None,
                ..wire_section()
            },
        ] {
            let outcome = generated(v1::GeneratedChunk {
                request: 1,
                sections: vec![broken],
                failure: None,
            });
            assert!(matches!(outcome, Err(Malformed::Empty)));
        }
    }
}
