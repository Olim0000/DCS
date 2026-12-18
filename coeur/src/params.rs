use std::time::Duration;

/// Paramètres du réseau (IV.9) : jamais écrits en dur ailleurs.
#[derive(Clone, Debug)]
pub struct Params {
    pub k: usize,
    pub alpha: usize,
    pub beta: usize,
    pub request_timeout: Duration,
}

impl Default for Params {
    fn default() -> Self {
        Params { k: 20, alpha: 3, beta: 20, request_timeout: Duration::from_secs(1) }
    }
}
