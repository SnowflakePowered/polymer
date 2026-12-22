use crate::api::Api;
use crate::relay::Relay;
use dashmap::DashMap;
use polymer_ipc::ChannelFrame;
use rquickjs::{
    CatchResultExt, Context, Ctx, Exception, FromJs, Function, Persistent, Runtime, TypedArray,
    Value, qjs,
};
use std::{
    cell::RefCell,
    mem::ManuallyDrop,
    ptr::NonNull,
    sync::{LazyLock, OnceLock},
    thread::{self, ThreadId},
    time::Duration,
};

const POLL: Duration = Duration::from_millis(10);
const STACK: usize = 256 * 1024;

static RELAY: LazyLock<Relay> = LazyLock::new(Relay::start);

thread_local! {
    static ENTERED: RefCell<Vec<(usize, NonNull<qjs::JSContext>)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct Held {
    engine: &'static Engine,
    value: ManuallyDrop<Persistent<Value<'static>>>,
}

unsafe impl Send for Held {}
unsafe impl Sync for Held {}

impl Held {
    pub(crate) fn new<'js>(engine: &'static Engine, ctx: &Ctx<'js>, value: Value<'js>) -> Self {
        Self {
            engine,
            value: ManuallyDrop::new(Persistent::save(ctx, value)),
        }
    }

    pub(crate) fn get<'js>(&self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        (*self.value).clone().restore(ctx)
    }

    #[cfg(target_os = "android")]
    pub(crate) fn engine(&self) -> &'static Engine {
        self.engine
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let value = unsafe { ManuallyDrop::take(&mut self.value) };
        self.engine.enter(move |_| drop(value));
    }
}

pub(crate) struct Engine {
    name: String,
    context: Context,
    prompts: DashMap<u64, (ThreadId, Held)>,
    next: OnceLock<Held>,
    _runtime: Runtime,
}

impl Engine {
    pub(crate) fn start(name: String, source: String) -> rquickjs::Result<()> {
        let runtime = Runtime::new()?;
        runtime.set_max_stack_size(STACK);
        let engine: &'static Self = Box::leak(Box::new(Self {
            name,
            context: Context::full(&runtime)?,
            prompts: DashMap::new(),
            next: OnceLock::new(),
            _runtime: runtime,
        }));
        engine.enter(|ctx| {
            let result = Api::install(ctx, engine).and_then(|()| ctx.eval::<(), _>(source));
            engine.report(ctx, result);
        });
        Ok(())
    }

    pub(crate) fn enter<R>(&'static self, f: impl for<'js> FnOnce(&Ctx<'js>) -> R) -> R {
        let key = std::ptr::from_ref(self) as usize;
        let entered = ENTERED.with_borrow(|stack| {
            stack
                .iter()
                .find(|(owner, _)| *owner == key)
                .map(|(_, raw)| *raw)
        });
        if let Some(raw) = entered {
            let ctx = unsafe { Ctx::from_raw(raw) };
            unsafe { qjs::JS_UpdateStackTop(qjs::JS_GetRuntime(raw.as_ptr())) };
            let result = f(&ctx);
            self.drain(&ctx);
            return result;
        }
        self.context.with(|ctx| {
            unsafe { qjs::JS_UpdateStackTop(qjs::JS_GetRuntime(ctx.as_raw().as_ptr())) };
            ENTERED.with_borrow_mut(|stack| stack.push((key, ctx.as_raw())));
            let result = f(&ctx);
            self.drain(&ctx);
            ENTERED.with_borrow_mut(|stack| stack.pop());
            result
        })
    }

    fn drain(&self, ctx: &Ctx<'_>) {
        let runtime = unsafe { qjs::JS_GetRuntime(ctx.as_raw().as_ptr()) };
        loop {
            let mut job = std::ptr::null_mut();
            match unsafe { qjs::JS_ExecutePendingJob(runtime, &mut job) } {
                0 => break,
                status if status < 0 => {
                    self.report::<()>(ctx, Err(rquickjs::Error::Exception));
                }
                _ => {}
            }
        }
    }

    pub(crate) fn report<'js, T>(&self, ctx: &Ctx<'js>, result: rquickjs::Result<T>) -> Option<T> {
        result
            .catch(ctx)
            .map_err(|error| tracing::warn!("{}: {error}", self.name))
            .ok()
    }

    pub(crate) fn log(&self, message: &str) {
        tracing::debug!("{}: {message}", self.name);
    }

    pub(crate) fn set_next<'js>(&'static self, ctx: &Ctx<'js>, next: Value<'js>) {
        let _ = self.next.set(Held::new(self, ctx, next));
    }

    pub(crate) fn is_next<'js>(&self, ctx: &Ctx<'js>, value: &Value<'js>) -> bool {
        self.next
            .get()
            .and_then(|next| next.get(ctx).ok())
            .is_some_and(|next| next == *value)
    }

    pub(crate) fn prompt<'js>(
        &'static self,
        ctx: &Ctx<'js>,
        request: Value<'js>,
    ) -> rquickjs::Result<Value<'js>> {
        let json = ctx
            .json_stringify(request)?
            .map(|json| json.to_string())
            .transpose()?
            .unwrap_or_default();
        let request = serde_json::from_str(&json)
            .map_err(|error| Exception::throw_type(ctx, &error.to_string()))?;
        let (promise, resolve, _) = ctx.promise()?;
        let id = RELAY.send(request);
        self.prompts.insert(
            id,
            (
                thread::current().id(),
                Held::new(self, ctx, resolve.into_value()),
            ),
        );
        Ok(promise.into_value())
    }

    fn deliver(&self, ctx: &Ctx<'_>) -> rquickjs::Result<()> {
        let thread = thread::current().id();
        let owned = self
            .prompts
            .iter()
            .filter(|entry| entry.value().0 == thread)
            .map(|entry| *entry.key())
            .collect::<Vec<_>>();
        for id in owned {
            let Some(reply) = RELAY.take(id) else {
                continue;
            };
            let Some((_, (_, resolve))) = self.prompts.remove(&id) else {
                continue;
            };
            let reply = ctx.json_parse(reply.to_string())?;
            let resolve = Function::from_value(resolve.get(ctx)?)?;
            resolve.call::<_, ()>((reply,))?;
        }
        Ok(())
    }

    pub(crate) fn wait<R>(
        &'static self,
        promise: Held,
        pump: Option<usize>,
        settle: impl for<'js> Fn(&Ctx<'js>, Value<'js>) -> R,
    ) -> Option<R> {
        loop {
            if let Some(result) = self.enter(|ctx| self.poll(ctx, &promise, &settle)) {
                return result;
            }
            if let Some(pump) = pump {
                unsafe { crate::native::Words::default().call(pump) };
            }
            thread::sleep(POLL);
        }
    }

    fn poll<'js, R>(
        &self,
        ctx: &Ctx<'js>,
        promise: &Held,
        settle: &impl Fn(&Ctx<'js>, Value<'js>) -> R,
    ) -> Option<Option<R>> {
        let delivered = self.deliver(ctx);
        self.report(ctx, delivered);
        let Some(promise) = promise.get(ctx).ok().and_then(|value| value.into_promise()) else {
            return Some(None);
        };
        match promise.result::<Value>()? {
            Ok(value) => Some(Some(settle(ctx, value))),
            Err(error) => {
                self.report::<()>(ctx, Err(error));
                Some(None)
            }
        }
    }

    pub(crate) fn serve_channel(&'static self, channel: u32, handler: Held) {
        let _ = thread::Builder::new()
            .name("polymer-hook-channel".to_owned())
            .spawn(move || {
                loop {
                    let Some(frame) = RELAY.take_channel_request(channel) else {
                        thread::sleep(POLL);
                        continue;
                    };
                    let data = self.answer(&handler, frame.data.clone());
                    RELAY.reply_channel(&ChannelFrame { data, ..frame });
                }
            });
    }

    fn answer(&'static self, handler: &Held, request: Vec<u8>) -> Vec<u8> {
        let answered = self.enter(|ctx| {
            let result = handler.get(ctx).and_then(|handler| {
                let request = TypedArray::<u8>::new(ctx.clone(), request)?;
                Function::from_value(handler)?.call::<_, Value>((request,))
            });
            self.report(ctx, result)
                .map(|value| match value.is_promise() {
                    true => Err(Held::new(self, ctx, value)),
                    false => Ok(Self::bytes(ctx, value)),
                })
        });
        match answered {
            Some(Ok(bytes)) => bytes,
            Some(Err(promise)) => self.wait(promise, None, Self::bytes).unwrap_or_default(),
            None => Vec::new(),
        }
    }

    fn bytes<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Vec<u8> {
        TypedArray::<u8>::from_js(ctx, value)
            .ok()
            .and_then(|array| unsafe { array.as_bytes() }.map(<[u8]>::to_vec))
            .unwrap_or_default()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn run(&'static self, task: Held) {
        self.enter(|ctx| {
            let result = task
                .get(ctx)
                .and_then(|task| Function::from_value(task)?.call::<_, ()>(()));
            self.report(ctx, result);
        });
    }

    pub(crate) fn spawn(&'static self, task: Held) {
        let _ = thread::Builder::new()
            .name("polymer-hook-script".to_owned())
            .spawn(move || {
                let promise = self.enter(|ctx| {
                    let result = task
                        .get(ctx)
                        .and_then(|task| Function::from_value(task)?.call::<_, Value>(()));
                    self.report(ctx, result)
                        .filter(Value::is_promise)
                        .map(|promise| Held::new(self, ctx, promise))
                });
                drop(task);
                if let Some(promise) = promise {
                    self.wait(promise, None, |_, _| ());
                }
            });
    }
}
