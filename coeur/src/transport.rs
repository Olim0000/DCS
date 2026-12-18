//! Ce dont le nœud a besoin du réseau, et rien de plus : la logique ne voit que ces deux traits.

use std::future::Future;
use std::net::SocketAddr;

use crate::message::{Body, Message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    Timeout,
    Unreachable,
}

/// Répond à une requête reçue ; synchrone, il rend la réponse (ou rien).
pub trait Handler: Send + Sync + 'static {
    fn handle(&self, from: SocketAddr, msg: Message) -> Option<Message>;
}

pub trait Transport: Send + Sync + 'static {
    fn local_addr(&self) -> SocketAddr;
    /// Le transport remplit `request_id`, `sender` et `listen_port`.
    fn request(&self, to: SocketAddr, body: Body) -> impl Future<Output = Result<Message, TransportError>> + Send;
}
