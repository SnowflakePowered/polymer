//! GLX capture: the window's back buffer is copied into Vulkan-allocated
//! shared images at each swap.

mod bridge;
pub(super) mod capture;
mod gl;

use super::{CAPTURES, PRESENTATION_LOCK};
use polymer_os_linux::{NativeWindow, WindowLifetime};
use polymer_presentation::{producer::ProducerWindows, swapchain::*};
use std::sync::{Arc, LazyLock};

struct Drawable {
    binding: Arc<FixedSurfaceBinding>,
    _registration: SourceRegistration,
}

static DRAWABLES: LazyLock<dashmap::DashMap<u64, Option<Drawable>>> =
    LazyLock::new(Default::default);
static WINDOWS: LazyLock<dashmap::DashMap<u64, u64>> = LazyLock::new(Default::default);

pub struct GlxSwapchain;

impl GlxSwapchain {
    /// Records the X window behind a drawable from `glXCreateWindow`.
    pub fn window_created(drawable: u64, window: u64) {
        WINDOWS.insert(drawable, window);
    }

    /// # Safety
    /// Called on the presenting thread, with `context` current, before the
    /// native swap.
    pub unsafe fn present(drawable: u64, context: usize) {
        if context == 0 {
            return;
        }
        unsafe { Self::follow_resize(drawable, context) };
        let Some(binding) = DRAWABLES
            .entry(drawable)
            .or_insert_with(|| Self::register(drawable))
            .as_ref()
            .map(|drawable| drawable.binding.clone())
        else {
            return;
        };
        let _presentation = PRESENTATION_LOCK.lock();
        let store = CAPTURES.get_or_init(Default::default);
        unsafe { store.present_fixed(drawable as usize, context, &binding) };
    }

    /// Drops the capture of a window whose size no longer matches its ring,
    /// so the next present registers it again at the new size.
    unsafe fn follow_resize(drawable: u64, context: usize) {
        let resized = DRAWABLES.get(&drawable).is_some_and(|entry| {
            entry.as_ref().is_some_and(|captured| {
                let extent = captured.binding.extent();
                NativeWindow(captured.binding.window().handle as isize)
                    .client_size()
                    .is_some_and(|size| size != (extent.width, extent.height))
            })
        });
        if !resized {
            return;
        }
        let _presentation = PRESENTATION_LOCK.lock();
        if let Some(store) = CAPTURES.get() {
            unsafe { store.retire(drawable as usize, context) };
        }
        DRAWABLES.remove(&drawable);
    }

    fn register(drawable: u64) -> Option<Drawable> {
        let window = WINDOWS.get(&drawable).map_or(drawable, |window| *window);
        match Self::reserve(NativeWindow(window as isize)) {
            Ok(drawable) => drawable,
            Err(error) => {
                tracing::error!(window, %error, "polymer: OpenGL window registration failed");
                None
            }
        }
    }

    fn reserve(window: NativeWindow) -> Result<Option<Drawable>, String> {
        let lifetime = WindowLifetime::identify(window).map_err(|error| error.to_string())?;
        let registration = AssignmentRegistry::global()
            .map_err(str::to_owned)?
            .register(ProducerWindows::candidate(
                window,
                lifetime,
                SourceIdentity {
                    device: 0,
                    object: window.0 as u64,
                    lifetime,
                },
            ))
            .map_err(str::to_owned)?;
        let extent = ProducerWindows::client_extent(window).map_err(|error| error.to_string())?;
        let Some(reservation) = registration.reserve(extent) else {
            return Ok(None);
        };
        let binding = reservation.shared_binding();
        reservation.commit().map_err(str::to_owned)?;
        tracing::info!(
            window = window.0,
            width = extent.width,
            height = extent.height,
            "polymer: capturing OpenGL window"
        );
        Ok(Some(Drawable {
            binding,
            _registration: registration,
        }))
    }

    /// # Safety
    /// Called before the native `glXDestroyContext`. Resources are released
    /// only while `context` is current on this thread; otherwise they leak.
    pub unsafe fn destroy_context(context: usize, current: bool) {
        let _presentation = PRESENTATION_LOCK.lock();
        let Some(store) = CAPTURES.get() else {
            return;
        };
        if current {
            unsafe { store.retire_context(context) };
        } else {
            store.context_destroyed(context);
        }
    }
}
