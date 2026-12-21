use parking_lot::Mutex;
use polymer_ipc::xpc::{Connection, Listener};
use polymer_vfs::PreparedFilesystem;
use polymer_vfs_server::Session;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

pub(crate) struct Server {
    pub token: [u8; 32],
    listener: Listener,
    stopping: Arc<AtomicBool>,
    connection: Arc<Mutex<Option<Connection>>>,
    worker: Option<JoinHandle<()>>,
}
impl Server {
    pub fn start(filesystem: Arc<PreparedFilesystem>) -> io::Result<Self> {
        let token: [u8; 32] = rand::random();
        let name: String = token.iter().map(|byte| format!("{byte:02x}")).collect();
        let listener = Listener::bind(&name)?;
        let stopping = Arc::new(AtomicBool::new(false));
        let connection = Arc::new(Mutex::new(None));
        let stop = stopping.clone();
        let peer = connection.clone();
        let acceptor = listener.clone();
        let worker = thread::Builder::new()
            .name("polymer-fskit".into())
            .spawn(move || {
                while let Ok(connection) = acceptor.accept() {
                    *peer.lock() = Some(connection.clone());
                    if stop.load(Ordering::Acquire) {
                        connection.close();
                        break;
                    }
                    let session = Session::new(filesystem.clone());
                    let workers =
                        thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
                    thread::scope(|scope| {
                        for index in 1..workers {
                            let session = &session;
                            let connection = &connection;
                            let _ = thread::Builder::new()
                                .name(format!("polymer-fskit-{index}"))
                                .spawn_scoped(scope, move || {
                                    if Self::serve(session, connection).is_err() {
                                        connection.close();
                                    }
                                });
                        }
                        if Self::serve(&session, &connection).is_err() {
                            connection.close();
                        }
                    });
                    connection.close();
                    peer.lock().take();
                }
            })?;
        Ok(Self {
            token,
            listener,
            stopping,
            connection,
            worker: Some(worker),
        })
    }
    fn serve(session: &Session, connection: &Connection) -> io::Result<()> {
        loop {
            let call = connection.receive_call(None)?;
            let (reply, file) = session.handle(&call.data)?;
            call.reply_with_file(&reply, file);
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.listener.close();
        if let Some(connection) = self.connection.lock().take() {
            connection.close();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
