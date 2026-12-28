use super::{DomTreeExt, ShellDocument, ShellFrame, bands::TRANSFORM_GROUP};
use blitz_dom::NodeId;
use kurbo::Affine;
use polymer_composition::{CompositionProperty, CompositionTrack};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use style::values::computed::CSSPixelLength;

#[derive(Deserialize)]
pub(crate) struct Playback {
    remaining: Option<f64>,
    ready: bool,
    motion: Option<Motion>,
}

#[derive(Deserialize)]
struct Motion {
    duration: f64,
    sample: Option<f64>,
    offset: f64,
    curve: [f64; 4],
    opacity: Option<[f64; 2]>,
    transform: Option<Transform>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Transform {
    Scale([f64; 2]),
    TranslateX([f64; 2]),
    TranslateY([f64; 2]),
    PercentX([f64; 2]),
    PercentY([f64; 2]),
}

struct Scheduled {
    node: NodeId,
    start: Instant,
    deadline: Option<Instant>,
    ready: bool,
    motion: Option<Motion>,
}

#[derive(Default)]
pub(crate) struct Animations(BTreeMap<u32, Scheduled>);

impl Animations {
    pub(crate) fn schedule(&mut self, node: NodeId, id: u32, playback: Option<Playback>) -> bool {
        let Some(playback) = playback else {
            self.0.remove(&id);
            return false;
        };
        let start = Instant::now();
        let deadline = playback
            .remaining
            .and_then(|ms| Duration::try_from_secs_f64(ms / 1000.).ok())
            .and_then(|time| start.checked_add(time));
        let motion = playback
            .motion
            .filter(|_| cfg!(any(windows, target_os = "macos", target_os = "linux")));
        let native = motion.is_some();
        self.0.insert(
            id,
            Scheduled {
                node,
                start,
                deadline,
                ready: playback.ready,
                motion,
            },
        );
        native
    }

    pub(crate) fn sample(&mut self, id: u32, progress: f64) {
        if let Some(item) = self.0.get_mut(&id)
            && let Some(motion) = &mut item.motion
        {
            motion.sample = Some(progress);
        }
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.0
            .values()
            .filter_map(|item| {
                if item.ready {
                    Some(item.start)
                } else {
                    item.deadline
                }
            })
            .min()
    }

    pub(super) fn events(&mut self, frame: Option<&ShellFrame>) -> Vec<(u32, &'static str)> {
        let now = Instant::now();
        let mut events = Vec::new();
        self.0.retain(|&id, item| {
            if item.motion.is_some()
                && frame.is_some_and(|frame| {
                    !frame.composition_groups.iter().any(|group| {
                        group.id == (TRANSFORM_GROUP | item.node.as_u64())
                            && group.blend == peniko::Mix::Normal
                    })
                })
            {
                events.push((id, "fallback"));
                return false;
            }
            if std::mem::take(&mut item.ready) {
                events.push((id, "ready"));
            }
            if item.deadline.is_some_and(|deadline| deadline <= now) {
                events.push((id, "finish"));
                return false;
            }
            item.deadline.is_some() || item.motion.is_some()
        });
        events
    }
}

impl Motion {
    fn properties(
        &self,
        node: Option<&blitz_dom::Node>,
    ) -> impl Iterator<Item = CompositionProperty> {
        let transform = self.transform.as_ref().zip(node).map(|(transform, node)| {
            let size = node.final_layout().size;
            let x = |v: [f64; 2]| CompositionProperty::Translation(v.map(|n| [n, 0.]));
            let y = |v: [f64; 2]| CompositionProperty::Translation(v.map(|n| [0., n]));
            match transform {
                Transform::Scale(v) => {
                    let center = node
                        .primary_styles()
                        .map(|styles| {
                            let origin = &styles.get_box().transform_origin;
                            [
                                origin
                                    .horizontal
                                    .resolve(CSSPixelLength::new(size.width))
                                    .px()
                                    .into(),
                                origin
                                    .vertical
                                    .resolve(CSSPixelLength::new(size.height))
                                    .px()
                                    .into(),
                            ]
                        })
                        .unwrap_or_default();
                    CompositionProperty::Scale(*v, center)
                }
                Transform::TranslateX(v) => x(*v),
                Transform::TranslateY(v) => y(*v),
                Transform::PercentX(v) => x(v.map(|n| n * f64::from(size.width) / 100.)),
                Transform::PercentY(v) => y(v.map(|n| n * f64::from(size.height) / 100.)),
            }
        });
        self.opacity
            .map(CompositionProperty::Opacity)
            .into_iter()
            .chain(transform)
    }
}

impl ShellDocument {
    pub(crate) fn css_targets(
        &mut self,
        scope: NodeId,
        subtree: bool,
    ) -> (Vec<f64>, Vec<blitz_traits::events::DomEvent>) {
        if self.needs_resolve {
            self.resolve_document(false);
        }
        let doc = self.document.as_mut();
        let mut events = Vec::new();
        let mut pending = Vec::new();
        while let Some(event) = doc.pop_pending_event() {
            if matches!(
                event.name(),
                "animationstart"
                    | "animationiteration"
                    | "animationend"
                    | "animationcancel"
                    | "transitionrun"
                    | "transitionstart"
                    | "transitionend"
                    | "transitioncancel"
            ) {
                events.push(event);
            } else {
                pending.push(event);
            }
        }
        for event in pending {
            doc.queue_event(event);
        }
        let doc = self.base();
        let candidate = |node: &blitz_dom::Node| {
            node.element_data().is_some_and(|el| {
                el.may_have_animations
                    .load(std::sync::atomic::Ordering::Relaxed)
            })
        };
        let ids = if subtree {
            doc.tree()
                .iter()
                .filter(|(id, node)| candidate(node) && doc.is_descendant(*id, scope, true))
                .map(|(id, _)| self.script_id(id) as f64)
                .collect()
        } else if doc.get_node(scope).is_some_and(candidate) {
            vec![self.script_id(scope) as f64]
        } else {
            Vec::new()
        };
        (ids, events)
    }

    fn tracks(&self, id: NodeId) -> impl Iterator<Item = (CompositionTrack, Option<f64>)> + '_ {
        self.animations
            .0
            .values()
            .filter(move |item| item.node == id)
            .flat_map(move |item| {
                item.motion.iter().flat_map(move |motion| {
                    motion
                        .properties(self.base().get_node(id))
                        .map(move |property| {
                            (
                                CompositionTrack {
                                    start: item.start,
                                    duration: motion.duration / 1000.,
                                    offset: motion.offset,
                                    curve: motion.curve,
                                    property,
                                },
                                motion.sample,
                            )
                        })
                })
            })
    }

    pub(super) fn apply_tracks(&self, frame: &mut ShellFrame) {
        if self.animations.0.is_empty() {
            return;
        }
        let scale = f64::from(self.scale_factor);
        for group in &mut frame.composition_groups {
            if group.id & TRANSFORM_GROUP != TRANSFORM_GROUP {
                continue;
            }
            for (mut track, sample) in self.tracks(NodeId::from_u64(group.id & !TRANSFORM_GROUP)) {
                match &mut track.property {
                    CompositionProperty::Translation(values) => {
                        values.iter_mut().flatten().for_each(|v| *v *= scale)
                    }
                    CompositionProperty::Scale(_, center) => {
                        center.iter_mut().for_each(|v| *v *= scale)
                    }
                    _ => {}
                }
                if let Some(t) = sample {
                    if let CompositionProperty::Opacity([a, b]) = track.property {
                        group.opacity *= (a + (b - a) * t).clamp(0., 1.) as f32;
                    } else if let Some(transform) = track.property.transform(t) {
                        group.transform *= transform;
                    }
                } else {
                    group.animations.push(track);
                }
            }
        }
    }

    pub(crate) fn animated_value(&self, id: NodeId, name: &str) -> Option<String> {
        if self.animations.0.is_empty() {
            return None;
        }
        if name == "transform" {
            let [s, _, _, _, x, y] = self.animated_transform(id)?.as_coeffs();
            return Some(if s == 1. {
                format!("translate({x}px, {y}px)")
            } else {
                format!("scale({s})")
            });
        }
        if name != "opacity" {
            return None;
        }
        self.tracks(id)
            .find_map(|(track, sample)| match track.property {
                CompositionProperty::Opacity([a, b]) => Some(
                    (a + (b - a) * sample.unwrap_or_else(|| track.sample_at(Instant::now())))
                        .clamp(0., 1.)
                        .to_string(),
                ),
                _ => None,
            })
    }

    pub(super) fn animated_transform(&self, id: NodeId) -> Option<Affine> {
        if self.animations.0.is_empty() {
            return None;
        }
        self.tracks(id).find_map(|(track, sample)| {
            track
                .property
                .transform(sample.unwrap_or_else(|| track.sample_at(Instant::now())))
        })
    }
}
