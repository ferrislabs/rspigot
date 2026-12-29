pub(crate) struct TypeLayout {
    pub(crate) entity_type: i32,
    pub(crate) indexes: &'static [Option<u8>],
}

pub(crate) fn client_index(layouts: &[TypeLayout], entity_type: i32, reference: u8) -> Option<u8> {
    match layouts.binary_search_by_key(&entity_type, |layout| layout.entity_type) {
        Ok(found) => layouts[found]
            .indexes
            .get(usize::from(reference))
            .copied()
            .flatten(),
        Err(_) => Some(reference),
    }
}
