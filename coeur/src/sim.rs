//! Un réseau en mémoire, déterministe, pour tester des centaines de nœuds.

use std::collections::HashMap;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::id::NodeId;
use crate::message::{Body, Message};
use crate::transport::{Handler, Transport, TransportError};

#[derive(Default)]
struct Host {
    handler: Option<Arc<dyn Handler>>,
    online: bool,
    sent: usize,
}

#[derive(Default)]
pub struct SimNetwork {
    hosts: Mutex<HashMap<SocketAddr, Host>>,
    next_ip: AtomicU64,
    next_request: AtomicU64,
}

pub struct SimTransport {
    net: Arc<SimNetwork>,
    me: NodeId,
    addr: SocketAddr,
}

impl SimNetwork {
    pub fn new() -> Arc<SimNetwork> {
        Arc::new(SimNetwork::default())
    }

    /// Attribue une adresse `10.x.y.z:4000` unique.
    pub fn transport(self: &Arc<Self>, me: NodeId) -> SimTransport {
        let n = self.next_ip.fetch_add(1, Ordering::Relaxed) + 1;
        assert!(n < 1 << 24, "plus d'adresses en 10.0.0.0/8");
        let ip = Ipv4Addr::from(0x0a00_0000 | n as u32);
        let addr = SocketAddr::from((ip, 4000));
        self.hosts.lock().unwrap().insert(addr, Host { online: true, ..Host::default() });
        SimTransport { net: self.clone(), me, addr }
    }

    pub fn attach(&self, addr: SocketAddr, handler: Arc<dyn Handler>) {
        self.hosts.lock().unwrap().entry(addr).or_insert(Host { online: true, ..Host::default() }).handler =
            Some(handler);
    }

    pub fn set_online(&self, addr: SocketAddr, online: bool) {
        if let Some(h) = self.hosts.lock().unwrap().get_mut(&addr) {
            h.online = online;
        }
    }

    /// Nombre de requêtes émises depuis cette adresse.
    pub fn requests_from(&self, addr: SocketAddr) -> usize {
        self.hosts.lock().unwrap().get(&addr).map_or(0, |h| h.sent)
    }

    fn deliver(&self, from: SocketAddr, to: SocketAddr, msg: Message) -> Result<Message, TransportError> {
        let handler = {
            let mut hosts = self.hosts.lock().unwrap();
            if let Some(h) = hosts.get_mut(&from) {
                h.sent += 1;
            }
            match hosts.get(&to) {
                Some(Host { handler: Some(h), online: true, .. }) => h.clone(),
                _ => return Err(TransportError::Unreachable),
            }
        };
        // Verrou relâché : le handler peut lui-même toucher au réseau.
        handler.handle(from, msg).ok_or(TransportError::Timeout)
    }
}

impl Transport for SimTransport {
    fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    fn request(&self, to: SocketAddr, body: Body) -> impl Future<Output = Result<Message, TransportError>> + Send {
        let msg = Message {
            request_id: self.net.next_request.fetch_add(1, Ordering::Relaxed),
            sender: self.me,
            listen_port: self.addr.port(),
            body,
        };
        async move {
            // Rend la main une fois : les requêtes en vol s'entrelacent et les tâches lancées avancent.
            tokio::task::yield_now().await;
            self.net.deliver(self.addr, to, msg)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo(NodeId);
    impl Handler for Echo {
        fn handle(&self, _from: SocketAddr, msg: Message) -> Option<Message> {
            Some(Message { request_id: msg.request_id, sender: self.0, listen_port: 4000, body: Body::Pong })
        }
    }

    #[tokio::test]
    async fn request_reaches_handler() {
        let net = SimNetwork::new();
        let a = net.transport(NodeId([1; 32]));
        let b = net.transport(NodeId([2; 32]));
        net.attach(b.local_addr(), Arc::new(Echo(NodeId([2; 32]))));
        let reply = a.request(b.local_addr(), Body::Ping).await.unwrap();
        assert_eq!(reply.body, Body::Pong);
        assert_eq!(reply.sender, NodeId([2; 32]));
        assert_eq!(net.requests_from(a.local_addr()), 1);
    }

    #[tokio::test]
    async fn offline_node_is_unreachable() {
        let net = SimNetwork::new();
        let a = net.transport(NodeId([1; 32]));
        let b = net.transport(NodeId([2; 32]));
        net.attach(b.local_addr(), Arc::new(Echo(NodeId([2; 32]))));
        net.set_online(b.local_addr(), false);
        assert_eq!(a.request(b.local_addr(), Body::Ping).await, Err(TransportError::Unreachable));
    }

    #[tokio::test]
    async fn unknown_addr_is_unreachable() {
        let net = SimNetwork::new();
        let a = net.transport(NodeId([1; 32]));
        let nowhere = SocketAddr::from(([10, 9, 9, 9], 4000));
        assert_eq!(a.request(nowhere, Body::Ping).await, Err(TransportError::Unreachable));
    }
}
