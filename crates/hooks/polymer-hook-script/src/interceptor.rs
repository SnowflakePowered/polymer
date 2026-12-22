use crate::{
    engine::{Engine, Held},
    native::{Kind, Native, Words},
    platform::{Detour, Platform},
};
use rquickjs::{Array, Ctx, Function, Value, function::Rest};
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
};

const CAPACITY: usize = 32;

static INTERCEPTORS: [OnceLock<Interceptor>; CAPACITY] = [const { OnceLock::new() }; CAPACITY];
static CLAIMED: AtomicUsize = AtomicUsize::new(0);

macro_rules! thunks {
    ($($index:literal)*) => { [$(Interceptor::thunk::<$index> as Native),*] };
}

const THUNKS: [Native; CAPACITY] = thunks!(
    0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31
);

enum Original {
    Detour(Detour),
    Slot(usize),
}

enum Outcome {
    Return(usize),
    Forward,
    Pending(Held),
}

pub(crate) struct Interceptor {
    pub(crate) engine: &'static Engine,
    pub(crate) callback: Held,
    pub(crate) params: Vec<Kind>,
    pub(crate) returns: Kind,
    pub(crate) pump: Option<usize>,
    original: OnceLock<Original>,
}

impl Interceptor {
    pub(crate) fn new(
        engine: &'static Engine,
        callback: Held,
        params: Vec<Kind>,
        returns: Kind,
        pump: Option<usize>,
    ) -> Self {
        Self {
            engine,
            callback,
            params,
            returns,
            pump,
            original: OnceLock::new(),
        }
    }

    fn claim(self) -> Option<(usize, &'static Self)> {
        let index = CLAIMED.fetch_add(1, Ordering::Relaxed);
        let slot = INTERCEPTORS.get(index)?;
        slot.set(self).ok()?;
        Some((index, slot.get()?))
    }

    pub(crate) fn detour(self, target: usize) -> bool {
        if target == 0 {
            return false;
        }
        let Some((index, interceptor)) = self.claim() else {
            return false;
        };
        let original = interceptor
            .original
            .get_or_init(|| Original::Detour(Detour::new(target, THUNKS[index])));
        matches!(original, Original::Detour(detour) if detour.enable())
    }

    pub(crate) fn callback(self) -> Option<usize> {
        self.claim().map(|(index, _)| THUNKS[index] as usize)
    }

    pub(crate) fn patch(self, slot: usize) -> bool {
        let Some((index, interceptor)) = self.claim() else {
            return false;
        };
        let slot = slot as *mut usize;
        let _ = interceptor
            .original
            .set(Original::Slot(unsafe { slot.read() }));
        unsafe { Platform::patch(slot, THUNKS[index] as usize) }.is_some()
    }

    unsafe extern "system" fn thunk<const INDEX: usize>(
        a: usize,
        b: usize,
        c: usize,
        d: usize,
        e: usize,
        f: usize,
        g: usize,
        h: usize,
    ) -> usize {
        let words = Words([a, b, c, d, e, f, g, h]);
        INTERCEPTORS[INDEX]
            .get()
            .map_or(0, |interceptor| interceptor.dispatch(&words))
    }

    fn dispatch(&'static self, words: &Words) -> usize {
        match self.engine.enter(|ctx| self.invoke(ctx, words)) {
            Outcome::Return(word) => word,
            Outcome::Forward => self.forward(words),
            Outcome::Pending(promise) => self
                .engine
                .wait(promise, self.pump, |ctx, value| self.settle(ctx, &value))
                .flatten()
                .unwrap_or_else(|| self.forward(words)),
        }
    }

    fn original(&self) -> usize {
        match self.original.get() {
            Some(Original::Detour(detour)) => detour.trampoline(),
            Some(Original::Slot(address)) => *address,
            None => 0,
        }
    }

    fn forward(&self, words: &Words) -> usize {
        match self.original() {
            0 => 0,
            original => unsafe { words.call(original) },
        }
    }

    fn invoke(&'static self, ctx: &Ctx<'_>, words: &Words) -> Outcome {
        let result = self.call(ctx, words);
        match self.engine.report(ctx, result) {
            None => Outcome::Forward,
            Some(value) if value.is_promise() => {
                Outcome::Pending(Held::new(self.engine, ctx, value))
            }
            Some(value) => self
                .settle(ctx, &value)
                .map_or(Outcome::Forward, Outcome::Return),
        }
    }

    fn call<'js>(&'static self, ctx: &Ctx<'js>, words: &Words) -> rquickjs::Result<Value<'js>> {
        let args = Array::new(ctx.clone())?;
        for (index, kind) in self.params.iter().enumerate() {
            args.set(index, kind.to_js(ctx, words.0[index])?)?;
        }
        let original = Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, Rest(values): Rest<Value<'js>>| {
                self.returns
                    .to_js(&ctx, self.forward(&Words::from_js(&values)))
            },
        )?;
        let callback = Function::from_value(self.callback.get(ctx)?)?;
        callback.call((args, original))
    }

    fn settle<'js>(&self, ctx: &Ctx<'js>, value: &Value<'js>) -> Option<usize> {
        let forward = self.engine.is_next(ctx, value)
            || (value.is_undefined() && !matches!(self.returns, Kind::Void));
        (!forward).then(|| Kind::word(value))
    }
}
