use std::io;

#[cfg(target_os = "linux")]
use crate::bluez::BluezAdapter;
use crate::watcher::Arguments;
#[cfg(windows)]
use crate::{game_bar::GameBarControllerShortcut, steam::SteamGuideButtonFocus};

pub trait LifecycleAdjustment {
    fn applicable(arguments: &Arguments) -> io::Result<bool>
    where
        Self: Sized;

    fn disable(arguments: &Arguments) -> io::Result<Self>
    where
        Self: Sized;

    fn restore(&mut self) -> io::Result<()>;
}

#[derive(Default)]
pub struct LifecycleAdjustments {
    applied: Vec<Box<dyn LifecycleAdjustment>>,
}

impl LifecycleAdjustments {
    pub fn new(arguments: &Arguments) -> io::Result<Self> {
        let mut adjustments = Self::default();
        #[cfg(windows)]
        adjustments.disable::<GameBarControllerShortcut>(arguments)?;
        #[cfg(windows)]
        adjustments.disable::<SteamGuideButtonFocus>(arguments)?;
        #[cfg(target_os = "linux")]
        adjustments.disable::<BluezAdapter>(arguments)?;
        Ok(adjustments)
    }

    fn disable<T: LifecycleAdjustment + 'static>(
        &mut self,
        arguments: &Arguments,
    ) -> io::Result<()> {
        if T::applicable(arguments)? {
            self.applied.push(Box::new(T::disable(arguments)?));
        }
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        let mut first_error = None;
        while let Some(mut adjustment) = self.applied.pop() {
            if let Err(error) = adjustment.restore()
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for LifecycleAdjustments {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}
