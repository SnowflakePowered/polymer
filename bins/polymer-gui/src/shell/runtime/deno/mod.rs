//! JavaScript and DOM bindings for the Blitz-owned shell document.
//!
//! Blitz is the only DOM. JavaScript sees stable wrapper objects keyed by
//! Blitz node IDs, and every read or write goes straight to the document
//! through synchronous Deno ops. Script only runs while Rust holds no borrow
//! of the document.

macro_rules! shell_ops {
    ($(fn $name:ident($node:ident: f64 $(, $(#[$attr:ident])? $arg:ident: $(&$borrowed:ident)? $($owned:ident)?)*) $(-> $ret:ident)? => |$shell:ident, $id:ident| $body:expr;)*) => {
        $(
            #[op2(fast)]
            pub(super) fn $name(state: &OpState, $node: f64 $(, $(#[$attr])? $arg: $(&$borrowed)? $($owned)?)*) $(-> $ret)? {
                state
                    .borrow::<crate::shell::document::ShellDocuments>()
                    .with_node_mut($node, |$shell, $id| $body)
                    .unwrap_or_default()
            }
        )*
    };
}

mod assets;
mod capture;
mod dom;
mod filesystem;
mod input;
mod media;
mod modules;
mod runtime;
mod scroll;
mod shaders;
mod state;
mod windows;

pub use input::EventResult;
pub(crate) use scroll::{ScrollAlignment, ScrollBehavior, ScrollCommand};

pub(crate) use runtime::Runtime;
pub(crate) use windows::WindowOpener;
