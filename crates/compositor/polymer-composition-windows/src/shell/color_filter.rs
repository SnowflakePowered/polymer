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

#[derive(Default)]
pub(super) struct ColorFilters {
    factories: HashMap<MatrixKey, CompositionEffectFactory>,
    applied: HashMap<u64, MatrixKey>,
}

impl ColorFilters {
    pub fn apply(
        &mut self,
        compositor: &Compositor,
        group: u64,
        visual: &LayerVisual,
        matrix: Option<[f32; 20]>,
    ) -> windows::core::Result<()> {
        let Some(matrix) = matrix else {
            if self.applied.remove(&group).is_some() {
                visual.SetEffect(None::<&CompositionEffectBrush>)?;
            }
            return Ok(());
        };
        let key = matrix.map(|value| (value * STEPS).round() as i32);
        if self.applied.get(&group) == Some(&key) {
            return Ok(());
        }
        let factory = match self.factories.get(&key) {
            Some(factory) => factory.clone(),
            None => {
                let effect: IGraphicsEffect = ColorMatrixEffect {
                    matrix: key.map(|value| value as f32 / STEPS),
                    source: CompositionEffectSourceParameter::Create(&HSTRING::from("Layer"))?
                        .cast()?,
                }
                .into();
                let factory = compositor.CreateEffectFactory(&effect)?;
                self.factories.insert(key, factory.clone());
                factory
            }
        };
        visual.SetEffect(&factory.CreateBrush()?)?;
        self.applied.insert(group, key);
        Ok(())
    }

    pub fn retain(&mut self, mut live: impl FnMut(u64) -> bool) {
        self.applied.retain(|group, _| live(*group));
    }
}
