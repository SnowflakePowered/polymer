#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TrackedSurfaceId(pub u32);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrackedSurfaceConfig {
    pub id: TrackedSurfaceId,
    pub render_target_index: u32,
    pub window_pattern: Option<String>,
    pub rotation: i32,
}
