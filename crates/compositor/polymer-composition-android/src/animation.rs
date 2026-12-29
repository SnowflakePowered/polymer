use kurbo::Affine;
use polymer_composition::{
    CompositionProperty, CompositionScene, CompositionTrack, ShellCompositionGroup,
};
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_nanos(16_666_667);

pub(super) struct Frame {
    pub scene: CompositionScene,
    layers: Vec<Layer>,
    pub next: Option<Instant>,
}

struct Layer {
    index: usize,
    transform: Affine,
    opacity: f32,
    tracks: Vec<CompositionTrack>,
}

impl From<CompositionScene> for Frame {
    fn from(mut scene: CompositionScene) -> Self {
        let layers = scene
            .composition_groups
            .iter_mut()
            .enumerate()
            .filter(|(_, group)| !group.animations.is_empty())
            .map(|(index, group)| Layer {
                index,
                transform: group.transform,
                opacity: group.opacity,
                tracks: std::mem::take(&mut group.animations),
            })
            .collect();
        Self {
            scene,
            layers,
            next: None,
        }
    }
}

impl Frame {
    pub fn sample(&mut self) {
        let now = Instant::now();
        let mut running = false;
        for layer in &self.layers {
            running |= layer.apply(&mut self.scene.composition_groups[layer.index], now);
        }
        self.next = running.then(|| {
            let scheduled = self.next.unwrap_or(now) + INTERVAL;
            if scheduled <= now {
                now + INTERVAL
            } else {
                scheduled
            }
        });
    }
}

impl Layer {
    fn apply(&self, group: &mut ShellCompositionGroup, now: Instant) -> bool {
        group.transform = self.transform;
        group.opacity = self.opacity;
        let mut running = false;
        for track in &self.tracks {
            running |= track.progress_at(now) < 1.;
            let t = track.sample_at(now);
            if let CompositionProperty::Opacity([a, b]) = track.property {
                group.opacity *= (a + (b - a) * t).clamp(0., 1.) as f32;
            } else if let Some(transform) = track.property.transform(t) {
                group.transform *= transform;
            }
        }
        running
    }
}
