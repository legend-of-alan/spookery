//! The `spook` library: the host, the client connections and the two terminals.

#[cfg(feature = "client")]
pub use spookery_agent as agent;
#[cfg(feature = "client")]
pub use spookery_client::{ai_gm, gm, http_model, player, terminal};
pub use spookery_protocol as protocol;
