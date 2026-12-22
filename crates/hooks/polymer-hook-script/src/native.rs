use rquickjs::{BigInt, Ctx, Exception, FromJs, IntoJs, Value};

pub(crate) type Native =
    unsafe extern "system" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;

/// A native address, which scripts hold as a BigInt: an arm64 pointer can carry a tag in its top byte,
/// past what a number holds exactly. A number is taken too, when it is a whole one a number holds exactly.
#[derive(Clone, Copy)]
pub(crate) struct Address(pub(crate) usize);

impl Address {
    /// Numbers below this are integers a number holds exactly.
    const EXACT: f64 = 9_007_199_254_740_992.0;
}

impl<'js> FromJs<'js> for Address {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> rquickjs::Result<Self> {
        if let Some(big) = value.as_big_int() {
            return Ok(Self(big.clone().to_i64()? as usize));
        }
        match value.as_number() {
            Some(number) if number.fract() == 0.0 && (0.0..Self::EXACT).contains(&number) => {
                Ok(Self(number as usize))
            }
            _ => Err(Exception::throw_type(
                ctx,
                "an address is a BigInt or a whole, non-negative number",
            )),
        }
    }
}

impl<'js> IntoJs<'js> for Address {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        Ok(BigInt::from_u64(ctx.clone(), self.0 as u64)?.into_value())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Void,
    Bool,
    I32,
    U32,
    Pointer,
}

impl Kind {
    pub(crate) fn parse(ctx: &Ctx<'_>, name: &str) -> rquickjs::Result<Self> {
        match name {
            "void" => Ok(Self::Void),
            "bool" => Ok(Self::Bool),
            "i32" => Ok(Self::I32),
            "u32" => Ok(Self::U32),
            "pointer" => Ok(Self::Pointer),
            _ => Err(Exception::throw_type(
                ctx,
                &format!("unknown native type {name}"),
            )),
        }
    }

    pub(crate) fn to_js<'js>(self, ctx: &Ctx<'js>, word: usize) -> rquickjs::Result<Value<'js>> {
        Ok(match self {
            Self::Void => Value::new_undefined(ctx.clone()),
            Self::Bool => Value::new_bool(ctx.clone(), word as u8 != 0),
            Self::I32 => Value::new_int(ctx.clone(), word as i32),
            Self::U32 => Value::new_number(ctx.clone(), f64::from(word as u32)),
            Self::Pointer => Address(word).into_js(ctx)?,
        })
    }

    /// The machine word `value` passes as: a boolean, a BigInt's low bits, or a number.
    pub(crate) fn word(value: &Value<'_>) -> usize {
        if let Some(flag) = value.as_bool() {
            return usize::from(flag);
        }
        if let Some(big) = value.as_big_int() {
            return big.clone().to_i64().map_or(0, |bits| bits as usize);
        }
        value.as_number().map_or(0, |number| match number < 0.0 {
            true => number as i64 as usize,
            false => number as u64 as usize,
        })
    }

    pub(crate) unsafe fn read(self, address: usize) -> usize {
        unsafe {
            match self {
                Self::Void => 0,
                Self::Bool => usize::from(*(address as *const u8)),
                Self::I32 | Self::U32 => *(address as *const u32) as usize,
                Self::Pointer => *(address as *const usize),
            }
        }
    }

    pub(crate) unsafe fn write(self, address: usize, word: usize) {
        unsafe {
            match self {
                Self::Void => {}
                Self::Bool => *(address as *mut u8) = word as u8,
                Self::I32 | Self::U32 => *(address as *mut u32) = word as u32,
                Self::Pointer => *(address as *mut usize) = word,
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Words(pub(crate) [usize; 8]);

impl Words {
    pub(crate) fn from_js(values: &[Value<'_>]) -> Self {
        let mut words = Self::default();
        for (word, value) in words.0.iter_mut().zip(values) {
            *word = Kind::word(value);
        }
        words
    }

    pub(crate) unsafe fn call(&self, address: usize) -> usize {
        let function = unsafe { std::mem::transmute::<usize, Native>(address) };
        let [a, b, c, d, e, f, g, h] = self.0;
        unsafe { function(a, b, c, d, e, f, g, h) }
    }

    #[cfg(target_arch = "aarch64")]
    pub(crate) unsafe fn call_into(&self, address: usize, result: usize) {
        let [a, b, c, d, e, f, g, h] = self.0;
        unsafe {
            std::arch::asm!(
                "blr {function}",
                function = in(reg) address,
                in("x8") result,
                in("x0") a,
                in("x1") b,
                in("x2") c,
                in("x3") d,
                in("x4") e,
                in("x5") f,
                in("x6") g,
                in("x7") h,
                clobber_abi("C"),
            );
        }
    }

    #[cfg(not(target_arch = "aarch64"))]
    pub(crate) unsafe fn call_into(&self, address: usize, result: usize) {
        let mut words = Self::default();
        words.0[0] = result;
        words.0[1..].copy_from_slice(&self.0[..7]);
        unsafe { words.call(address) };
    }
}
