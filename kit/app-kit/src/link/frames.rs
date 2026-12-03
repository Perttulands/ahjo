//! The frames the link speaks itself (docs/protocol.md), as `ahjo_core`
//! writes and reads them: the peer list and a channel's on and off. Every
//! other kind belongs to a page, which decodes its own.

pub use ahjo_core::fleet::{Peer, nodes_on, read_nodes as nodes};
pub use ahjo_core::frame::{NODES, channel};
