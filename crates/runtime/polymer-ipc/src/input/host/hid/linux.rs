use std::io;

pub(super) enum Server {}
impl Server {
    pub fn bind(_name: &str) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "raw HID passthrough is not supported on Linux",
        ))
    }
    pub async fn connect(self) -> io::Result<(Self, Self)> {
        match self {}
    }
    pub async fn read(&mut self, _output: &mut [u8]) -> io::Result<usize> {
        match *self {}
    }
    pub async fn write_all(&mut self, _bytes: &[u8]) -> io::Result<()> {
        match *self {}
    }
}
