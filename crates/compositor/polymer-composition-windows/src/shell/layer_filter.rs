use super::backdrop::{D2D1_BORDER_MODE_SOFT, DEVIATION, GaussianBlurEffect};
use polymer_composition::{CompositionFilter, CompositionFilterStep};
use std::collections::HashMap;
use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    UI::Composition::{
        CompositionEffectBrush, CompositionEffectFactory, CompositionEffectSourceParameter,
        Compositor, LayerVisual,
    },
    Win32::{
        Foundation::{E_BOUNDS, E_INVALIDARG},
        System::WinRT::Graphics::Direct2D::{
            GRAPHICS_EFFECT_PROPERTY_MAPPING, IGraphicsEffectD2D1Interop,
            IGraphicsEffectD2D1Interop_Impl,
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR, implement},
};
use windows_collections::IIterable;

const CLSID_D2D1_COLOR_MATRIX: GUID = GUID::from_u128(0x921f03d6_641c_47df_852d_b4bb6153ae11);
const D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED: u32 = 1;
const STEPS: f32 = 256.0;

type MatrixKey = [i32; 20];

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct ColorMatrixEffect {
    matrix: [f32; 20],
    source: IGraphicsEffectSource,
}

impl IGraphicsEffect_Impl for ColorMatrixEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(HSTRING::from("ColorFilter"))
    }

    fn SetName(&self, _: &HSTRING) -> windows::core::Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for ColorMatrixEffect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for ColorMatrixEffect_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_D2D1_COLOR_MATRIX)
    }

    fn GetNamedPropertyMapping(
        &self,
        _: &PCWSTR,
        _: *mut u32,
        _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows::core::Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> windows::core::Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        match index {
            0 => {
                let transposed: [f32; 20] =
                    std::array::from_fn(|index| self.matrix[(index % 4) * 5 + index / 4]);
                PropertyValue::CreateSingleArray(&transposed)?.cast()
            }
            1 => PropertyValue::CreateUInt32(D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED)?.cast(),
            2 => PropertyValue::CreateBoolean(true)?.cast(),
            _ => Err(E_BOUNDS.into()),
        }
    }

    fn GetSource(&self, index: u32) -> windows::core::Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_BOUNDS.into())
        }
    }

    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum StepKey {
    Blur,
    ColorMatrix(MatrixKey),
}

struct Applied {
    key: Vec<StepKey>,
    brush: CompositionEffectBrush,
}

#[derive(Default)]
pub(super) struct LayerFilters {
    factories: HashMap<Vec<StepKey>, CompositionEffectFactory>,
    applied: HashMap<u64, Applied>,
}

impl LayerFilters {
    const MIN_BLUR: f32 = 0.125;

    pub fn apply(
        &mut self,
        compositor: &Compositor,
        group: u64,
        visual: &LayerVisual,
        filter: Option<&CompositionFilter>,
    ) -> windows::core::Result<()> {
        let steps = filter
            .into_iter()
            .flat_map(|filter| filter.steps.iter().copied())
            .filter(|step| !matches!(step, CompositionFilterStep::Blur(deviation) if *deviation < Self::MIN_BLUR))
            .collect::<Vec<_>>();
        if steps.is_empty() {
            if self.applied.remove(&group).is_some() {
                visual.SetEffect(None::<&CompositionEffectBrush>)?;
            }
            return Ok(());
        }
        let key = steps
            .iter()
            .map(|step| match step {
                CompositionFilterStep::Blur(_) => StepKey::Blur,
                CompositionFilterStep::ColorMatrix(matrix) => {
                    StepKey::ColorMatrix(matrix.map(|value| (value * STEPS).round() as i32))
                }
            })
            .collect::<Vec<_>>();
        let brush = match self.applied.get(&group) {
            Some(applied) if applied.key == key => applied.brush.clone(),
            _ => {
                let factory = match self.factories.get(&key) {
                    Some(factory) => factory.clone(),
                    None => {
                        let factory = Self::factory(compositor, &key)?;
                        self.factories.insert(key.clone(), factory.clone());
                        factory
                    }
                };
                let brush = factory.CreateBrush()?;
                visual.SetEffect(&brush)?;
                self.applied.insert(
                    group,
                    Applied {
                        key,
                        brush: brush.clone(),
                    },
                );
                brush
            }
        };
        let properties = brush.Properties()?;
        let blurs = steps.iter().filter_map(|step| match step {
            CompositionFilterStep::Blur(deviation) => Some(*deviation),
            CompositionFilterStep::ColorMatrix(_) => None,
        });
        for (index, deviation) in blurs.enumerate() {
            properties.InsertScalar(
                &HSTRING::from(format!("Blur{index}.{DEVIATION}")),
                deviation,
            )?;
        }
        Ok(())
    }

    fn factory(
        compositor: &Compositor,
        key: &[StepKey],
    ) -> windows::core::Result<CompositionEffectFactory> {
        let mut source: IGraphicsEffectSource =
            CompositionEffectSourceParameter::Create(&HSTRING::from("Layer"))?.cast()?;
        let mut animatable = Vec::new();
        for step in key {
            source = match step {
                StepKey::Blur => {
                    let name = format!("Blur{}", animatable.len());
                    animatable.push(HSTRING::from(format!("{name}.{DEVIATION}")));
                    IGraphicsEffect::from(GaussianBlurEffect {
                        name: HSTRING::from(name),
                        deviation: 0.0,
                        border: D2D1_BORDER_MODE_SOFT,
                        source,
                    })
                    .cast()?
                }
                StepKey::ColorMatrix(matrix) => IGraphicsEffect::from(ColorMatrixEffect {
                    matrix: matrix.map(|value| value as f32 / STEPS),
                    source,
                })
                .cast()?,
            };
        }
        compositor.CreateEffectFactoryWithProperties(
            &source.cast::<IGraphicsEffect>()?,
            &IIterable::<HSTRING>::from(animatable),
        )
    }

    pub fn retain(&mut self, mut live: impl FnMut(u64) -> bool) {
        self.applied.retain(|group, _| live(*group));
        let applied = &self.applied;
        self.factories
            .retain(|key, _| applied.values().any(|applied| &applied.key == key));
    }
}
