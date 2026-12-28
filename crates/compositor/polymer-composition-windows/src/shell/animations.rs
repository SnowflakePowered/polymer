use super::{CompositionGroup, Compositor, LayerVisual, Vector2, Vector3, mix::Placement};
use polymer_composition::{CompositionProperty, CompositionTrack};
use windows::{
    Foundation::TimeSpan,
    core::{HSTRING, Result, h},
};

#[derive(Default)]
pub(super) struct Playing {
    tracks: Vec<CompositionTrack>,
    placement: Option<[f32; 7]>,
}

impl Playing {
    pub(super) fn apply(
        &mut self,
        compositor: &Compositor,
        visual: &LayerVisual,
        group: &CompositionGroup,
        placement: Placement,
    ) -> Result<()> {
        let [a, b, c, d] = group.linear;
        let base = [
            placement.offset.X,
            placement.offset.Y,
            placement.opacity,
            a,
            b,
            c,
            d,
        ];
        if !self.tracks.is_empty()
            && self.tracks == group.animations
            && self.placement == Some(base)
        {
            return Ok(());
        }
        for track in self.tracks.drain(..) {
            match track.property {
                CompositionProperty::Opacity(_) => visual.StopAnimation(h!("Opacity"))?,
                CompositionProperty::Translation(_) => visual.StopAnimation(h!("Offset"))?,
                CompositionProperty::Scale(..) => {
                    visual.StopAnimation(h!("Scale"))?;
                    visual.SetScale(Vector3 {
                        X: 1.,
                        Y: 1.,
                        Z: 1.,
                    })?;
                    visual.SetCenterPoint(Vector3::default())?;
                }
            }
        }
        visual.SetOffset(placement.offset)?;
        visual.SetOpacity(placement.opacity)?;
        self.placement = Some(base);
        for &track in &group.animations {
            Self::start(compositor, visual, group, &placement, track)?;
            self.tracks.push(track);
        }
        Ok(())
    }

    fn start(
        compositor: &Compositor,
        visual: &LayerVisual,
        group: &CompositionGroup,
        placement: &Placement,
        track: CompositionTrack,
    ) -> Result<()> {
        let [x1, y1, x2, y2] = track.curve.map(|v| v as f32);
        let easing = compositor
            .CreateCubicBezierEasingFunction(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 })?;
        let duration = TimeSpan {
            Duration: (track.duration * 1e7) as i64,
        };
        let vector = |name: &HSTRING, [from, to]: [Vector3; 2]| -> Result<()> {
            let animation = compositor.CreateVector3KeyFrameAnimation()?;
            animation.SetDuration(duration)?;
            animation.InsertKeyFrame(0., from)?;
            animation.InsertKeyFrameWithEasingFunction(1., to, &easing)?;
            visual.StartAnimation(name, &animation)
        };
        let property = match track.property {
            CompositionProperty::Opacity(values) => {
                let [from, to] = values.map(|v| v as f32 * placement.opacity);
                let animation = compositor.CreateScalarKeyFrameAnimation()?;
                animation.SetDuration(duration)?;
                animation.InsertKeyFrame(0., from)?;
                animation.InsertKeyFrameWithEasingFunction(1., to, &easing)?;
                visual.StartAnimation(h!("Opacity"), &animation)?;
                h!("Opacity")
            }
            CompositionProperty::Translation(values) => {
                let [a, b, c, d] = group.linear;
                vector(
                    h!("Offset"),
                    values.map(|[x, y]| Vector3 {
                        X: placement.offset.X + a * x as f32 + c * y as f32,
                        Y: placement.offset.Y + b * x as f32 + d * y as f32,
                        Z: 0.,
                    }),
                )?;
                h!("Offset")
            }
            CompositionProperty::Scale(values, [x, y]) => {
                visual.SetCenterPoint(Vector3 {
                    X: (x - group.bounds_origin[0]) as f32,
                    Y: (y - group.bounds_origin[1]) as f32,
                    Z: 0.,
                })?;
                vector(
                    h!("Scale"),
                    values.map(|s| Vector3 {
                        X: s as f32,
                        Y: s as f32,
                        Z: 1.,
                    }),
                )?;
                h!("Scale")
            }
        };
        if let Ok(controller) = visual.TryGetAnimationController(property) {
            controller.SetProgress(track.progress() as f32)?;
        }
        Ok(())
    }
}
