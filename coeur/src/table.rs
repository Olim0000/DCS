//! La table de routage : 256 k-buckets indexés par le bit de poids fort du XOR (I.1, III.2).

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::id::NodeId;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub id: NodeId,
    pub addr: SocketAddr,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Insert {
    Added,
    Refreshed,
    Full { oldest: Contact },
}

pub struct RoutingTable {
    me: NodeId,
    k: usize,
    /// Chaque bucket va du plus ancien au plus récent.
    buckets: Vec<Vec<Contact>>,
}

impl RoutingTable {
    pub fn new(me: NodeId, k: usize) -> RoutingTable {
        RoutingTable { me, k, buckets: vec![Vec::new(); 256] }
    }

    pub fn insert(&mut self, c: Contact) -> Insert {
        let Some(i) = self.me.bucket_index(&c.id) else { return Insert::Refreshed }; //check id != self id
        let bucket = &mut self.buckets[i];
        if let Some(pos) = bucket.iter().position(|x| x.id == c.id) { //cas c est deja dans le bucket
            bucket.remove(pos);
            bucket.push(c);
            return Insert::Refreshed;
        }
        if bucket.len() >= self.k { //check le plus vieux bucket ( a vérifier qu'il est bien ping)
            return Insert::Full { oldest: bucket[0].clone() };
        }
        bucket.push(c);
        Insert::Added
    }

    /// Retire `old` s'il est là, puis insère `new` s'il reste de la place.
    pub fn replace(&mut self, old: &NodeId, new: Contact) {
        self.remove(old);
        self.insert(new);
    }

    pub fn remove(&mut self, id: &NodeId) {
        if let Some(i) = self.me.bucket_index(id) {
            self.buckets[i].retain(|c| c.id != *id);
        }
    }

    pub fn contains(&self, id: &NodeId) -> bool {
        self.me.bucket_index(id).is_some_and(|i| self.buckets[i].iter().any(|c| c.id == *id))
    }

    /// Les `n` contacts les plus proches de `target` au sens XOR, triés. Complexité ?
    pub fn closest(&self, target: &NodeId, n: usize) -> Vec<Contact> {
        let mut all: Vec<Contact> = self.buckets.iter().flatten().cloned().collect();
        all.sort_by_cached_key(|c| c.id.xor(target));
        all.truncate(n);
        all
    }

    pub fn bucket(&self, i: usize) -> &[Contact] {
        &self.buckets[i]
    }

    pub fn non_empty_buckets(&self) -> Vec<usize> {
        (0..256).filter(|&i| !self.buckets[i].is_empty()).collect()
    }

    pub fn len(&self) -> usize {
        self.buckets.iter().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};

    fn contact(id: NodeId, port: u16) -> Contact {
        Contact { id, addr: SocketAddr::from(([127, 0, 0, 1], port)) }
    }

    #[test]
    fn full_bucket_reports_oldest() {
        let mut rng = StdRng::seed_from_u64(1);
        let me = NodeId::random(&mut rng);
        let mut t = RoutingTable::new(me, 2);
        let cs: Vec<_> = (0..3).map(|p| contact(me.random_in_bucket(200, &mut rng), p)).collect();
        assert_eq!(t.insert(cs[0].clone()), Insert::Added);
        assert_eq!(t.insert(cs[1].clone()), Insert::Added);
        assert_eq!(t.insert(cs[2].clone()), Insert::Full { oldest: cs[0].clone() });
    }

    #[test]
    fn reinsert_moves_to_tail_and_updates_addr() {
        let mut rng = StdRng::seed_from_u64(1);
        let me = NodeId::random(&mut rng);
        let mut t = RoutingTable::new(me, 20);
        let (a, b) = (me.random_in_bucket(200, &mut rng), me.random_in_bucket(200, &mut rng));
        t.insert(contact(a, 1));
        t.insert(contact(b, 2));
        assert_eq!(t.insert(contact(a, 3)), Insert::Refreshed);
        assert_eq!(t.bucket(200), &[contact(b, 2), contact(a, 3)]);
    }

    #[test]
    fn self_is_never_stored() {
        let me = NodeId([7; 32]);
        let mut t = RoutingTable::new(me, 20);
        t.insert(contact(me, 1));
        assert_eq!(t.len(), 0);
    }

    #[test]
    fn closest_is_sorted_by_xor() {
        let mut rng = StdRng::seed_from_u64(2);
        let me = NodeId::random(&mut rng);
        let mut t = RoutingTable::new(me, 20);
        let mut ids = Vec::new();
        for p in 0..200 {
            let id = NodeId::random(&mut rng);
            if t.insert(contact(id, p)) == Insert::Added {
                ids.push(id);
            }
        }
        let target = NodeId::random(&mut rng);
        ids.sort_by_key(|id| id.xor(&target));
        let got: Vec<_> = t.closest(&target, 20).into_iter().map(|c| c.id).collect();
        assert_eq!(got, ids[..20]);
    }
}
