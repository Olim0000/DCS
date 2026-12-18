//! dcsd, le démon cœur de DCS. Phase 1 : un nœud du réseau, rien d'autre.

use std::net::SocketAddr;
use std::time::Duration;

use dcs_coeur::estimate::ball_radius;
use dcs_coeur::id::NodeId;
use dcs_coeur::node::Node;
use dcs_coeur::params::Params;
use dcs_coeur::udp::UdpTransport;
use tokio::time::{interval_at, Instant};

const USAGE: &str = "usage : dcsd --listen <ip:port> [--bootstrap <ip:port>]";
const REFRESH_EVERY: Duration = Duration::from_secs(3600);
const ESTIMATE_EVERY: Duration = Duration::from_secs(600);

#[derive(Debug, PartialEq)]
struct Args {
    listen: SocketAddr,
    bootstrap: Option<SocketAddr>,
}

/// Deux options ne justifient pas une dépendance.
fn parse_args(args: &[String]) -> Result<Args, String> {
    let (mut listen, mut bootstrap) = (None, None);
    let mut it = args.iter();
    while let Some(opt) = it.next() {
        let slot = match opt.as_str() {
            "--listen" => &mut listen,
            "--bootstrap" => &mut bootstrap,
            _ => return Err(format!("option inconnue : {opt}")),
        };
        let value = it.next().ok_or(format!("{opt} attend une adresse ip:port"))?;
        *slot = Some(value.parse::<SocketAddr>().map_err(|_| format!("adresse invalide pour {opt} : {value}"))?);
    }
    Ok(Args { listen: listen.ok_or("--listen est obligatoire")?, bootstrap })
}

async fn report(node: &Node<UdpTransport>) {
    let short: String = node.id.0[..4].iter().map(|b| format!("{b:02x}")).collect();
    let contacts = node.table.lock().unwrap().len();
    match node.estimate(8).await {
        Some(n) => {
            let radius = ball_radius(node.params.beta, n).to_fraction();
            eprintln!("{short} contacts={contacts} n̂={n:.0} rayon={radius:.3e}·2^256");
        }
        None => eprintln!("{short} contacts={contacts} n̂=? rayon=?"),
    }
}

#[tokio::main]
async fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = parse_args(&raw).unwrap_or_else(|e| {
        eprintln!("dcsd : {e}\n{USAGE}");
        std::process::exit(2);
    });
    let params = Params::default();
    let id = NodeId::random(&mut rand::thread_rng());
    let transport = UdpTransport::bind(args.listen, id, params.request_timeout).await.unwrap_or_else(|e| {
        eprintln!("dcsd : impossible d'écouter sur {} : {e}", args.listen);
        std::process::exit(1);
    });
    let node = Node::new(id, params, transport);
    node.transport.serve(node.clone());
    // Sans bootstrap, le nœud en est un lui-même.
    if let Some(boot) = args.bootstrap {
        if let Err(e) = node.join(boot).await {
            eprintln!("dcsd : entrée impossible par {boot} : {e:?}");
            std::process::exit(1);
        }
    }

    let mut refresh = interval_at(Instant::now() + REFRESH_EVERY, REFRESH_EVERY);
    let mut estimate = interval_at(Instant::now() + ESTIMATE_EVERY, ESTIMATE_EVERY);
    loop {
        tokio::select! {
            _ = refresh.tick() => node.refresh().await,
            _ = estimate.tick() => report(&node).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Args, String> {
        parse_args(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn listen_alone_is_accepted() {
        assert_eq!(parse("--listen 127.0.0.1:4000"), Ok(Args { listen: "127.0.0.1:4000".parse().unwrap(), bootstrap: None }));
    }

    #[test]
    fn missing_listen_is_refused() {
        assert!(parse("--bootstrap 127.0.0.1:4000").is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn invalid_address_is_cited() {
        assert!(parse("--listen 127.0.0.1").unwrap_err().contains("127.0.0.1"));
        assert!(parse("--listen").is_err());
    }

    #[test]
    fn unknown_option_is_refused() {
        assert!(parse("--listen 127.0.0.1:4000 --verbose").unwrap_err().contains("--verbose"));
    }
}
