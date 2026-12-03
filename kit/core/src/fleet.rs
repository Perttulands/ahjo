//! The fleet's peer list (`ahjo_core::frame::NODES`): an app asks the
//! serving node for it, and the node sends it and each change to it as
//! JSON.

use serde::{Deserialize, Serialize};

use crate::frame::{NODES, NODES_ON};

/// One node of the fleet, as the serving node lists it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Peer {
    pub node: String,
    pub device: String,
    pub environment: String,
    pub version: String,
    pub protocol: u32,
    pub state: String,
    /// Where it answered on the tailnet, to dial it directly; empty from a
    /// node that does not say.
    #[serde(default)]
    pub address: String,
}

/// `0x03` and the peer list as JSON.
pub fn nodes(peers: &[Peer]) -> Vec<u8> {
    let mut frame = vec![NODES];
    serde_json::to_writer(&mut frame, peers).expect("a peer list is JSON");
    frame
}

/// A nodes frame's body as the peer list.
pub fn read_nodes(body: &[u8]) -> Option<Vec<Peer>> {
    serde_json::from_slice(body).ok()
}

/// `0x1b`, 1: asks the serving node for its peer list, and for each change
/// to it.
pub fn nodes_on() -> Vec<u8> {
    vec![NODES_ON, 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_peer_list() {
        let list = read_nodes(br#"[{"node":"b","device":"lap","environment":"windows","version":"1","protocol":18,"state":"online"}]"#).unwrap();
        assert_eq!((list[0].node.as_str(), list[0].address.as_str()), ("b", ""));
        assert_eq!(read_nodes(&nodes(&list)[1..]), Some(list));
        assert_eq!(nodes_on(), [NODES_ON, 1]);
    }
}
