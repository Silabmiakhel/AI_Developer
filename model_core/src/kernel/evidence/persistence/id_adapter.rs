//! FN-UEGDI-034: canonical decimal bridge to the existing graph registry.
use super::node_id::PersistentNodeId;

pub struct GraphIdentity {
    bytes: [u8; 20],
    start: usize,
}

impl GraphIdentity {
    pub fn new(id: PersistentNodeId) -> Self {
        let mut bytes = [0; 20];
        let mut start = bytes.len();
        let mut value = id.get();
        while value != 0 {
            start -= 1;
            bytes[start] = b'0' + (value % 10) as u8;
            value /= 10;
        }
        Self { bytes, start }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[self.start..]).expect("decimal ASCII invariant")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_standard_decimal_at_boundaries() {
        let mut values = vec![1, u32::MAX as u64, u32::MAX as u64 + 1, u64::MAX];
        for power in 1..=19 {
            let n = 10u64.pow(power);
            values.extend([n-1, n, n+1]);
        }
        for n in values {
            let encoded = GraphIdentity::new(PersistentNodeId::new(n).unwrap());
            assert_eq!(encoded.as_str(), n.to_string());
            assert_eq!(encoded.as_str().parse::<u64>().unwrap(), n);
        }
    }

    #[test]
    fn deterministic_full_width_samples() {
        let mut n = 1u64;
        for _ in 0..10000 {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1);
            if let Some(id) = PersistentNodeId::new(n) {
                assert_eq!(GraphIdentity::new(id).as_str().parse::<u64>().unwrap(), n);
            }
        }
    }
}
