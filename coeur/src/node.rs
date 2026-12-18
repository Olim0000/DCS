//! Le nœud : réponses aux requêtes, lookup itératif, entrée dans le réseau (I.1, II.2).

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::Poll;

use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::SeedableRng;

use crate::estimate::estimate_n;
use crate::id::NodeId;
use crate::message::{Body, Contact, Message, MAX_DATAGRAM, MAX_NODES};
use crate::params::Params;
use crate::table::{Insert, RoutingTable};
use crate::transport::{Handler, Transport, TransportError};

pub struct Node<T: Transport> {
    pub id: NodeId,
    pub params: Params,
    pub table: Mutex<RoutingTable>,
    pub transport: T,
    me: Weak<Node<T>>,
    /// Les têtes de bucket qu'une tâche est déjà en train de pinguer.
    pinging: Mutex<HashSet<NodeId>>,
    /// Graine tirée de l'identifiant : le simulateur reste déterministe.
    rng: Mutex<StdRng>,
}

/// Résultat d'un lookup : les k plus proches vivants triés par XOR, et tous ceux qui ont répondu.
pub struct Lookup {
    pub closest: Vec<Contact>,
    pub seen: Vec<Contact>,
}

type Pending<'a> =
    Pin<Box<dyn Future<Output = (Contact, Result<Message, TransportError>)> + Send + 'a>>;

impl<T: Transport> Node<T> {
    pub fn new(id: NodeId, params: Params, transport: T) -> Arc<Node<T>> {
        Arc::new_cyclic(|me| Node {
            id,
            table: Mutex::new(RoutingTable::new(id, params.k)),
            params,
            transport,
            me: me.clone(),
            pinging: Mutex::new(HashSet::new()),
            rng: Mutex::new(StdRng::from_seed(id.0)),
        })
    }

    pub fn contact(&self) -> Contact {
        Contact {
            id: self.id,
            addr: self.transport.local_addr(),
        }
    }

    /// Insertion directe, sans ping ; bucket plein : le contact est oublié.
    pub fn add_contact(&self, c: Contact) {
        self.table.lock().unwrap().insert(c);
    }

    /// Un contact qui vient de se manifester. Bucket plein : on pingue la tête ;
    /// vivante, elle reste et le nouveau est oublié ; muette, elle est remplacée (I.1).
    fn observe(&self, c: Contact) {
        let Insert::Full { oldest } = self.table.lock().unwrap().insert(c.clone()) else {
            return;
        };
        if !self.pinging.lock().unwrap().insert(oldest.id) {
            return;
        }
        let Some(node) = self.me.upgrade() else {
            return;
        };
        tokio::spawn(async move {
            let alive = matches!(node.transport.request(oldest.addr, Body::Ping).await,
                Ok(m) if m.sender == oldest.id);
            {
                let mut table = node.table.lock().unwrap();
                if alive {
                    table.insert(oldest.clone());
                } else {
                    table.replace(&oldest.id, c);
                }
            }
            node.pinging.lock().unwrap().remove(&oldest.id);
        });
    }

    pub async fn lookup(&self, target: &NodeId) -> Vec<Contact> {
        self.lookup_full(target).await.closest
    }

    /// Le lookup de Kademlia : α requêtes en vol, arrêt quand les k plus proches connus ont tous répondu.
    pub async fn lookup_full(&self, target: &NodeId) -> Lookup {
        let (k, alpha) = (self.params.k, self.params.alpha.max(1));
        let by_distance = |c: &Contact| c.id.xor(target);
        let mut cands = self.table.lock().unwrap().closest(target, k);
        // Chaque identifiant n'est compté qu'une fois, et soi-même jamais.
        let mut known: HashSet<NodeId> = cands.iter().map(|c| c.id).collect();
        known.insert(self.id);
        let mut queried = HashSet::new();
        let mut seen = Vec::new();
        let mut in_flight: Vec<Pending<'_>> = Vec::new();
        loop {
            while in_flight.len() < alpha {
                let Some(c) = cands
                    .iter()
                    .take(k)
                    .find(|c| !queried.contains(&c.id))
                    .cloned()
                else {
                    break;
                };
                queried.insert(c.id);
                let reply = self
                    .transport
                    .request(c.addr, Body::FindNode { target: *target });
                in_flight.push(Box::pin(async move { (c, reply.await) }));
            }
            if in_flight.is_empty() {
                break;
            }
            let (c, res) = next_ready(&mut in_flight).await;
            match res {
                Ok(Message {
                    sender,
                    body: Body::Nodes(list),
                    ..
                }) if sender == c.id => {
                    self.observe(c.clone());
                    seen.push(c);
                    cands.extend(list.into_iter().filter(|n| known.insert(n.id)));
                    cands.sort_by_cached_key(by_distance);
                }
                _ => {
                    cands.retain(|x| x.id != c.id);
                    self.table.lock().unwrap().remove(&c.id);
                }
            }
        }
        // Les k premiers ont tous été interrogés, et les muets retirés : ils ont tous répondu.
        cands.truncate(k);
        Lookup {
            closest: cands,
            seen,
        }
    }

    /// Entrer par un bootstrap, puis reconstruire ses buckets soi-même (II.2.b).
    pub async fn join(&self, bootstrap: SocketAddr) -> Result<(), TransportError> {
        let reply = self.transport.request(bootstrap, Body::Join).await?;
        let Body::Nodes(list) = reply.body else {
            return Err(TransportError::Unreachable);
        };
        self.add_contact(Contact {
            id: reply.sender,
            addr: bootstrap,
        });
        for c in list {
            self.add_contact(c);
        }
        self.lookup(&self.id).await;
        self.refresh().await;
        Ok(())
    }

    /// Un lookup vers un identifiant aléatoire de chaque bucket non vide.
    pub async fn refresh(&self) {
        let buckets = self.table.lock().unwrap().non_empty_buckets();
        for i in buckets {
            let target = self.id.random_in_bucket(i, &mut *self.rng.lock().unwrap());
            self.lookup(&target).await;
        }
    }

    pub(crate) fn random_id(&self) -> NodeId {
        NodeId::random(&mut *self.rng.lock().unwrap())
    }

    /// Estimer n (II.1) : sa propre adresse plus `targets − 1` cibles aléatoires ;
    /// autour de chacune, les k plus proches donnent c_i et d_i.
    pub async fn estimate(&self, targets: usize) -> Option<f64> {
        // shortcut: les k plus proches au sens XOR, que le lookup trouve sûrement, et non au sens cyclique :
        // la boule XOR de rayon d compte d + 1 identifiants, soit la mesure d'une boule cyclique de rayon d/2.
        // Prendre les voisins cycliques parmi les nœuds vus sous-estime n de moitié ; la phase 3 (boules)
        // cherchera des deux côtés de la cible.
        let mut samples = Vec::new();
        for i in 0..targets.max(1) {
            let target = if i == 0 { self.id } else { self.random_id() };
            let closest = self.lookup(&target).await;
            if let Some(far) = closest.last() {
                samples.push((closest.len(), far.id.xor(&target).to_fraction() / 2.0));
            }
        }
        estimate_n(&samples)
    }

    /// Réponse à JOIN : pour chaque bucket du demandeur, jusqu'à k contacts tirés de la table,
    /// pris tour à tour d'un bucket à l'autre jusqu'à remplir un datagramme. Aucune requête émise (II.2.b).
    fn join_reply(&self, requester: &NodeId) -> Vec<Contact> {
        // shortcut: la réponse tient en un datagramme (~33 contacts IPv4), pas 255 ; le lookup qui suit complète.
        const HEADER: usize = 10 + 32 + 3 + 1 + 2; // request_id, expéditeur, port, variante, longueur
        let mut groups: BTreeMap<usize, Vec<Contact>> = BTreeMap::new();
        {
            let table = self.table.lock().unwrap();
            for i in table.non_empty_buckets() {
                for c in table.bucket(i) {
                    if let Some(j) = requester.bucket_index(&c.id) {
                        groups.entry(j).or_default().push(c.clone());
                    }
                }
            }
        }
        let mut rng = self.rng.lock().unwrap();
        for g in groups.values_mut() {
            g.shuffle(&mut *rng);
            g.truncate(self.params.k);
        }
        let (mut out, mut size) = (Vec::new(), HEADER);
        for round in 0..self.params.k {
            for g in groups.values() {
                let Some(c) = g.get(round) else { continue };
                let len = postcard::to_allocvec(c).map_or(usize::MAX, |v| v.len());
                if out.len() == MAX_NODES || size.saturating_add(len) > MAX_DATAGRAM {
                    return out;
                }
                size += len;
                out.push(c.clone());
            }
        }
        out
    }
}

/// Attend la première des requêtes en vol qui aboutit, et la retire.
async fn next_ready<F: Future + Unpin>(in_flight: &mut Vec<F>) -> F::Output {
    std::future::poll_fn(|cx| {
        for i in 0..in_flight.len() {
            if let Poll::Ready(out) = Pin::new(&mut in_flight[i]).poll(cx) {
                in_flight.swap_remove(i);
                return Poll::Ready(out);
            }
        }
        Poll::Pending
    })
    .await
}

impl<T: Transport> Handler for Node<T> {
    fn handle(&self, from: SocketAddr, msg: Message) -> Option<Message> {
        let sender = Contact {
            id: msg.sender,
            addr: SocketAddr::new(from.ip(), msg.listen_port),
        };
        let body = match msg.body {
            Body::Ping => Body::Pong,
            Body::FindNode { target } => {
                Body::Nodes(self.table.lock().unwrap().closest(&target, self.params.k))
            }
            Body::Join => Body::Nodes(self.join_reply(&msg.sender)),
            Body::Pong | Body::Nodes(_) => return None,
        };
        self.observe(sender);
        Some(Message {
            request_id: msg.request_id,
            sender: self.id,
            listen_port: self.transport.local_addr().port(),
            body,
        })
    }
}
