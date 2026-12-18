use std::io;

pub struct DefaultOutputWatcher;

impl DefaultOutputWatcher {
    pub fn new(_on_change: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "watching the default audio output is not supported on Linux",
        ))
    }
}
