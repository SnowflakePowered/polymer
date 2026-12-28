use kurbo::{Affine, Point};
use objc2_core_foundation::CGAffineTransform;
use objc2_foundation::{NSNumber, NSString, NSValue, ns_string};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, CATransform3D,
    NSValueCATransform3DAdditions, kCAFillModeForwards,
};
use polymer_composition::{CompositionProperty, CompositionTrack, ShellCompositionGroup};
use std::cell::Cell;

#[derive(Default)]
pub(super) struct Playing {
    opacity: Cell<Option<(CompositionTrack, f32)>>,
    transform: Cell<Option<(CompositionTrack, Affine, Point, f64)>>,
}

impl Playing {
    pub(super) fn apply(&self, layer: &CALayer, group: &ShellCompositionGroup, scale: f64) {
        let mut opacity = None;
        let mut transform = None;
        for &track in &group.animations {
            match track.property {
                CompositionProperty::Opacity(_) => opacity = Some((track, group.opacity)),
                _ => transform = Some((track, group.transform, group.bounds.origin(), scale)),
            }
        }
        if self.opacity.replace(opacity) != opacity {
            let key = ns_string!("opacity");
            if let Some((track, value)) = opacity
                && let CompositionProperty::Opacity([a, b]) = track.property
            {
                let number = |x: f64| NSNumber::new_f64((x * f64::from(value)).clamp(0., 1.));
                Self::start(layer, key, track, &number(a), &number(b));
            } else {
                layer.removeAnimationForKey(key);
            }
        }
        if self.transform.replace(transform) != transform {
            let key = ns_string!("transform");
            if let Some((track, base, origin, scale)) = transform {
                let matrix = |t| {
                    let pose = base * track.property.transform(t).unwrap_or(Affine::IDENTITY);
                    let delta = (pose * origin - base * origin) / scale;
                    let [a, b, c, d, ..] = pose.as_coeffs();
                    let transform = CATransform3D::new_affine_transform(CGAffineTransform {
                        a,
                        b,
                        c,
                        d,
                        tx: delta.x,
                        ty: delta.y,
                    });
                    unsafe { NSValue::valueWithCATransform3D(transform) }
                };
                Self::start(layer, key, track, &matrix(0.), &matrix(1.));
            } else {
                layer.removeAnimationForKey(key);
            }
        }
    }

    fn start(
        layer: &CALayer,
        key: &NSString,
        track: CompositionTrack,
        from: &NSValue,
        to: &NSValue,
    ) {
        let animation = CABasicAnimation::animationWithKeyPath(Some(key));
        let [x1, y1, x2, y2] = track.curve.map(|n| n as f32);
        let easing = CAMediaTimingFunction::functionWithControlPoints(x1, y1, x2, y2);
        animation.setTimingFunction(Some(&easing));
        animation.setDuration(track.duration);
        animation.setTimeOffset(track.progress() * track.duration);
        animation.setRemovedOnCompletion(false);
        unsafe {
            animation.setFromValue(Some(from));
            animation.setToValue(Some(to));
            animation.setFillMode(kCAFillModeForwards);
        }
        layer.addAnimation_forKey(&animation, Some(key));
    }
}
