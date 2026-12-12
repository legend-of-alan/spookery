//! The `spook` library: the protocol, the GM agent, the AI GM client, and the `spook play` and
//! `spook gm` terminals.

#[cfg(feature = "client")]
pub use spookery_agent as agent;
#[cfg(feature = "client")]
pub mod ai_gm;
#[cfg(feature = "client")]
pub use spookery_client_ui::{gm, http_model, player, terminal};
pub use spookery_protocol as protocol;
