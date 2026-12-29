use crate::generated::ENTRY_COUNTS;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Range {
    start: u32,
    length: u32,
    offset: i32,
}

impl Range {
    pub(crate) const fn new(start: u32, length: u32, offset: i32) -> Range {
        Range {
            start,
            length,
            offset,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RegistryTables {
    pub(crate) to_client: &'static [Range],
    pub(crate) to_reference: &'static [Range],
}

#[derive(Debug)]
pub(crate) struct Tables {
    pub(crate) registries: [Option<RegistryTables>; ENTRY_COUNTS.len()],
    pub(crate) block_states: &'static [Range],
    pub(crate) block_state_count: u32,
}

pub(crate) fn image(ranges: &[Range], id: u32) -> Option<u32> {
    let after = ranges.partition_point(|range| range.start <= id);
    let range = ranges[..after].last()?;
    if id - range.start < range.length {
        id.checked_add_signed(range.offset)
    } else {
        None
    }
}

pub(crate) fn image_of_id(ranges: &[Range], id: i32) -> Option<i32> {
    let id = u32::try_from(id).ok()?;
    i32::try_from(image(ranges, id)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generated::tables;
    use rspigot_protocol::Protocol;

    const RANGES: &[Range] = &[Range::new(10, 3, 5), Range::new(20, 2, -15)];

    #[test]
    fn an_id_before_the_first_range_has_no_image() {
        assert_eq!(image(RANGES, 9), None);
        assert_eq!(image(RANGES, 0), None);
    }

    #[test]
    fn the_ends_of_a_range_are_shifted_by_its_offset() {
        assert_eq!(image(RANGES, 10), Some(15));
        assert_eq!(image(RANGES, 12), Some(17));
    }

    #[test]
    fn a_negative_offset_is_applied() {
        assert_eq!(image(RANGES, 20), Some(5));
        assert_eq!(image(RANGES, 21), Some(6));
    }

    #[test]
    fn an_id_between_or_past_the_ranges_has_no_image() {
        for id in [13, 19, 22, u32::MAX] {
            assert_eq!(image(RANGES, id), None);
        }
    }

    #[test]
    fn an_empty_table_has_no_image() {
        assert_eq!(image(&[], 0), None);
    }

    #[test]
    fn an_offset_that_overflows_has_no_image() {
        assert_eq!(image(&[Range::new(u32::MAX, 1, 1)], u32::MAX), None);
        assert_eq!(image(&[Range::new(0, 1, i32::MIN)], 0), None);
    }

    #[test]
    fn generated_ranges_are_sorted_and_disjoint() {
        let mut checked = 0;
        for &protocol in Protocol::ALL {
            let Some(tables) = tables(protocol) else {
                continue;
            };
            let registries = tables
                .registries
                .iter()
                .flatten()
                .flat_map(|registry| [registry.to_client, registry.to_reference]);
            for ranges in registries.chain([tables.block_states]) {
                let mut end = 0;
                for range in ranges {
                    assert!(range.start >= end, "{protocol:?} {range:?}");
                    assert!(range.length > 0, "{protocol:?} {range:?}");
                    end = range.start + range.length;
                }
                checked += 1;
            }
        }
        assert!(checked > 0);
    }
}
