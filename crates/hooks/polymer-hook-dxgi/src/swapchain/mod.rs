//! Creation-time dispatch and the shared virtual DXGI COM frontend.
mod creation;
pub(crate) use creation::{CreationDispatch, create_for_hwnd, create_legacy};
pub use creation::{SwapchainCreateInfo, VirtualSwapchainClaim};

mod factory;
pub use factory::DxgiSwapchainFactory;

mod frontend;
use frontend::DxgiFrontend;
pub use frontend::DxgiRing;

mod object;
pub use object::{VirtualDxgiDriver, VirtualDxgiSwapchain};
