extern crate self as compose;

pub mod runtime;

#[cfg(feature = "macros")]
pub use compose_macros::{composable, compose_call, Compose};

pub mod prelude {
    #[cfg(feature = "macros")]
    pub use compose_macros::{composable, compose_call, Compose};
    pub use crate::runtime::{
        call_site_hash, restart_group_should_execute, Changed, ComposeContext, Composer, WindowId,
    };
}
