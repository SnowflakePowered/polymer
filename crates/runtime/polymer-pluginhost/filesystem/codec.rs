use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use deno_core::{JsRuntime, ModuleSpecifier, PollEventLoopOptions, RuntimeOptions, serde_v8, v8};
use polymer_consolestorage::{
    DirectoryBuild, DirectoryCodec, DirectoryPaths, Error, FolderBuild, FolderCodec, FolderFiles,
    FolderSplit,
};
use polymer_vfs::StorageCodec;
use serde::{Serialize, de::DeserializeOwned};

use crate::loading::PluginModuleLoader;

type Reply<T> = mpsc::SyncSender<Result<T, Error>>;

const CALL_LIMIT: Duration = Duration::from_secs(10);

enum CodecCall {
    Directories(DirectoryBuild, Reply<DirectoryPaths>),
    Build(FolderBuild, Reply<FolderFiles>),
    Split(SplitInput, Reply<Option<FolderSplit>>),
}

#[derive(Serialize)]
struct SplitInput {
    files: FolderFiles,
    context: FolderFiles,
}

/// A plugin storage codec, run in its own isolate with no host operations.
pub(super) struct JsStorageCodec {
    calls: mpsc::Sender<CodecCall>,
    isolate: v8::IsolateHandle,
    deleted: Deleted,
}

#[derive(Default)]
struct Deleted {
    prefix: Option<String>,
    suffix: Option<String>,
}

impl JsStorageCodec {
    pub(super) fn spawn(
        loader: PluginModuleLoader,
        module: &str,
        context: Option<BTreeMap<String, String>>,
    ) -> Result<StorageCodec, Error> {
        let specifier = loader
            .package_specifier(module)
            .map_err(|error| Error::Unsupported(format!("codec module `{module}`: {error}")))?;
        let (calls, receiver) = mpsc::channel();
        let (loaded, ready) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("polymer-codec".to_owned())
            .spawn(move || {
                let tokio = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(tokio) => tokio,
                    Err(error) => {
                        let _ = loaded.send(Err(Error::Unsupported(error.to_string())));
                        return;
                    }
                };
                let _entered = tokio.enter();
                match LoadedCodec::load(&tokio, loader, &specifier) {
                    Ok((mut codec, deleted)) => {
                        let isolate = codec.runtime.v8_isolate().thread_safe_handle();
                        let _ = loaded.send(Ok((isolate, deleted, codec.split.is_none())));
                        codec.serve(&receiver);
                    }
                    Err(error) => {
                        let _ = loaded.send(Err(error));
                    }
                }
            })
            .map_err(|error| Error::Unsupported(format!("codec thread: {error}")))?;
        let (isolate, deleted, directories) = ready.recv().map_err(|_| Self::stopped())??;
        tracing::info!("loaded plugin codec {module}");
        let codec = Self {
            calls,
            isolate,
            deleted,
        };
        if directories {
            return Ok(StorageCodec::Directories(DirectoryCodec {
                context: context.unwrap_or_default(),
                build: std::sync::Arc::new(move |input| {
                    codec.call(|reply| CodecCall::Directories(input, reply))
                }),
            }));
        }
        let name = std::path::Path::new(module)
            .file_stem()
            .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
        Ok(StorageCodec::Folder {
            name,
            codec: std::sync::Arc::new(codec),
        })
    }

    fn stopped() -> Error {
        Error::Unsupported("the codec isolate stopped".to_owned())
    }

    fn call<T>(&self, call: impl FnOnce(Reply<T>) -> CodecCall) -> Result<T, Error> {
        let (reply, result) = mpsc::sync_channel(1);
        self.calls.send(call(reply)).map_err(|_| Self::stopped())?;
        let result = match result.recv_timeout(CALL_LIMIT) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.isolate.terminate_execution();
                let _ = result.recv();
                Err(Error::Unsupported(format!(
                    "the codec ran for longer than {CALL_LIMIT:?}"
                )))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(Self::stopped()),
        };
        if let Err(error) = &result {
            tracing::warn!("plugin codec failed: {error}");
        }
        result
    }
}

impl FolderCodec for JsStorageCodec {
    fn build(&self, input: FolderBuild) -> Result<FolderFiles, Error> {
        self.call(|reply| CodecCall::Build(input, reply))
    }

    fn split(
        &self,
        files: FolderFiles,
        context: FolderFiles,
    ) -> Result<Option<FolderSplit>, Error> {
        self.call(|reply| CodecCall::Split(SplitInput { files, context }, reply))
    }

    fn discards(&self, name: &str) -> bool {
        self.deleted
            .prefix
            .as_deref()
            .is_some_and(|prefix| name.starts_with(prefix))
            || self
                .deleted
                .suffix
                .as_deref()
                .is_some_and(|suffix| name.ends_with(suffix))
    }
}

struct LoadedCodec {
    runtime: JsRuntime,
    build: v8::Global<v8::Function>,
    split: Option<v8::Global<v8::Function>>,
}

impl LoadedCodec {
    fn load(
        tokio: &tokio::runtime::Runtime,
        loader: PluginModuleLoader,
        specifier: &ModuleSpecifier,
    ) -> Result<(Self, Deleted), Error> {
        let mut runtime = JsRuntime::new(RuntimeOptions {
            module_loader: Some(Rc::new(loader)),
            ..Default::default()
        });
        let namespace = tokio
            .block_on(async {
                let id = runtime.load_side_es_module(specifier).await?;
                let evaluation = runtime.mod_evaluate(id);
                runtime
                    .run_event_loop(PollEventLoopOptions::default())
                    .await?;
                evaluation.await?;
                runtime.get_module_namespace(id)
            })
            .map_err(|error| Error::Unsupported(format!("codec module: {error}")))?;
        let (build, split, deleted) = {
            deno_core::scope!(scope, &mut runtime);
            let namespace = v8::Local::new(scope, namespace);
            let codec = Self::property(scope, namespace, "default")
                .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
                .ok_or_else(|| Error::Unsupported("a codec must export a default object".into()))?;
            let directories = Self::property(scope, codec, "directories").is_some();
            let mut function = |name: &str| {
                Self::property(scope, codec, name)
                    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
                    .map(|function| v8::Global::new(scope, function))
                    .ok_or_else(|| Error::Unsupported(format!("a codec must export `{name}`")))
            };
            let (build, split) = if directories {
                (function("directories")?, None)
            } else {
                (function("build")?, Some(function("split")?))
            };
            let mut text = |name: &str| {
                Self::property(scope, codec, name)
                    .filter(|value| value.is_string())
                    .map(|value| value.to_rust_string_lossy(scope))
            };
            let deleted = Deleted {
                prefix: text("deletedPrefix"),
                suffix: text("deletedSuffix"),
            };
            (build, split, deleted)
        };
        Ok((
            Self {
                runtime,
                build,
                split,
            },
            deleted,
        ))
    }

    fn property<'s>(
        scope: &mut v8::PinScope<'s, '_>,
        object: v8::Local<'s, v8::Object>,
        name: &str,
    ) -> Option<v8::Local<'s, v8::Value>> {
        let key = v8::String::new(scope, name)?;
        object
            .get(scope, key.into())
            .filter(|value| !value.is_undefined())
    }

    fn serve(mut self, calls: &mpsc::Receiver<CodecCall>) {
        for call in calls {
            match call {
                CodecCall::Directories(input, reply) => {
                    let _ = reply.send(Self::invoke(&mut self.runtime, &self.build, input));
                }
                CodecCall::Build(input, reply) => {
                    let _ = reply.send(Self::invoke(&mut self.runtime, &self.build, input));
                }
                CodecCall::Split(input, reply) => {
                    let _ = reply.send(Self::invoke(
                        &mut self.runtime,
                        self.split.as_ref().expect("folder codec"),
                        input,
                    ));
                }
            }
        }
    }

    fn invoke<R: DeserializeOwned>(
        runtime: &mut JsRuntime,
        function: &v8::Global<v8::Function>,
        input: impl Serialize,
    ) -> Result<R, Error> {
        runtime.v8_isolate().cancel_terminate_execution();
        deno_core::scope!(scope, runtime);
        let argument = serde_v8::to_v8(scope, input)
            .map_err(|error| Error::Unsupported(format!("codec input: {error}")))?;
        let function = v8::Local::new(scope, function);
        let receiver = v8::undefined(scope).into();
        let result = function
            .call(scope, receiver, &[argument])
            .ok_or_else(|| Error::Unsupported("the codec threw an exception".to_owned()))?;
        serde_v8::from_v8(scope, result)
            .map_err(|error| Error::Unsupported(format!("codec output: {error}")))
    }
}
