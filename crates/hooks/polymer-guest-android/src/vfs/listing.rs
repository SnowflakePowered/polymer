use super::{Vfs, remote::Remote};
use dashmap::DashMap;
use libc::{DIR, c_int, dirent};
use rustix::io::Errno;
use std::{ffi::c_void, sync::LazyLock};

/// A directory stream synthesized from a `List` reply.
pub(super) struct Listing {
    pub(super) entries: Vec<dirent>,
    pub(super) position: usize,
    pub(super) descriptor: c_int,
}

/// The open listings, by the address each was handed out as a `DIR`.
pub(super) static LISTINGS: LazyLock<DashMap<usize, Box<Listing>>> = LazyLock::new(DashMap::new);

impl Vfs {
    /// Runs `body` on `directory` when it is a VFS listing.
    pub(super) fn listing<T>(
        directory: *mut DIR,
        body: impl FnOnce(&mut Listing) -> T,
    ) -> Option<T> {
        LISTINGS
            .get_mut(&(directory as usize))
            .map(|mut listing| body(&mut listing))
    }

    /// Lists the VFS directory at `rest` as a `DIR`, whose descriptor is `descriptor` or a new one.
    pub(super) fn open_listing(rest: &str, descriptor: Option<c_int>) -> *mut DIR {
        let listing = Remote::list(rest).and_then(|entries| {
            Ok(Listing {
                entries,
                position: 0,
                descriptor: descriptor
                    .map_or_else(|| Remote::directory_descriptor(rest, libc::O_CLOEXEC), Ok)?,
            })
        });
        match listing {
            Ok(listing) => {
                let listing = Box::new(listing);
                let directory = std::ptr::from_ref::<Listing>(&listing)
                    .cast_mut()
                    .cast::<DIR>();
                LISTINGS.insert(directory as usize, listing);
                directory
            }
            Err(error) => Self::fail(error, std::ptr::null_mut()),
        }
    }

    pub(super) fn scan(
        rest: &str,
        list: *mut *mut *mut dirent,
        filter: Option<unsafe extern "C" fn(*const dirent) -> c_int>,
        compare: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> c_int>,
    ) -> c_int {
        let entries = match Remote::list(rest) {
            Ok(entries) => entries,
            Err(error) => return Self::fail(error, -1),
        };
        let mut selected = Vec::new();
        let release = |selected: &[*mut dirent]| {
            selected
                .iter()
                .for_each(|entry| unsafe { libc::free(entry.cast()) })
        };
        for entry in entries {
            if filter.is_some_and(|filter| unsafe { filter(&entry) } == 0) {
                continue;
            }
            let copy = unsafe { libc::malloc(std::mem::size_of::<dirent>()) }.cast::<dirent>();
            if copy.is_null() {
                release(&selected);
                return Self::fail(Errno::NOMEM, -1);
            }
            unsafe { copy.write(entry) };
            selected.push(copy);
        }
        let size = std::mem::size_of::<*mut dirent>();
        let array = unsafe { libc::malloc(size * selected.len().max(1)) }.cast::<*mut dirent>();
        if array.is_null() {
            release(&selected);
            return Self::fail(Errno::NOMEM, -1);
        }
        unsafe { std::ptr::copy_nonoverlapping(selected.as_ptr(), array, selected.len()) };
        if let Some(compare) = compare {
            unsafe { libc::qsort(array.cast(), selected.len(), size, Some(compare)) };
        }
        unsafe { list.write(array) };
        selected.len() as c_int
    }

    /// The next entry of `directory` when it is a VFS listing, null at its end; `None` for any other stream.
    pub(super) fn advance(directory: *mut DIR) -> Option<*mut dirent> {
        Self::listing(directory, |listing| {
            match listing.entries.get_mut(listing.position) {
                Some(entry) => {
                    listing.position += 1;
                    std::ptr::from_mut(entry)
                }
                None => std::ptr::null_mut(),
            }
        })
    }
}
