use crate::{
    engine::{Engine, Held},
    interceptor::Interceptor,
    native::{Address, Kind, Words},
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
            Function::new(ctx.clone(), |address: Address| {
                ALLOCATIONS.remove(&address.0);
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
                |address: Address, result: Address, Rest(args): Rest<Value<'js>>| unsafe {
                    Words::from_js(&args).call_into(address.0, result.0);
                },
            )?,
        )?;
        hook.set(
            "atomicAdd",
            Function::new(ctx.clone(), |address: Address, delta: i32| {
                let counter = unsafe { AtomicI32::from_ptr(address.0 as *mut i32) };
                counter.fetch_add(delta, Ordering::AcqRel)
            })?,
        )?;
        hook.set(
            "intercept",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      target: Address,
                      params: Vec<String>,
                      returns: String,
                      callback: Function<'js>,
                      options: Opt<Object<'js>>| {
                    Self::interceptor(&ctx, engine, params, returns, callback, options)
                        .map(|interceptor| interceptor.detour(target.0))
                },
            )?,
        )?;
        hook.set(
            "patch",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      slot: Address,
                      params: Vec<String>,
                      returns: String,
                      callback: Function<'js>,
                      options: Opt<Object<'js>>| {
                    Self::interceptor(&ctx, engine, params, returns, callback, options)
                        .map(|interceptor| interceptor.patch(slot.0))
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
                        |interceptor| Address(interceptor.callback().unwrap_or(0)),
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
        #[cfg(target_os = "android")]
        crate::android::Android::install(ctx, &hook, engine)?;
        let platform = Object::new(ctx.clone())?;
        platform.set("os", std::env::consts::OS)?;
        platform.set("arch", std::env::consts::ARCH)?;
        hook.set("platform", platform)?;
        let next = ctx.eval::<Value, _>("Symbol('Hook.next')")?;
        engine.set_next(ctx, next.clone());
        hook.set("next", next)?;
        ctx.globals().set("Hook", hook)
    }

    fn alloc(bytes: Vec<u8>) -> Address {
        let bytes = bytes.into_boxed_slice();
        let address = bytes.as_ptr() as usize;
        ALLOCATIONS.insert(address, bytes);
        Address(address)
    }

    fn module(name: Opt<String>) -> Address {
        Address(Platform::module(name.0.as_deref()))
    }

    fn symbol(module: Address, name: String) -> Address {
        Address(CString::new(name).map_or(0, |name| Platform::symbol(module.0, &name)))
    }

    fn vtables<'js>(ctx: Ctx<'js>, module: Address, name: String) -> rquickjs::Result<Array<'js>> {
        let found = Array::new(ctx.clone())?;
        if module.0 == 0 {
            return Ok(found);
        }
        for (index, (offset, address)) in Platform::vtables(module.0, &name)
            .into_iter()
            .enumerate()
        {
            let entry = Object::new(ctx.clone())?;
            entry.set("offset", offset)?;
            entry.set("address", Address(address))?;
            found.set(index, entry)?;
        }
        Ok(found)
    }

    fn read<'js>(ctx: Ctx<'js>, address: Address, kind: String) -> rquickjs::Result<Value<'js>> {
        let kind = Kind::parse(&ctx, &kind)?;
        kind.to_js(&ctx, unsafe { kind.read(address.0) })
    }

    fn write(ctx: Ctx<'_>, address: Address, kind: String, value: Value<'_>) -> rquickjs::Result<()> {
        let kind = Kind::parse(&ctx, &kind)?;
        unsafe { kind.write(address.0, Kind::word(&value)) };
        Ok(())
    }

    fn units<'a, T: Copy + Default + PartialEq>(address: Address, length: Opt<f64>) -> &'a [T] {
        let address = address.0 as *const T;
        if address.is_null() {
            return &[];
        }
        let length = length.0.map_or_else(
            || {
                (0..)
                    .take_while(|&index| unsafe { *address.add(index) } != T::default())
                    .count()
            },
            |length| length as usize,
        );
        unsafe { std::slice::from_raw_parts(address, length) }
    }

    fn read_utf8(address: Address, length: Opt<f64>) -> String {
        String::from_utf8_lossy(Self::units(address, length)).into_owned()
    }

    fn read_utf16(address: Address, length: Opt<f64>) -> String {
        String::from_utf16_lossy(Self::units(address, length))
    }

    fn call<'js>(
        ctx: Ctx<'js>,
        address: Address,
        returns: String,
        Rest(args): Rest<Value<'js>>,
    ) -> rquickjs::Result<Value<'js>> {
        let returns = Kind::parse(&ctx, &returns)?;
        let word = unsafe { Words::from_js(&args).call(address.0) };
        returns.to_js(&ctx, word)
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
                .get::<_, Option<Address>>("pump")?
                .map(|pump| pump.0),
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
