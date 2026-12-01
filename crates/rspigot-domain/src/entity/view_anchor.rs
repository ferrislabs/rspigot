pub const REANCHOR_DISTANCE: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewAnchor {
    pub x: f64,
    pub z: f64,
    pub view_blocks: i32,
    pub dropped: u64,
}

impl ViewAnchor {
    pub fn still_valid(&self, x: f64, z: f64, view_blocks: i32, dropped: u64) -> bool {
        let dx = x - self.x;
        let dz = z - self.z;
        self.view_blocks == view_blocks
            && self.dropped == dropped
            && dx * dx + dz * dz <= REANCHOR_DISTANCE * REANCHOR_DISTANCE
    }

    pub fn near_edge(&self, x: f64, z: f64, range: f64) -> bool {
        ((x - self.x).hypot(z - self.z) - range).abs() <= REANCHOR_DISTANCE
    }
}

pub fn scan_radius_chunks(range_blocks: i32) -> i32 {
    ((f64::from(range_blocks) + REANCHOR_DISTANCE) / 16.0).ceil() as i32 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor() -> ViewAnchor {
        ViewAnchor {
            x: 0.0,
            z: 0.0,
            view_blocks: 128,
            dropped: 0,
        }
    }

    #[test]
    fn anchor_stays_valid_within_reanchor_distance_with_same_key() {
        let a = anchor();
        assert!(a.still_valid(8.0, 0.0, 128, 0));
        assert!(!a.still_valid(8.1, 0.0, 128, 0));
        assert!(!a.still_valid(0.0, 0.0, 112, 0));
        assert!(!a.still_valid(0.0, 0.0, 128, 1));
    }

    #[test]
    fn near_edge_is_true_only_within_band_around_range() {
        let a = anchor();
        assert!(a.near_edge(90.0, 0.0, 96.0));
        assert!(!a.near_edge(80.0, 0.0, 96.0));
        assert!(!a.near_edge(105.0, 0.0, 96.0));
    }

    #[test]
    fn scan_radius_covers_entities_within_range_plus_reanchor_distance() {
        let radius = f64::from(scan_radius_chunks(96)) * 16.0;
        let reach = 96.0 + 2.0 * REANCHOR_DISTANCE;
        assert!(radius >= reach + 16.0);
        assert_eq!(scan_radius_chunks(96), 8);
    }
}
