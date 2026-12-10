use crate::{
    engine::{Engine, Held},
    interceptor::Interceptor,
    native::{Kind, Words},
    platform::Platform,
};
use dashmap::DashMap;
use rquickjs::{
    Array, Ctx, Function, Object, Value,
    function::{Opt, Rest},
};
use std::{
    ffi::CString,
    sync::{
        LazyLock,
        atomic::{AtomicI32, Ordering},
    },
};

static ALLOCATIONS: LazyLock<DashMap<usize, Box<[u8]>>> = LazyLock::new(DashMap::new);

pub(crate) struct Api;

impl Api {
    pub(crate) fn install<'js>(ctx: &Ctx<'js>, engine: &'static Engine) -> rquickjs::Result<()> {
        let hook = Object::new(ctx.clone())?;
        hook.set("module", Function::new(ctx.clone(), Self::module)?)?;
        hook.set("symbol", Function::new(ctx.clone(), Self::symbol)?)?;
        hook.set("vtables", Function::new(ctx.clone(), Self::vtables)?)?;
        hook.set("read", Function::new(ctx.clone(), Self::read)?)?;
        hook.set("write", Function::new(ctx.clone(), Self::write)?)?;
        hook.set("readUtf8", Function::new(ctx.clone(), Self::read_utf8)?)?;
        hook.set("readUtf16", Function::new(ctx.clone(), Self::read_utf16)?)?;
        hook.set(
            "alloc",
            Function::new(ctx.clone(), |size: f64| Self::alloc(vec![0; size as usize]))?,
        )?;
        hook.set(
            "free",
            Function::new(ctx.clone(), |address: f64| {
                ALLOCATIONS.remove(&(address as usize));
            })?,
        )?;
        hook.set(
            "utf8",
            Function::new(ctx.clone(), |text: String| {
                Self::alloc([text.as_bytes(), &[0]].concat())
            })?,
        )?;
        hook.set(
            "utf16",
            Function::new(ctx.clone(), |text: String| {
                let units = text.encode_utf16().chain([0]).collect::<Vec<_>>();
                Self::alloc(units.iter().flat_map(|unit| unit.to_ne_bytes()).collect())
            })?,
        )?;
        hook.set("call", Function::new(ctx.clone(), Self::call)?)?;
        hook.set(
            "callStruct",
            Function::new(
                ctx.clone(),
                |address: f64, result: f64, Rest(args): Rest<Value<'js>>| unsafe {
                    Words::from_js(&args).call_into(address as usize, result as usize);
                },
            )?,
        )?;
        hook.set(
            "atomicAdd",
            Function::new(ctx.clone(), |address: f64, delta: i32| {
                let counter = unsafe { AtomicI32::from_ptr(address as usize as *mut i32) };
                counter.fetch_add(delta, Ordering::AcqRel)
            })?,
        )?;
        hook.set(
            "intercept",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      target: f64,
                      params: Vec<String>,
                      returns: String,
                      callback: Function<'js>,
                      options: Opt<Object<'js>>| {
                    Self::interceptor(&ctx, engine, params, returns, callback, options)
                        .map(|interceptor| interceptor.detour(target as usize))
                },
            )?,
        )?;
        hook.set(
            "patch",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      slot: f64,
                      params: Vec<String>,
                      returns: String,
                      callback: Function<'js>,
                      options: Opt<Object<'js>>| {
                    Self::interceptor(&ctx, engine, params, returns, callback, options)
                        .map(|interceptor| interceptor.patch(slot as usize))
                },
            )?,
        )?;
        hook.set(
            "callback",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      params: Vec<String>,
                      returns: String,
                      callback: Function<'js>| {
                    Self::interceptor(&ctx, engine, params, returns, callback, Opt(None)).map(
                        |interceptor| interceptor.callback().map_or(0.0, |address| address as f64),
                    )
                },
            )?,
        )?;
        hook.set(
            "channel",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, channel: u32| {
                let object = Object::new(ctx.clone())?;
                object.set(
                    "handle",
                    Function::new(ctx.clone(), move |ctx: Ctx<'js>, handler: Function<'js>| {
                        engine
                            .serve_channel(channel, Held::new(engine, &ctx, handler.into_value()));
                    })?,
                )?;
                rquickjs::Result::Ok(object)
            })?,
        )?;
        hook.set(
            "thread",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, task: Function<'js>| {
                engine.spawn(Held::new(engine, &ctx, task.into_value()));
            })?,
        )?;
        hook.set(
            "prompt",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, request: Value<'js>| {
                engine.prompt(&ctx, request)
            })?,
        )?;
        #[cfg(target_os = "macos")]
        hook.set(
            "main",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, task: Function<'js>| {
                let task = Held::new(engine, &ctx, task.into_value());
                Platform::main(move || engine.run(task));
            })?,
        )?;
        hook.set(
            "log",
            Function::new(ctx.clone(), move |message: String| engine.log(&message))?,
        )?;
        let platform = Object::new(ctx.clone())?;
        platform.set("os", std::env::consts::OS)?;
        platform.set("arch", std::env::consts::ARCH)?;
        hook.set("platform", platform)?;
        let next = ctx.eval::<Value, _>("Symbol('Hook.next')")?;
        engine.set_next(ctx, next.clone());
        hook.set("next", next)?;
        ctx.globals().set("Hook", hook)
    }

    fn alloc(bytes: Vec<u8>) -> f64 {
        let bytes = bytes.into_boxed_slice();
        let address = bytes.as_ptr() as usize;
        ALLOCATIONS.insert(address, bytes);
        address as f64
    }

    fn module(name: Opt<String>) -> f64 {
        Platform::module(name.0.as_deref()) as f64
    }

    fn symbol(module: f64, name: String) -> f64 {
        CString::new(name).map_or(0.0, |name| Platform::symbol(module as usize, &name) as f64)
    }

    fn vtables<'js>(ctx: Ctx<'js>, module: f64, name: String) -> rquickjs::Result<Array<'js>> {
        let found = Array::new(ctx.clone())?;
        if module == 0.0 {
            return Ok(found);
        }
        for (index, (offset, address)) in Platform::vtables(module as usize, &name)
            .into_iter()
            .enumerate()
        {
            let entry = Object::new(ctx.clone())?;
            entry.set("offset", offset)?;
            entry.set("address", address as f64)?;
            found.set(index, entry)?;
        }
        Ok(found)
    }

    fn read<'js>(ctx: Ctx<'js>, address: f64, kind: String) -> rquickjs::Result<Value<'js>> {
        let kind = Kind::parse(&ctx, &kind)?;
        Ok(kind.to_js(&ctx, unsafe { kind.read(address as usize) }))
    }

    fn write(ctx: Ctx<'_>, address: f64, kind: String, value: Value<'_>) -> rquickjs::Result<()> {
        let kind = Kind::parse(&ctx, &kind)?;
        unsafe { kind.write(address as usize, Kind::word(&value)) };
        Ok(())
    }

    fn read_utf8(address: f64, length: Opt<f64>) -> String {
        let address = address as usize as *const u8;
        if address.is_null() {
            return String::new();
        }
        let length = length.0.map_or_else(
            || {
                (0..)
                    .take_while(|&index| unsafe { *address.add(index) } != 0)
                    .count()
            },
            |length| length as usize,
        );
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(address, length) }).into_owned()
    }

    fn read_utf16(address: f64, length: Opt<f64>) -> String {
        let address = address as usize as *const u16;
        if address.is_null() {
            return String::new();
        }
        let length = length.0.map_or_else(
            || {
                (0..)
                    .take_while(|&index| unsafe { *address.add(index) } != 0)
                    .count()
            },
            |length| length as usize,
        );
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(address, length) })
    }

    fn call<'js>(
        ctx: Ctx<'js>,
        address: f64,
        returns: String,
        Rest(args): Rest<Value<'js>>,
    ) -> rquickjs::Result<Value<'js>> {
        let returns = Kind::parse(&ctx, &returns)?;
        let word = unsafe { Words::from_js(&args).call(address as usize) };
        Ok(returns.to_js(&ctx, word))
    }

    fn interceptor<'js>(
        ctx: &Ctx<'js>,
        engine: &'static Engine,
        params: Vec<String>,
        returns: String,
        callback: Function<'js>,
        options: Opt<Object<'js>>,
    ) -> rquickjs::Result<Interceptor> {
        let params = params
            .iter()
            .map(|param| Kind::parse(ctx, param))
            .collect::<rquickjs::Result<Vec<_>>>()?;
        let pump = match options.0 {
            Some(options) => options
                .get::<_, Option<f64>>("pump")?
                .map(|pump| pump as usize),
            None => None,
        };
        Ok(Interceptor::new(
            engine,
            Held::new(engine, ctx, callback.into_value()),
            params,
            Kind::parse(ctx, &returns)?,
            pump,
        ))
    }
}
