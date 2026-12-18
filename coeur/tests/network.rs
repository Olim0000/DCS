//! Le réseau simulé, à plusieurs centaines de nœuds, de manière déterministe.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dcs_coeur::estimate::ball_radius;
use dcs_coeur::id::{in_ball, NodeId};
use dcs_coeur::message::{Body, Contact, Message};
use dcs_coeur::node::Node;
use dcs_coeur::params::Params;
use dcs_coeur::sim::{SimNetwork, SimTransport};
use dcs_coeur::transport::{Handler, Transport, TransportError};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

type SimNode = Arc<Node<SimTransport>>;

fn new_node(net: &Arc<SimNetwork>, id: NodeId, params: &Params) -> SimNode {
    let node = Node::new(id, params.clone(), net.transport(id));
    net.attach(node.transport.local_addr(), node.clone());
    node
}

/// Laisse tourner les tâches lancées (pings de têtes de bucket).
async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

/// n nœuds, entrés un à un par `join` auprès du nœud 0.
async fn sim_network(n: usize, params: Params, seed: u64) -> (Arc<SimNetwork>, Vec<SimNode>) {
    let net = SimNetwork::new();
    let mut rng = StdRng::seed_from_u64(seed);
    let nodes: Vec<SimNode> = (0..n)
        .map(|_| new_node(&net, NodeId::random(&mut rng), &params))
        .collect();
    let boot = nodes[0].transport.local_addr();
    for node in &nodes[1..] {
        node.join(boot).await.unwrap();
        settle().await;
    }
    (net, nodes)
}

/// Combien des 20 vrais plus proches de `target` (parmi `pool`, hors `from`) le lookup trouve.
async fn found_of_20(from: &SimNode, pool: &[&SimNode], target: &NodeId) -> usize {
    let mut truth: Vec<NodeId> = pool
        .iter()
        .map(|n| n.id)
        .filter(|id| *id != from.id)
        .collect();
    truth.sort_by_key(|id| id.xor(target));
    truth.truncate(20);
    let got: HashSet<NodeId> = from
        .lookup(target)
        .await
        .into_iter()
        .map(|c| c.id)
        .collect();
    truth.iter().filter(|id| got.contains(id)).count()
}

async fn assert_routes(nodes: &[SimNode], online: &[&SimNode], seed: u64) {
    let mut rng = StdRng::seed_from_u64(seed);
    for _ in 0..20 {
        let target = NodeId::random(&mut rng);
        let from = online[rng.gen_range(0..online.len())];
        let found = found_of_20(from, online, &target).await;
        assert!(
            found >= 18,
            "{found}/20 trouvés parmi {} nœuds",
            nodes.len()
        );
    }
}

#[tokio::test]
async fn lookup_finds_true_closest() {
    let (_net, nodes) = sim_network(500, Params::default(), 3).await;
    let all: Vec<&SimNode> = nodes.iter().collect();
    assert_routes(&nodes, &all, 30).await;
}

#[tokio::test]
async fn lookup_survives_offline_nodes() {
    let (net, nodes) = sim_network(500, Params::default(), 3).await;
    let mut rng = StdRng::seed_from_u64(31);
    let mut online = Vec::new();
    for n in &nodes {
        if rng.gen_bool(0.2) {
            net.set_online(n.transport.local_addr(), false);
        } else {
            online.push(n);
        }
    }
    // Les tables des survivants listent encore les morts : un tour de rafraîchissement (II.2.b) les purge.
    for n in &online {
        n.refresh().await;
        settle().await;
    }
    assert_routes(&nodes, &online, 30).await;
}

#[tokio::test]
async fn lookup_in_tiny_network() {
    let (_net, nodes) = sim_network(5, Params::default(), 5).await;
    let got: HashSet<NodeId> = nodes[0]
        .lookup(&NodeId([0x42; 32]))
        .await
        .into_iter()
        .map(|c| c.id)
        .collect();
    let others: HashSet<NodeId> = nodes[1..].iter().map(|n| n.id).collect();
    assert_eq!(got, others);
}

/// Répond à tout FIND_NODE par [demandeur, lui-même, X, X].
struct Liar {
    me: Contact,
    requester: Contact,
    x: Contact,
}

impl Handler for Liar {
    fn handle(&self, _from: SocketAddr, msg: Message) -> Option<Message> {
        let body = match msg.body {
            Body::FindNode { .. } => Body::Nodes(vec![
                self.requester.clone(),
                self.me.clone(),
                self.x.clone(),
                self.x.clone(),
            ]),
            _ => Body::Pong,
        };
        Some(Message {
            request_id: msg.request_id,
            sender: self.me.id,
            listen_port: self.me.addr.port(),
            body,
        })
    }
}

#[tokio::test]
async fn lookup_ignores_self_and_duplicates() {
    let net = SimNetwork::new();
    let params = Params::default();
    let r = new_node(&net, NodeId([1; 32]), &params);
    let x = new_node(&net, NodeId([2; 32]), &params);
    let m_id = NodeId([3; 32]);
    let m = Contact {
        id: m_id,
        addr: net.transport(m_id).local_addr(),
    };
    net.attach(
        m.addr,
        Arc::new(Liar {
            me: m.clone(),
            requester: r.contact(),
            x: x.contact(),
        }),
    );
    r.add_contact(m.clone());

    let got: Vec<NodeId> = r
        .lookup(&NodeId([0; 32]))
        .await
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert!(!got.contains(&r.id));
    assert_eq!(
        got.iter().collect::<HashSet<_>>().len(),
        got.len(),
        "doublon dans {got:?}"
    );
    assert!(got.contains(&m_id) && got.contains(&x.id));
}

#[tokio::test]
async fn full_bucket_keeps_live_oldest() {
    let net = SimNetwork::new();
    let params = Params {
        k: 1,
        ..Params::default()
    };
    let mut rng = StdRng::seed_from_u64(6);
    let me = new_node(&net, NodeId::random(&mut rng), &params);
    let a = new_node(&net, me.id.random_in_bucket(255, &mut rng), &params);
    let b = new_node(&net, me.id.random_in_bucket(255, &mut rng), &params);
    me.add_contact(a.contact());

    b.transport
        .request(me.transport.local_addr(), Body::Ping)
        .await
        .unwrap();
    settle().await;
    assert_eq!(me.table.lock().unwrap().bucket(255), &[a.contact()]);

    net.set_online(a.transport.local_addr(), false);
    b.transport
        .request(me.transport.local_addr(), Body::Ping)
        .await
        .unwrap();
    settle().await;
    assert_eq!(me.table.lock().unwrap().bucket(255), &[b.contact()]);
}

#[tokio::test]
async fn network_built_by_joins_routes() {
    let (_net, nodes) = sim_network(300, Params::default(), 7).await;
    let all: Vec<&SimNode> = nodes.iter().collect();
    assert_routes(&nodes, &all, 70).await;
}

#[tokio::test]
async fn bootstrap_does_not_relay() {
    let (net, nodes) = sim_network(50, Params::default(), 8).await;
    let boot = nodes[0].transport.local_addr();
    let newcomer = new_node(&net, NodeId([0x77; 32]), &Params::default());
    settle().await;
    let before = net.requests_from(boot);
    let reply = newcomer.transport.request(boot, Body::Join).await.unwrap();
    assert!(matches!(reply.body, Body::Nodes(ref v) if !v.is_empty()));
    // La réponse est bâtie sans aucune requête : le JOIN n'est pas relayé (II.2.b).
    assert_eq!(net.requests_from(boot), before);
    // Ensuite, au plus l'entretien ordinaire de sa table : un ping de tête de bucket.
    settle().await;
    assert!(net.requests_from(boot) <= before + 1);
}

#[tokio::test]
async fn join_fails_when_bootstrap_is_down() {
    let (net, nodes) = sim_network(2, Params::default(), 9).await;
    let boot = nodes[0].transport.local_addr();
    net.set_online(boot, false);
    let newcomer = new_node(&net, NodeId([0x77; 32]), &Params::default());
    let start = Instant::now();
    assert_eq!(newcomer.join(boot).await, Err(TransportError::Unreachable));
    assert!(start.elapsed() < 2 * Params::default().request_timeout + Duration::ZERO);
}

#[tokio::test]
async fn estimate_in_simulated_network() {
    let n = 2000;
    let (_net, nodes) = sim_network(n, Params::default(), 4).await;
    let mut rng = StdRng::seed_from_u64(40);
    for _ in 0..5 {
        let node = &nodes[rng.gen_range(0..n)];
        let est = node.estimate(8).await.unwrap();
        assert!(
            (0.65..=1.35).contains(&(est / n as f64)),
            "n̂ = {est:.0} pour n = {n}"
        );
    }
}

#[tokio::test]
async fn radius_gives_about_beta_nodes() {
    let (_net, nodes) = sim_network(2000, Params::default(), 4).await;
    let params = Params::default();
    let radius = ball_radius(params.beta, nodes[1].estimate(8).await.unwrap());
    let mut rng = StdRng::seed_from_u64(41);
    for _ in 0..10 {
        let target = NodeId::random(&mut rng);
        let inside = nodes
            .iter()
            .filter(|n| in_ball(&target, &radius, &n.id))
            .count();
        assert!(
            (params.beta / 2..=2 * params.beta).contains(&inside),
            "{inside} nœuds dans la boule"
        );
    }
}
