use rspigot_core::ports::{PlaceFailure, PlaceRequest, PlacedBlock};
use rspigot_domain::BlockPos;
use rspigot_domain::BlockStateId;
use rspigot_domain::world::Dimension;

use crate::structures::{Library, jigsaw_blocks, saved_blocks, template_blocks};

pub(crate) fn placed(
    dimension: &Dimension,
    blocks: Vec<((i32, i32, i32), BlockStateId)>,
) -> Result<Vec<PlacedBlock>, PlaceFailure> {
    let height = dimension.height;
    let out: Vec<PlacedBlock> = blocks
        .into_iter()
        .filter(|((_, y, _), _)| height.contains(*y))
        .map(|((x, y, z), state)| PlacedBlock {
            pos: BlockPos::new(x, y, z),
            state,
        })
        .collect();
    if out.is_empty() {
        Err(PlaceFailure::Failed)
    } else {
        Ok(out)
    }
}

pub(crate) fn standalone(
    dimension: &Dimension,
    request: &PlaceRequest,
) -> Result<Vec<PlacedBlock>, PlaceFailure> {
    let library = Library::current();
    match request {
        PlaceRequest::Template {
            id,
            pos,
            rotation,
            mirror,
            integrity,
            seed,
        } => {
            let blueprint = library.blueprint(id).ok_or(PlaceFailure::Unknown)?;
            placed(
                dimension,
                template_blocks(
                    blueprint,
                    (pos.x, pos.y, pos.z),
                    *rotation,
                    *mirror,
                    *integrity,
                    *seed,
                ),
            )
        }
        PlaceRequest::SavedTemplate {
            data,
            pos,
            rotation,
            mirror,
            integrity,
            seed,
        } => placed(
            dimension,
            saved_blocks(
                data,
                (pos.x, pos.y, pos.z),
                *rotation,
                *mirror,
                *integrity,
                *seed,
            )
            .map_err(|_| PlaceFailure::Failed)?,
        ),
        PlaceRequest::Jigsaw {
            pool,
            target,
            max_depth,
            pos,
        } => placed(
            dimension,
            jigsaw_blocks(
                library,
                pool,
                target,
                *max_depth,
                (pos.x, pos.y, pos.z),
                (dimension.height.min_y, dimension.height.max_y()),
            )?,
        ),
        PlaceRequest::Grow { .. } => crate::growth::grow(dimension, request),
        PlaceRequest::Structure { .. } | PlaceRequest::Feature { .. } => Err(PlaceFailure::Failed),
    }
}

#[cfg(test)]
mod tests {
    use rspigot_core::ports::{TemplateMirror, TemplateRotation};
    use rspigot_nbt::{Compound, Tag};

    use super::*;

    fn saved() -> Compound {
        let ints = |values: [i32; 3]| Tag::List(values.into_iter().map(Tag::Int).collect());
        let block = |x| {
            Tag::Compound(
                Compound::new()
                    .with("pos", ints([x, 0, 0]))
                    .with("state", 0),
            )
        };
        Compound::new()
            .with("size", ints([2, 1, 1]))
            .with(
                "palette",
                Tag::List(vec![Tag::Compound(
                    Compound::new().with("Name", "minecraft:stone"),
                )]),
            )
            .with("blocks", Tag::List(vec![block(0), block(1)]))
            .with("entities", Tag::List(Vec::new()))
    }

    #[test]
    fn a_saved_template_places_its_blocks_at_the_requested_origin() {
        let request = PlaceRequest::SavedTemplate {
            data: Box::new(saved()),
            pos: BlockPos::new(10, 70, 20),
            rotation: TemplateRotation::None,
            mirror: TemplateMirror::None,
            integrity: 1.0,
            seed: 0,
        };
        let placed = standalone(&Dimension::overworld(), &request).expect("placed");
        let mut at: Vec<BlockPos> = placed.iter().map(|block| block.pos).collect();
        at.sort_by_key(|pos| pos.x);
        assert_eq!(
            at,
            vec![BlockPos::new(10, 70, 20), BlockPos::new(11, 70, 20)]
        );
        assert!(
            placed
                .iter()
                .all(|block| block.state.kind() == Some(rspigot_blocks::BlockKind::Stone))
        );
    }

    #[test]
    fn a_malformed_saved_template_fails() {
        let request = PlaceRequest::SavedTemplate {
            data: Box::new(Compound::new()),
            pos: BlockPos::new(0, 70, 0),
            rotation: TemplateRotation::None,
            mirror: TemplateMirror::None,
            integrity: 1.0,
            seed: 0,
        };
        assert_eq!(
            standalone(&Dimension::overworld(), &request),
            Err(PlaceFailure::Failed)
        );
    }
}
