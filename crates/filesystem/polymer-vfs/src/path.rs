use crate::{VfsError, VfsResult};
#[cfg(unix)]
use bstr::{BStr, BString, ByteSlice};
use std::{borrow::Borrow, fmt, hash::Hash, str::FromStr};
#[cfg(windows)]
use widestring::{U16Str, U16String};

#[cfg(windows)]
pub type VfsPathUnit = u16;
#[cfg(windows)]
pub type VfsStr = U16Str;
#[cfg(windows)]
type NativeString = U16String;

#[cfg(unix)]
pub type VfsPathUnit = u8;
#[cfg(unix)]
pub type VfsStr = BStr;
#[cfg(unix)]
type NativeString = BString;

#[cfg(not(any(windows, unix)))]
compile_error!("polymer-vfs path handling requires a Windows or Unix target");

pub(crate) type NormalizedPath = Vec<Vec<VfsPathUnit>>;

pub trait PathStr: 'static + Eq + Hash {
    type Unit: Copy + Eq + Hash;

    fn as_slice(&self) -> &[Self::Unit];
    fn from_slice(slice: &[Self::Unit]) -> &Self;

    fn len(&self) -> usize {
        self.as_slice().len()
    }

    fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }
}

#[cfg(windows)]
impl PathStr for U16Str {
    type Unit = u16;

    fn as_slice(&self) -> &[u16] {
        U16Str::as_slice(self)
    }

    fn from_slice(slice: &[u16]) -> &Self {
        U16Str::from_slice(slice)
    }
}

#[cfg(unix)]
impl PathStr for BStr {
    type Unit = u8;

    fn as_slice(&self) -> &[u8] {
        self.as_bytes()
    }

    fn from_slice(slice: &[u8]) -> &Self {
        BStr::new(slice)
    }
}

pub(crate) struct Native;

#[cfg(windows)]
impl Native {
    const SEPARATOR: u16 = b'/' as u16;
    const CURRENT: &[u16] = &[b'.' as u16];
    const PARENT: &[u16] = &[b'.' as u16, b'.' as u16];

    fn encode(value: &str) -> Vec<u16> {
        value.encode_utf16().collect()
    }

    fn string_from_units(units: Vec<u16>) -> NativeString {
        U16String::from_vec(units)
    }

    pub(crate) fn units_to_string_lossy(units: &[u16]) -> String {
        U16String::from_vec(units.to_vec()).to_string_lossy()
    }

    fn is_separator(unit: u16) -> bool {
        unit == b'/' as u16 || unit == b'\\' as u16
    }

    fn is_reserved_name(units: &[u16]) -> bool {
        let stem = units
            .split(|unit| *unit == b'.' as u16)
            .next()
            .unwrap_or(units);
        let ascii_upper = stem
            .iter()
            .map(|unit| u8::try_from(*unit).ok().map(|b| b.to_ascii_uppercase()))
            .collect::<Option<Vec<_>>>();
        ascii_upper.as_deref().is_some_and(|value| {
            matches!(value, b"CON" | b"PRN" | b"AUX" | b"NUL")
                || value
                    .strip_prefix(b"COM")
                    .or_else(|| value.strip_prefix(b"LPT"))
                    .is_some_and(|n| {
                        matches!(
                            n,
                            b"1" | b"2" | b"3" | b"4" | b"5" | b"6" | b"7" | b"8" | b"9"
                        )
                    })
        })
    }

    fn validate_platform_component(units: &[u16]) -> VfsResult<()> {
        if units.last().is_some_and(|u| matches!(*u, 0x20 | 0x2e)) {
            return Err(VfsError::invalid_path(
                units,
                "Windows names cannot end in a space or dot",
            ));
        }
        if units
            .iter()
            .any(|u| *u < 0x20 || matches!(*u, 0x22 | 0x2a | 0x3a | 0x3c | 0x3e | 0x3f | 0x7c))
        {
            return Err(VfsError::invalid_path(
                units,
                "component is not a valid Windows name",
            ));
        }
        Ok(())
    }

    pub(crate) fn normalize_valid_component(units: &[u16]) -> Vec<u16> {
        String::from_utf16(units).map_or_else(
            |_| {
                units
                    .iter()
                    .map(|u| {
                        u8::try_from(*u)
                            .ok()
                            .map_or(*u, |b| b.to_ascii_lowercase() as u16)
                    })
                    .collect()
            },
            |value| value.to_lowercase().encode_utf16().collect(),
        )
    }
}

#[cfg(unix)]
impl Native {
    const SEPARATOR: u8 = b'/';
    const CURRENT: &[u8] = b".";
    const PARENT: &[u8] = b"..";

    fn encode(value: &str) -> Vec<u8> {
        value.as_bytes().to_vec()
    }

    fn string_from_units(units: Vec<u8>) -> NativeString {
        BString::new(units)
    }

    pub(crate) fn units_to_string_lossy(units: &[u8]) -> String {
        units.to_str_lossy().into_owned()
    }

    fn is_separator(unit: u8) -> bool {
        unit == b'/'
    }

    fn is_reserved_name(_units: &[u8]) -> bool {
        false
    }

    fn validate_platform_component(_units: &[u8]) -> VfsResult<()> {
        Ok(())
    }

    pub(crate) fn normalize_valid_component(units: &[u8]) -> Vec<u8> {
        units.to_vec()
    }
}

impl Native {
    fn validate_component(units: &[VfsPathUnit]) -> VfsResult<()> {
        if units.is_empty() || units == Self::CURRENT || units == Self::PARENT {
            return Err(VfsError::invalid_path(
                units,
                "empty, '.' and '..' components are forbidden",
            ));
        }
        if units.iter().any(|u| *u == 0 || Self::is_separator(*u)) {
            return Err(VfsError::invalid_path(
                units,
                "component contains a separator or NUL",
            ));
        }
        Self::validate_platform_component(units)?;
        if Self::is_reserved_name(units) {
            return Err(VfsError::invalid_path(
                units,
                "component is a reserved device name",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VfsComponent {
    value: NativeString,
}

impl VfsComponent {
    pub fn new(value: impl AsRef<str>) -> VfsResult<Self> {
        Self::from_units(Native::encode(value.as_ref()))
    }

    pub fn from_units(units: Vec<VfsPathUnit>) -> VfsResult<Self> {
        Native::validate_component(&units)?;
        Ok(Self::from_validated(units))
    }

    pub(crate) fn from_validated(units: Vec<VfsPathUnit>) -> Self {
        Self {
            value: Native::string_from_units(units),
        }
    }

    pub fn as_str(&self) -> &VfsStr {
        self.value.borrow()
    }

    pub fn as_slice(&self) -> &[VfsPathUnit] {
        self.as_str().as_slice()
    }

    pub fn to_string_lossy(&self) -> String {
        Native::units_to_string_lossy(self.as_slice())
    }

    pub(crate) fn normalized(&self) -> Vec<VfsPathUnit> {
        Native::normalize_valid_component(self.as_slice())
    }
}

impl fmt::Display for VfsComponent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_string_lossy())
    }
}

#[derive(Eq, Hash, PartialEq)]
#[repr(transparent)]
pub struct VfsPath([VfsPathUnit]);

impl VfsPath {
    fn validate_units(units: &[VfsPathUnit]) -> VfsResult<()> {
        if units.first() != Some(&Native::SEPARATOR) {
            return Err(VfsError::invalid_path(units, "path must be absolute"));
        }
        if units.len() == 1 {
            return Ok(());
        }
        if units.last() == Some(&Native::SEPARATOR) {
            return Err(VfsError::invalid_path(
                units,
                "trailing separators are not canonical",
            ));
        }
        for component in units[1..].split(|unit| *unit == Native::SEPARATOR) {
            Native::validate_component(component)
                .map_err(|error| VfsError::invalid_path(units, error.to_string()))?;
        }
        Ok(())
    }

    fn from_units_unchecked(units: &[VfsPathUnit]) -> &Self {
        unsafe { &*(units as *const [VfsPathUnit] as *const Self) }
    }

    pub fn as_slice(&self) -> &[VfsPathUnit] {
        &self.0
    }

    pub fn is_root(&self) -> bool {
        self.0.len() == 1
    }

    pub fn components(&self) -> impl DoubleEndedIterator<Item = &VfsStr> {
        let rest = &self.0[1..];
        let mut split = rest.split(|unit| *unit == Native::SEPARATOR);
        if rest.is_empty() {
            split.next();
        }
        split.map(VfsStr::from_slice)
    }

    pub(crate) fn component_iter(&self) -> impl DoubleEndedIterator<Item = VfsComponent> + '_ {
        self.components()
            .map(|component| VfsComponent::from_validated(component.as_slice().to_vec()))
    }

    pub fn file_name_component(&self) -> Option<VfsComponent> {
        self.component_iter().next_back()
    }

    pub fn parent(&self) -> Option<VfsPathBuf> {
        if self.is_root() {
            return None;
        }
        let split = self.0.iter().rposition(|unit| *unit == Native::SEPARATOR)?;
        Some(VfsPathBuf(self.0[..split.max(1)].to_vec()))
    }

    pub fn join(&self, component: &VfsComponent) -> VfsPathBuf {
        let mut units = Vec::with_capacity(
            self.0.len() + usize::from(!self.is_root()) + component.as_slice().len(),
        );
        units.extend_from_slice(&self.0);
        if !self.is_root() {
            units.push(Native::SEPARATOR);
        }
        units.extend_from_slice(component.as_slice());
        VfsPathBuf(units)
    }

    pub fn normalized_components(&self) -> Vec<Vec<VfsPathUnit>> {
        self.components()
            .map(|component| Native::normalize_valid_component(component.as_slice()))
            .collect()
    }

    pub fn to_string_lossy(&self) -> String {
        Native::units_to_string_lossy(self.as_slice())
    }
}

impl fmt::Debug for VfsPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("VfsPath")
            .field(&self.to_string_lossy())
            .finish()
    }
}

impl fmt::Display for VfsPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_string_lossy())
    }
}

impl ToOwned for VfsPath {
    type Owned = VfsPathBuf;

    fn to_owned(&self) -> Self::Owned {
        VfsPathBuf(self.0.to_vec())
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct VfsPathBuf(Vec<VfsPathUnit>);

impl VfsPathBuf {
    pub fn root() -> Self {
        Self(vec![Native::SEPARATOR])
    }

    pub fn new(value: impl AsRef<str>) -> VfsResult<Self> {
        Self::from_units(Native::encode(value.as_ref()))
    }

    pub(crate) fn storage(path: &str) -> Self {
        Self::new(format!("/{path}")).unwrap_or_else(|_| Self::root())
    }

    pub fn from_units(units: Vec<VfsPathUnit>) -> VfsResult<Self> {
        VfsPath::validate_units(&units)?;
        Ok(Self(units))
    }

    pub fn as_path(&self) -> &VfsPath {
        VfsPath::from_units_unchecked(&self.0)
    }

    pub fn as_slice(&self) -> &[VfsPathUnit] {
        &self.0
    }

    pub fn components(&self) -> impl DoubleEndedIterator<Item = &VfsStr> {
        self.as_path().components()
    }

    pub fn parent(&self) -> Option<Self> {
        self.as_path().parent()
    }

    pub fn normalized_components(&self) -> Vec<Vec<VfsPathUnit>> {
        self.as_path().normalized_components()
    }

    pub fn to_string_lossy(&self) -> String {
        self.as_path().to_string_lossy()
    }
}

impl AsRef<VfsPath> for VfsPathBuf {
    fn as_ref(&self) -> &VfsPath {
        self.as_path()
    }
}

impl Borrow<VfsPath> for VfsPathBuf {
    fn borrow(&self) -> &VfsPath {
        self.as_path()
    }
}

impl fmt::Display for VfsPathBuf {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_path().fmt(formatter)
    }
}

impl FromStr for VfsPathBuf {
    type Err = VfsError;

    fn from_str(value: &str) -> VfsResult<Self> {
        Self::new(value)
    }
}
