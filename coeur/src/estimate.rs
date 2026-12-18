//! Estimer n sans croire personne (II.1), et en déduire le rayon des boules (I.2).

use crate::id::NodeId;

/// Chaque échantillon est (c_i, d_i / 2^m) : c_i nœuds trouvés autour d'une cible, le plus lointain à d_i.
/// n̂ = Σ(c_i − 1) / Σ 2·d_i (II.1). Les cibles dégénérées (c_i < 2 ou d_i = 0) sont écartées.
pub fn estimate_n(samples: &[(usize, f64)]) -> Option<f64> {
    let kept = samples.iter().filter(|&&(c, d)| c >= 2 && d > 0.0);
    let (num, den) = kept.fold((0.0, 0.0), |(num, den), &(c, d)| (num + (c - 1) as f64, den + 2.0 * d));
    (den > 0.0).then(|| num / den)
}

/// ε_β tel qu'une boule contienne à peu près β nœuds : β ≈ n · (2ε + 1) / 2^m (I.2).
pub fn ball_radius(beta: usize, n: f64) -> NodeId {
    NodeId::from_fraction((beta as f64 / n - 2f64.powi(-256)) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_matches_uniform_density() {
        let n = estimate_n(&[(21, 20.0 / 1e6 / 2.0); 8]).unwrap();
        assert!((n - 1e6).abs() / 1e6 < 0.01, "{n}");
    }

    #[test]
    fn estimate_skips_degenerate_targets() {
        assert_eq!(estimate_n(&[(1, 0.1), (5, 0.0)]), None);
        assert_eq!(estimate_n(&[]), None);
        let good = [(21, 1e-5); 4];
        let mut mixed = good.to_vec();
        mixed.extend([(1, 0.1), (5, 0.0)]);
        assert_eq!(estimate_n(&mixed), estimate_n(&good));
    }

    #[test]
    fn radius_inverts_density() {
        assert!((ball_radius(20, 1e6).to_fraction() - 1e-5).abs() < 1e-15);
    }
}
