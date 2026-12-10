use super::{Component, Components, Path, PathOwned, PathStr, components::State};
#[cfg(unix)]
use bstr::BStr;
use std::{
    borrow::Borrow,
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
    ops::Deref,
};
#[cfg(windows)]
use widestring::{U16Str, u16str};

type Unit<E> = <<E as PathEncoding>::Str as PathStr>::Unit;

/// The code units and separator conventions of a native path encoding.
pub trait PathEncoding: 'static {
    type Str: PathStr + ?Sized;

    const CURRENT_DIR: &'static Self::Str;
    const PARENT_DIR: &'static Self::Str;
    const SEPARATOR: Unit<Self>;
    const ROOT: &'static [Unit<Self>];

    fn is_separator(unit: Unit<Self>) -> bool;
    fn fmt_path(units: &[Unit<Self>], f: &mut fmt::Formatter<'_>) -> fmt::Result;
}

#[cfg(unix)]
pub enum U8Encoding {}

#[cfg(unix)]
impl PathEncoding for U8Encoding {
    type Str = BStr;

    const CURRENT_DIR: &'static BStr = bstr_literal(b".");
    const PARENT_DIR: &'static BStr = bstr_literal(b"..");
    const SEPARATOR: u8 = b'/';
    const ROOT: &'static [u8] = b"/";

    fn is_separator(unit: u8) -> bool {
        unit == b'/'
    }

    fn fmt_path(units: &[u8], f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("U8Path").field(&BStr::new(units)).finish()
    }
}

#[cfg(unix)]
const fn bstr_literal(bytes: &[u8]) -> &BStr {
    // SAFETY: BStr is a transparent wrapper around [u8].
    unsafe { &*(bytes as *const [u8] as *const BStr) }
}

#[cfg(windows)]
pub enum U16Encoding {}

#[cfg(windows)]
impl PathEncoding for U16Encoding {
    type Str = U16Str;

    const CURRENT_DIR: &'static U16Str = u16str!(".");
    const PARENT_DIR: &'static U16Str = u16str!("..");
    const SEPARATOR: u16 = b'/' as u16;
    const ROOT: &'static [u16] = &[b'/' as u16];

    fn is_separator(unit: u16) -> bool {
        matches!(unit, 0x2f | 0x5c)
    }

    fn fmt_path(units: &[u16], f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("U16Path")
            .field(&String::from_utf16_lossy(units))
            .finish()
    }
}

#[cfg(unix)]
pub type U8Path = EncodedPath<U8Encoding>;
#[cfg(unix)]
pub type U8PathBuf = EncodedPathBuf<U8Encoding>;
#[cfg(windows)]
pub type U16Path = EncodedPath<U16Encoding>;
#[cfg(windows)]
pub type U16PathBuf = EncodedPathBuf<U16Encoding>;

#[repr(transparent)]
pub struct EncodedPath<E: PathEncoding> {
    encoding: PhantomData<E>,
    units: [Unit<E>],
}

pub struct EncodedPathBuf<E: PathEncoding> {
    encoding: PhantomData<E>,
    units: Vec<Unit<E>>,
}

impl<E: PathEncoding> EncodedPath<E> {
    fn from_units(units: &[Unit<E>]) -> &Self {
        // SAFETY: EncodedPath is transparent over its unit slice.
        unsafe { &*(units as *const [Unit<E>] as *const Self) }
    }
}

impl<E: PathEncoding> EncodedPathBuf<E> {
    pub fn from_vec(units: Vec<Unit<E>>) -> Self {
        Self {
            encoding: PhantomData,
            units,
        }
    }
}

impl<E: PathEncoding> Clone for EncodedPathBuf<E> {
    fn clone(&self) -> Self {
        Self::from_vec(self.units.clone())
    }
}

impl<E: PathEncoding> Borrow<EncodedPath<E>> for EncodedPathBuf<E> {
    fn borrow(&self) -> &EncodedPath<E> {
        EncodedPath::from_units(&self.units)
    }
}

impl<E: PathEncoding> Deref for EncodedPathBuf<E> {
    type Target = EncodedPath<E>;
    fn deref(&self) -> &Self::Target {
        self.borrow()
    }
}

impl<E: PathEncoding> AsRef<EncodedPath<E>> for EncodedPathBuf<E> {
    fn as_ref(&self) -> &EncodedPath<E> {
        self.borrow()
    }
}

impl<E: PathEncoding> ToOwned for EncodedPath<E> {
    type Owned = EncodedPathBuf<E>;
    fn to_owned(&self) -> Self::Owned {
        EncodedPathBuf::from_vec(self.units.to_vec())
    }
}

impl<E: PathEncoding> PartialEq for EncodedPath<E> {
    fn eq(&self, other: &Self) -> bool {
        self.components() == other.components()
    }
}
impl<E: PathEncoding> Eq for EncodedPath<E> {}
impl<E: PathEncoding> PartialEq for EncodedPathBuf<E> {
    fn eq(&self, other: &Self) -> bool {
        self.as_ref() == other.as_ref()
    }
}
impl<E: PathEncoding> Eq for EncodedPathBuf<E> {}
impl<E: PathEncoding> Hash for EncodedPathBuf<E> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for component in self.components() {
            match component {
                Component::Root => 0_u8.hash(state),
                Component::Current => 1_u8.hash(state),
                Component::Parent => 2_u8.hash(state),
                Component::Normal(value) => {
                    3_u8.hash(state);
                    value.as_slice().hash(state);
                }
            }
        }
    }
}

impl<E: PathEncoding> fmt::Debug for EncodedPath<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        E::fmt_path(&self.units, f)
    }
}
impl<E: PathEncoding> fmt::Debug for EncodedPathBuf<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_ref().fmt(f)
    }
}

impl<E: PathEncoding> Path for EncodedPath<E> {
    type Str = E::Str;
    const CURRENT_DIR: &'static E::Str = E::CURRENT_DIR;
    const PARENT_DIR: &'static E::Str = E::PARENT_DIR;
    const SEPARATOR: Unit<E> = E::SEPARATOR;

    fn is_separator(unit: Unit<E>) -> bool {
        E::is_separator(unit)
    }
    fn root() -> &'static Self {
        Self::from_units(E::ROOT)
    }
    fn has_root(&self) -> bool {
        self.units
            .first()
            .is_some_and(|unit| E::is_separator(*unit))
    }
    fn components(&self) -> Components<'_, Self> {
        Components {
            path: self.as_str(),
            has_root: self.has_root(),
            front: State::StartDir,
            back: State::Body,
        }
    }
    fn as_str(&self) -> &Self::Str {
        E::Str::from_slice(&self.units)
    }
}

impl<E: PathEncoding> PathOwned for EncodedPathBuf<E> {
    type Borrowed = EncodedPath<E>;
    fn push(&mut self, component: &E::Str) {
        if component.is_empty() {
            return;
        }
        if self
            .units
            .last()
            .is_some_and(|unit| !E::is_separator(*unit))
        {
            self.units.push(E::SEPARATOR);
        }
        self.units.extend_from_slice(component.as_slice());
    }
    fn pop(&mut self) -> bool {
        let root = self.has_root();
        let mut components = self
            .components()
            .filter_map(|component| match component {
                Component::Normal(value) => Some(value.as_slice().to_vec()),
                Component::Parent => Some(E::PARENT_DIR.as_slice().to_vec()),
                Component::Root | Component::Current => None,
            })
            .collect::<Vec<_>>();
        if components.pop().is_none() {
            return false;
        }
        self.units.clear();
        if root {
            self.units.push(E::SEPARATOR);
        }
        for component in components {
            self.push(E::Str::from_slice(&component));
        }
        true
    }
}
