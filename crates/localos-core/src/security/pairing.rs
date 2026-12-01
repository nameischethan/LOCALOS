//! Pairing verification code.
//!
//! Both devices compute the same 6-digit code from the two certificate
//! fingerprints and show it to their users. If someone is relaying the
//! connection (man-in-the-middle), each leg has different certificates, so the
//! two screens show different codes.

pub fn pairing_code(fingerprint_a: &str, fingerprint_b: &str) -> String {
    let (first, second) = if fingerprint_a <= fingerprint_b {
        (fingerprint_a, fingerprint_b)
    } else {
        (fingerprint_b, fingerprint_a)
    };
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"localos-pairing-v1");
    hasher.update(first.as_bytes());
    hasher.update(second.as_bytes());
    let digest = hasher.finalize();
    let bytes = digest.as_bytes();
    let number = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
    format!("{:03} {:03}", number / 1000, number % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_symmetric_and_formatted() {
        let a = "aaaa".repeat(16);
        let b = "bbbb".repeat(16);
        let code = pairing_code(&a, &b);
        assert_eq!(code, pairing_code(&b, &a));
        assert_eq!(code.len(), 7);
        assert_eq!(code.as_bytes()[3], b' ');
    }

    #[test]
    fn different_peers_give_different_codes() {
        let a = "aaaa".repeat(16);
        let b = "bbbb".repeat(16);
        let c = "cccc".repeat(16);
        assert_ne!(pairing_code(&a, &b), pairing_code(&a, &c));
    }
}
