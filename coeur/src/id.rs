//! Identifiants de 256 bits (III.4) et les deux distances (I.2).

use rand::Rng;
use serde::{Deserialize, Serialize};

/// Un identifiant de m = 256 bits ; l'octet 0 est le poids fort, donc `Ord` est l'ordre numérique.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct NodeId(pub [u8; 32]);

impl NodeId {
    pub fn random(rng: &mut impl Rng) -> NodeId {
        NodeId(rng.gen())
    }

    /// Distance XOR, celle du routage (I.2).
    pub fn xor(&self, other: &NodeId) -> NodeId {
        let mut out = [0u8; 32];
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.0[i] ^ other.0[i];
        }
        NodeId(out)
    }

    /// self − other modulo 2^256.
    fn wrapping_sub(&self, other: &NodeId) -> NodeId {
        let mut out = [0u8; 32];
        let mut borrow = 0i16;
        for i in (0..32).rev() {
            let mut d = self.0[i] as i16 - other.0[i] as i16 - borrow;
            borrow = (d < 0) as i16;
            if d < 0 {
                d += 256;
            }
            out[i] = d as u8;
        }
        NodeId(out)
    }

    /// Distance cyclique modulo 2^256, celle des boules (I.2).
    pub fn cyclic_distance(&self, other: &NodeId) -> NodeId {
        self.wrapping_sub(other).min(other.wrapping_sub(self))
    }

    /// Position (0 à 255) du bit de poids fort de `self ^ other`.
    pub fn bucket_index(&self, other: &NodeId) -> Option<usize> {
        let x = self.xor(other);
        let (i, b) = x.0.iter().enumerate().find(|(_, b)| **b != 0)?;
        Some((31 - i) * 8 + 7 - b.leading_zeros() as usize)
    }

    /// Un identifiant tiré au hasard dont `bucket_index` vaut `i`.
    pub fn random_in_bucket(&self, i: usize, rng: &mut impl Rng) -> NodeId {
        assert!(i < 256);
        let mut mask: [u8; 32] = rng.gen();
        let (byte, bit) = (31 - i / 8, i % 8);
        mask[..byte].fill(0);
        mask[byte] &= (1u8 << bit) - 1;
        mask[byte] |= 1 << bit;
        self.xor(&NodeId(mask))
    }

    /// Valeur / 2^256, dans [0, 1).
    pub fn to_fraction(&self) -> f64 {
        self.0.iter().rev().fold(0.0, |acc, &b| (acc + b as f64) / 256.0)
    }

    /// Inverse approché de `to_fraction`, saturé dans [0, 2^256 − 1].
    pub fn from_fraction(f: f64) -> NodeId {
        if f.is_nan() || f <= 0.0 {
            return NodeId([0; 32]);
        }
        if f >= 1.0 {
            return NodeId([0xff; 32]);
        }
        let mut out = [0u8; 32];
        let mut f = f;
        for o in out.iter_mut() {
            f *= 256.0;
            let b = f.floor();
            *o = b as u8;
            f -= b;
        }
        NodeId(out)
    }
}

/// x ∈ B(center, radius) au sens cyclique (I.2).
pub fn in_ball(center: &NodeId, radius: &NodeId, x: &NodeId) -> bool {
    center.cyclic_distance(x) <= *radius
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};

    fn id(last: u8) -> NodeId {
        let mut b = [0u8; 32];
        b[31] = last;
        NodeId(b)
    }
    const MAX: NodeId = NodeId([0xff; 32]);

    #[test]
    fn cyclic_distance_wraps() {
        assert_eq!(id(0).cyclic_distance(&MAX), id(1));
        assert_eq!(MAX.cyclic_distance(&id(0)), id(1));
        assert_eq!(id(3).cyclic_distance(&id(7)), id(4));
    }

    #[test]
    fn ball_crosses_zero() {
        // le schéma de I.2
        assert!(in_ball(&id(0), &id(2), &MAX));
        assert!(!in_ball(&id(0), &id(2), &id(3)));
    }

    #[test]
    fn bucket_index_is_top_bit_of_xor() {
        assert_eq!(id(0).bucket_index(&id(1)), Some(0));
        assert_eq!(id(0).bucket_index(&id(0x80)), Some(7));
        assert_eq!(id(0).bucket_index(&MAX), Some(255));
        assert_eq!(id(5).bucket_index(&id(5)), None);
    }

    #[test]
    fn random_in_bucket_lands_in_bucket() {
        let mut rng = StdRng::seed_from_u64(1);
        let me = NodeId::random(&mut rng);
        for i in [0, 1, 100, 255] {
            assert_eq!(me.bucket_index(&me.random_in_bucket(i, &mut rng)), Some(i));
        }
    }

    #[test]
    fn fraction_round_trips() {
        for f in [0.0, 0.25, 0.5, 1e-6] {
            assert!((NodeId::from_fraction(f).to_fraction() - f).abs() < 1e-12);
        }
    }
}
