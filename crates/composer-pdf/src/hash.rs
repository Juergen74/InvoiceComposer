//! Deterministic identifiers: the trailer `/ID` and font subset tags are
//! derived from content, never from a clock or a random source (guarantee G1,
//! `docs/ARCHITECTURE.md` §8.6). FNV-1a is used: these identify, they do not
//! protect.

/// 128-bit FNV-1a.
#[derive(Debug, Clone)]
pub(crate) struct Fnv128(u128);

impl Fnv128 {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

    pub(crate) const fn new() -> Self {
        Self(Self::OFFSET)
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> &mut Self {
        for &byte in bytes {
            self.0 ^= u128::from(byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
        self
    }

    pub(crate) fn digest(&self) -> [u8; 16] {
        self.0.to_be_bytes()
    }
}

/// A six-letter subset tag (`ABCDEF`) from a hash.
pub(crate) fn subset_tag(hash: [u8; 16]) -> String {
    let mut value = u128::from_be_bytes(hash);
    let mut tag = String::with_capacity(6);
    for _ in 0..6 {
        let letter = (value % 26) as u8;
        tag.push(char::from(b'A' + letter));
        value /= 26;
    }
    tag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv128_matches_the_reference_value() {
        // FNV-1a 128 of "a" (reference implementation).
        assert_eq!(
            Fnv128::new().write(b"a").digest(),
            0xd228_cb69_6f1a_8caf_7891_2b70_4e4a_8964_u128.to_be_bytes()
        );
        let tag = subset_tag(Fnv128::new().write(b"glyphs").digest());
        assert_eq!(tag.len(), 6);
        assert!(tag.bytes().all(|b| b.is_ascii_uppercase()));
    }
}
