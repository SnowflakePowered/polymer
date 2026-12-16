use crate::input::HostInputEvent;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct ProcessId(pub u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct GuestWindowId(pub i64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HotkeyChord {
    pub modifiers: Vec<String>,
    pub key: String,
}

impl HotkeyChord {
    pub fn dispatch<K: Copy>(
        &self,
        resolve: impl Fn(&str) -> std::io::Result<K>,
        mut send: impl FnMut(K, bool),
    ) -> std::io::Result<()> {
        let keys = self
            .modifiers
            .iter()
            .chain(std::iter::once(&self.key))
            .map(|code| resolve(code))
            .collect::<std::io::Result<Vec<_>>>()?;
        for &key in &keys {
            send(key, true);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        for &key in keys.iter().rev() {
            send(key, false);
        }
        Ok(())
    }
}

pub enum GuestInput {
    Host(HostInputEvent),
    Hotkey {
        window: GuestWindowId,
        chord: HotkeyChord,
    },
}
