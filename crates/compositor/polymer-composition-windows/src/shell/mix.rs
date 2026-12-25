//! Native `mix-blend-mode: screen` for promoted shell groups.

use std::collections::HashMap;
use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    UI::Composition::{
        CompositionEffectFactory, CompositionEffectSourceParameter, CompositionStretch,
        CompositionVisualSurface, Compositor, LayerVisual, SpriteVisual,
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
use windows_numerics::{Matrix4x4, Vector2, Vector3};

const CLSID_D2D1_BLEND: GUID = GUID::from_u128(0x81c5b77b_13f8_4cdd_ad20_c890547ac65d);
const D2D1_BLEND_MODE_SCREEN: u32 = 1;
const BACKDROP: &str = "Backdrop";
const LAYER: &str = "Layer";

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct ScreenEffect {
    backdrop: IGraphicsEffectSource,
    layer: IGraphicsEffectSource,
}

impl IGraphicsEffect_Impl for ScreenEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(HSTRING::from("Screen"))
    }

    fn SetName(&self, _: &HSTRING) -> windows::core::Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for ScreenEffect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for ScreenEffect_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_D2D1_BLEND)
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
        Ok(1)
    }

    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateUInt32(D2D1_BLEND_MODE_SCREEN)?.cast(),
            _ => Err(E_BOUNDS.into()),
        }
    }

    fn GetSource(&self, index: u32) -> windows::core::Result<IGraphicsEffectSource> {
        match index {
            0 => Ok(self.backdrop.clone()),
            1 => Ok(self.layer.clone()),
            _ => Err(E_BOUNDS.into()),
        }
    }

    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(2)
    }
}

/// Where a screen-blended group is drawn: a sprite in the group's place, screening a
/// capture of the group's layer, kept out of the tree, over what lies beneath it.
struct Mixed {
    visual: SpriteVisual,
    surface: CompositionVisualSurface,
}

/// How a group is placed in its parent.
pub(super) struct Placement {
    pub offset: Vector3,
    pub transform: Matrix4x4,
    pub size: Vector2,
    pub opacity: f32,
}

#[derive(Default)]
pub(super) struct Mixes {
    factory: Option<CompositionEffectFactory>,
    mixed: HashMap<u64, Mixed>,
}

impl Mixes {
    pub fn visual(&self, group: u64) -> Option<&SpriteVisual> {
        self.mixed.get(&group).map(|mixed| &mixed.visual)
    }

    /// Draws `group`'s `layer` screened over what lies beneath it, placed by `placement`.
    pub fn update(
        &mut self,
        compositor: &Compositor,
        group: u64,
        layer: &LayerVisual,
        placement: Placement,
    ) -> windows::core::Result<()> {
        if !self.mixed.contains_key(&group) {
            let factory = match &self.factory {
                Some(factory) => factory.clone(),
                None => {
                    let effect: IGraphicsEffect = ScreenEffect {
                        backdrop: CompositionEffectSourceParameter::Create(&HSTRING::from(
                            BACKDROP,
                        ))?
                        .cast()?,
                        layer: CompositionEffectSourceParameter::Create(&HSTRING::from(LAYER))?
                            .cast()?,
                    }
                    .into();
                    let factory = compositor.CreateEffectFactory(&effect)?;
                    self.factory = Some(factory.clone());
                    factory
                }
            };
            let surface = compositor.CreateVisualSurface()?;
            surface.SetSourceVisual(layer)?;
            let captured = compositor.CreateSurfaceBrushWithSurface(&surface)?;
            captured.SetStretch(CompositionStretch::None)?;
            let brush = factory.CreateBrush()?;
            brush
                .SetSourceParameter(&HSTRING::from(BACKDROP), &compositor.CreateBackdropBrush()?)?;
            brush.SetSourceParameter(&HSTRING::from(LAYER), &captured)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&brush)?;
            self.mixed.insert(group, Mixed { visual, surface });
        }
        let mixed = &self.mixed[&group];
        mixed.surface.SetSourceSize(placement.size)?;
        mixed.visual.SetOffset(placement.offset)?;
        mixed.visual.SetTransformMatrix(placement.transform)?;
        mixed.visual.SetSize(placement.size)?;
        mixed.visual.SetOpacity(placement.opacity)?;
        Ok(())
    }

    pub fn retain(&mut self, mut live: impl FnMut(u64) -> bool) {
        self.mixed.retain(|group, _| live(*group));
    }
}
