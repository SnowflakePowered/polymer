pub mod battery;
pub mod ctr;
pub mod dreamcast;
mod es;
pub mod gamecube;
pub mod megacd;
pub mod memorycard;
pub mod n64;
pub mod nsw;
pub mod ps1;
pub mod ps2;
pub mod ps3;
pub mod psp;
pub mod saturn;
pub(crate) mod sony;
pub mod vita;
pub mod wii;
pub mod wiiu;

impl dyn crate::nand::composition::NandComposer {
    pub(crate) fn for_platform(
        platform: &str,
    ) -> Option<(
        &'static dyn crate::nand::composition::NandComposer,
        &'static [crate::structure::StructureEntry<'static>],
    )> {
        match platform {
            nsw::SwitchNand::PLATFORM => Some((&nsw::SwitchLayout, nsw::SwitchNand::STRUCTURE)),
            vita::VitaNand::PLATFORM => {
                Some((&vita::composer::VitaComposer, vita::VitaNand::STRUCTURE))
            }
            ps3::Ps3Nand::PLATFORM => Some((&ps3::composer::Ps3Composer, ps3::Ps3Nand::STRUCTURE)),
            wii::WiiNand::PLATFORM => Some((&wii::composer::WiiComposer, wii::WiiNand::STRUCTURE)),
            ctr::CtrNand::PLATFORM | ctr::CtrNand::NEW_PLATFORM => {
                Some((&ctr::composer::CtrComposer, ctr::CtrNand::STRUCTURE))
            }
            wiiu::nand::WiiUNand::PLATFORM => Some((
                &wiiu::composer::WiiUComposer,
                wiiu::nand::WiiUNand::STRUCTURE,
            )),
            _ => None,
        }
    }
}

pub use crate::savegame::id::{
    DreamcastProductId, GameCubeDiscId, Nintendo64GameCode, NintendoTitleId, SonyProductCode,
};
