//! Le transport réel : UDP, en clair en phase 1 (contrainte 6).

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::oneshot;

use crate::id::NodeId;
use crate::message::{Body, Message};
use crate::transport::{Handler, Transport, TransportError};

pub struct UdpTransport {
    inner: Arc<Inner>,
}

struct Inner {
    socket: UdpSocket,
    me: NodeId,
    local: SocketAddr,
    timeout: Duration,
    next_id: AtomicU64,
    /// Requêtes en attente : la réponse doit venir de l'adresse interrogée.
    pending: Mutex<HashMap<u64, (SocketAddr, oneshot::Sender<Message>)>>,
}

impl UdpTransport {
    pub async fn bind(addr: SocketAddr, me: NodeId, timeout: Duration) -> io::Result<UdpTransport> {
        let socket = UdpSocket::bind(addr).await?;
        let local = socket.local_addr()?;
        let inner = Inner {
            socket,
            me,
            local,
            timeout,
            next_id: AtomicU64::new(rand::random()),
            pending: Mutex::new(HashMap::new()),
        };
        Ok(UdpTransport { inner: Arc::new(inner) })
    }

    /// Lance la boucle de réception. Un datagramme illisible, ou une réponse que personne n'attend, est ignoré.
    pub fn serve(&self, handler: Arc<dyn Handler>) {
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 65536];
            loop {
                // Une erreur de réception (ICMP d'un pair disparu) ne doit pas arrêter le nœud.
                let Ok((len, from)) = inner.socket.recv_from(&mut buf).await else { continue };
                let Some(msg) = Message::decode(&buf[..len]) else { continue };
                if msg.body.is_response() {
                    let mut pending = inner.pending.lock().unwrap();
                    if pending.get(&msg.request_id).is_some_and(|(to, _)| *to == from) {
                        let (_, tx) = pending.remove(&msg.request_id).unwrap();
                        let _ = tx.send(msg);
                    }
                } else if let Some(reply) = handler.handle(from, msg) {
                    let _ = inner.socket.send_to(&reply.encode(), from).await;
                }
            }
        });
    }
}

impl Transport for UdpTransport {
    fn local_addr(&self) -> SocketAddr {
        self.inner.local
    }

    fn request(&self, to: SocketAddr, body: Body) -> impl Future<Output = Result<Message, TransportError>> + Send {
        let inner = &self.inner;
        async move {
            let request_id = inner.next_id.fetch_add(1, Ordering::Relaxed);
            let (tx, rx) = oneshot::channel();
            inner.pending.lock().unwrap().insert(request_id, (to, tx));
            let msg = Message { request_id, sender: inner.me, listen_port: inner.local.port(), body };
            let result = match inner.socket.send_to(&msg.encode(), to).await {
                Err(_) => Err(TransportError::Unreachable),
                Ok(_) => match tokio::time::timeout(inner.timeout, rx).await {
                    Ok(Ok(reply)) => Ok(reply),
                    _ => Err(TransportError::Timeout),
                },
            };
            inner.pending.lock().unwrap().remove(&request_id);
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::Node;
    use crate::params::Params;
    use std::time::Instant;

    async fn udp_node(timeout: Duration) -> Arc<Node<UdpTransport>> {
        let id = NodeId::random(&mut rand::thread_rng());
        let t = UdpTransport::bind("127.0.0.1:0".parse().unwrap(), id, timeout).await.unwrap();
        let node = Node::new(id, Params { request_timeout: timeout, ..Params::default() }, t);
        node.transport.serve(node.clone());
        node
    }

    #[tokio::test]
    async fn two_nodes_ping_and_find() {
        let a = udp_node(Duration::from_millis(500)).await;
        let b = udp_node(Duration::from_millis(500)).await;
        a.join(b.transport.local_addr()).await.unwrap();
        assert!(b.table.lock().unwrap().contains(&a.id));
        assert!(a.lookup(&b.id).await.contains(&b.contact()));
    }

    #[tokio::test]
    async fn request_to_dead_port_times_out() {
        let dead = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap(); // libéré aussitôt
        let a = udp_node(Duration::from_millis(200)).await;
        let start = Instant::now();
        assert_eq!(a.transport.request(dead, Body::Ping).await, Err(TransportError::Timeout));
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(200) && elapsed < Duration::from_millis(400), "{elapsed:?}");
    }

    #[tokio::test]
    async fn udp_ignores_garbage() {
        let node = udp_node(Duration::from_millis(500)).await;
        let to = node.transport.local_addr();
        let raw = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        raw.send_to(&[0xff; 64], to).await.unwrap();
        raw.send_to(&vec![0u8; 9000], to).await.unwrap();
        let other = udp_node(Duration::from_millis(500)).await;
        let reply = other.transport.request(to, Body::Ping).await.unwrap();
        assert_eq!((reply.body, reply.sender), (Body::Pong, node.id));
    }
}
