//! Deterministic integer hashes, identical on every platform. They turn a seed
//! and a named purpose into independent random streams.

/// SplitMix64: one step of Vigna's generator used as a 64-bit mixer.
#[inline]
pub const fn mix64(x: u64) -> u64 {
    // Rust: overflow panics in debug builds; `wrapping_*` asks for modulo 2^64.
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// 64-bit FNV-1a over bytes. `const`, so purpose names hash at compile time.
pub const fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    // Rust: `for` loops aren't allowed in `const fn`, hence `while`.
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}

/// A purpose id from a name, e.g. `const LINKS: u64 = purpose("links");`.
pub const fn purpose(name: &str) -> u64 {
    fnv1a64(name.as_bytes())
}

/// A 64-bit key from a seed, a purpose and any number of integers.
pub fn key(seed: u64, purpose: u64, values: &[u64]) -> u64 {
    let start = mix64(seed ^ mix64(purpose));
    values.iter().fold(start, |h, &v| mix64(h ^ v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_values() {
        assert_eq!(mix64(0), 0xe220_a839_7b1d_cdaf);
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn keys_separate_seed_purpose_and_values() {
        let base = key(1, purpose("a"), &[0]);
        assert_ne!(base, key(2, purpose("a"), &[0]));
        assert_ne!(base, key(1, purpose("b"), &[0]));
        assert_ne!(base, key(1, purpose("a"), &[1]));
        assert_eq!(base, key(1, purpose("a"), &[0]));
    }
}
