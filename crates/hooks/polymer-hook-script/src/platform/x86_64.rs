use crate::native::Native;

pub(crate) struct Detour;

impl Detour {
    pub(crate) fn new(_target: usize, _replacement: Native) -> Self {
        Self
    }

    pub(crate) fn enable(&self) -> bool {
        false
    }

    pub(crate) fn trampoline(&self) -> usize {
        0
    }
}
