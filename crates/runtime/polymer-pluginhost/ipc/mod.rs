use deno_core::{
    AsyncRefCell, CancelFuture, CancelHandle, JsBuffer, OpState, RcRef, Resource, ResourceId,
    ToJsBuffer, op2,
};
use deno_error::JsErrorBox;
use std::{borrow::Cow, cell::RefCell, path::PathBuf, rc::Rc};
use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf};

#[cfg(windows)]
type PipeStream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(unix)]
type PipeStream = tokio::net::UnixStream;

const READ_CHUNK: usize = 64 * 1024;

/// The pipe-name patterns from `[plugin.permissions.ipc].pipes`.
pub(crate) struct IpcPermissions(Vec<glob::Pattern>);

impl IpcPermissions {
    pub(crate) fn new(pipes: &[String]) -> Self {
        Self(
            pipes
                .iter()
                .filter_map(|pipe| glob::Pattern::new(pipe).ok())
                .collect(),
        )
    }

    fn path(&self, name: &str) -> Result<PathBuf, JsErrorBox> {
        let plain = name.split('/').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && !segment.contains(['\\', ':'])
        });
        let options = glob::MatchOptions {
            require_literal_separator: true,
            ..Default::default()
        };
        if !plain
            || !self
                .0
                .iter()
                .any(|pattern| pattern.matches_with(name, options))
        {
            return Err(JsErrorBox::new(
                "NotCapable",
                format!("pipe '{name}' is not allowed by [plugin.permissions.ipc]"),
            ));
        }
        #[cfg(windows)]
        let path = PathBuf::from(format!(r"\\.\pipe\{}", name.replace('/', "\\")));
        #[cfg(unix)]
        let path = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
            .into_iter()
            .find_map(std::env::var_os)
            .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
            .join(name);
        Ok(path)
    }
}

struct IpcPipe {
    reader: AsyncRefCell<ReadHalf<PipeStream>>,
    writer: AsyncRefCell<WriteHalf<PipeStream>>,
    cancel: CancelHandle,
}

impl Resource for IpcPipe {
    fn name(&self) -> Cow<'_, str> {
        "ipcPipe".into()
    }

    fn close(self: Rc<Self>) {
        self.cancel.cancel();
    }
}

impl IpcPipe {
    fn from_state(state: &Rc<RefCell<OpState>>, rid: ResourceId) -> Result<Rc<Self>, JsErrorBox> {
        state
            .borrow()
            .resource_table
            .get::<Self>(rid)
            .map_err(JsErrorBox::from_err)
    }

    async fn open(path: PathBuf) -> std::io::Result<PipeStream> {
        #[cfg(windows)]
        return tokio::net::windows::named_pipe::ClientOptions::new().open(path);
        #[cfg(unix)]
        return tokio::net::UnixStream::connect(path).await;
    }
}

#[op2]
#[smi]
async fn op_ipc_connect(
    state: Rc<RefCell<OpState>>,
    #[string] name: String,
) -> Result<ResourceId, JsErrorBox> {
    let path = state.borrow().borrow::<IpcPermissions>().path(&name)?;
    let stream = IpcPipe::open(path).await.map_err(JsErrorBox::from_err)?;
    let (reader, writer) = tokio::io::split(stream);
    Ok(state.borrow_mut().resource_table.add(IpcPipe {
        reader: AsyncRefCell::new(reader),
        writer: AsyncRefCell::new(writer),
        cancel: CancelHandle::new(),
    }))
}

/// The next bytes from the pipe, or `null` once its other end has closed.
#[op2]
#[serde]
async fn op_ipc_read(
    state: Rc<RefCell<OpState>>,
    #[smi] rid: ResourceId,
) -> Result<Option<ToJsBuffer>, JsErrorBox> {
    let pipe = IpcPipe::from_state(&state, rid)?;
    let mut reader = RcRef::map(&pipe, |pipe| &pipe.reader).borrow_mut().await;
    let mut buffer = vec![0; READ_CHUNK];
    let read = reader
        .read(&mut buffer)
        .or_cancel(RcRef::map(&pipe, |pipe| &pipe.cancel))
        .await
        .map_err(JsErrorBox::from_err)?
        .map_err(JsErrorBox::from_err)?;
    if read == 0 {
        return Ok(None);
    }
    buffer.truncate(read);
    Ok(Some(buffer.into()))
}

#[op2]
async fn op_ipc_write(
    state: Rc<RefCell<OpState>>,
    #[smi] rid: ResourceId,
    #[buffer] bytes: JsBuffer,
) -> Result<(), JsErrorBox> {
    let pipe = IpcPipe::from_state(&state, rid)?;
    let mut writer = RcRef::map(&pipe, |pipe| &pipe.writer).borrow_mut().await;
    writer
        .write_all(&bytes)
        .or_cancel(RcRef::map(&pipe, |pipe| &pipe.cancel))
        .await
        .map_err(JsErrorBox::from_err)?
        .map_err(JsErrorBox::from_err)
}

deno_core::extension!(polymer_ipc,
    ops = [op_ipc_connect, op_ipc_read, op_ipc_write],
    esm_entry_point = "ext:polymer_ipc/00_ipc.js",
    esm = [dir "ipc/js", "00_ipc.js"],
    options = { permissions: IpcPermissions },
    state = |state, options| state.put(options.permissions),
);

pub(crate) fn extension(permissions: IpcPermissions) -> deno_core::Extension {
    polymer_ipc::init(permissions)
}
