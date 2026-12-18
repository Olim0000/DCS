//! Les messages du réseau : PING, FIND_NODE, JOIN et leurs réponses (I.1). Rien d'autre.

use serde::{Deserialize, Serialize};

use crate::id::NodeId;
pub use crate::table::Contact;

pub const MAX_DATAGRAM: usize = 1400;
pub const MAX_NODES: usize = 255;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Body {
    Ping,
    Pong,
    FindNode { target: NodeId },
    Join,
    Nodes(Vec<Contact>),
}

impl Body {
    pub fn is_response(&self) -> bool {
        matches!(self, Body::Pong | Body::Nodes(_))
    }
}

/// L'expéditeur annonce son port d'écoute, pas son adresse : le destinataire prend l'IP source.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Message {
    pub request_id: u64,
    pub sender: NodeId,
    pub listen_port: u16,
    pub body: Body,
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("un Message s'encode toujours")
    }

    /// `None` pour tout datagramme trop long, illisible, suivi d'octets en trop, ou trop chargé.
    pub fn decode(bytes: &[u8]) -> Option<Message> {
        if bytes.len() > MAX_DATAGRAM {
            return None;
        }
        let (msg, rest): (Message, _) = postcard::take_from_bytes(bytes).ok()?;
        if !rest.is_empty() || matches!(&msg.body, Body::Nodes(v) if v.len() > MAX_NODES) {
            return None;
        }
        Some(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    fn msg(body: Body) -> Message {
        Message { request_id: 0xdead_beef_cafe, sender: NodeId([9; 32]), listen_port: 4000, body }
    }

    fn v6_contact(i: u8) -> Contact {
        let addr: SocketAddr = format!("[2001:db8::{i:x}]:65535").parse().unwrap();
        Contact { id: NodeId([i; 32]), addr }
    }

    #[test]
    fn round_trip() {
        for body in [
            Body::Ping,
            Body::Pong,
            Body::FindNode { target: NodeId([3; 32]) },
            Body::Join,
            Body::Nodes(vec![v6_contact(1), v6_contact(2)]),
        ] {
            let m = msg(body);
            assert_eq!(Message::decode(&m.encode()), Some(m));
        }
    }

    #[test]
    fn nodes_reply_with_k_contacts_fits_a_datagram() {
        let m = msg(Body::Nodes((0..20).map(v6_contact).collect()));
        assert!(m.encode().len() <= MAX_DATAGRAM);
    }

    #[test]
    fn decode_rejects_garbage() {
        assert!(Message::decode(&[]).is_none());
        assert!(Message::decode(&[0xff; 64]).is_none());
        assert!(Message::decode(&vec![0u8; MAX_DATAGRAM + 1]).is_none());
        let bytes = msg(Body::FindNode { target: NodeId([3; 32]) }).encode();
        assert!(Message::decode(&bytes[..bytes.len() - 1]).is_none());
    }
}
