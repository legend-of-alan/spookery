//! The `spook` library: the protocol, the GM agent, the AI GM client and the model it plays
//! through, and the `spook play` and `spook gm` terminals.

#[cfg(feature = "client")]
pub use spookery_agent as agent;
#[cfg(feature = "client")]
pub mod ai_gm;
#[cfg(feature = "client")]
pub use spookery_client_ui::{gm, player, terminal};
#[cfg(feature = "client")]
pub use spookery_model::http_model;
pub use spookery_protocol as protocol;
