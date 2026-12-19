//! The original's six-bits-per-character bit strings: `docs/formats/mission.md`, "Saved damage".

const ALPHABET: &[u8; 64] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-+";

fn value(c: u8) -> u32 {
    ALPHABET.iter().position(|&a| a == c & 127).unwrap_or(0) as u32
}

/// `n` bits, six to a character, the lowest bit of each character first.
pub fn encode(bits: &[bool]) -> String {
    bits.chunks(6)
        .map(|c| {
            let v = c
                .iter()
                .enumerate()
                .fold(0, |v, (i, &b)| v | (b as usize) << i);
            ALPHABET[v] as char
        })
        .collect()
}

/// The first `n` bits of `s`; characters past the end of `s` read as 0.
pub fn decode(s: &str, n: usize) -> Vec<bool> {
    let s = s.as_bytes();
    (0..n)
        .map(|i| s.get(i / 6).is_some_and(|&c| value(c) >> (i % 6) & 1 != 0))
        .collect()
}

/// A number as its 32 bits, trailing `0` characters dropped (at least one character kept).
pub fn encode_int(v: u32) -> String {
    let bits: Vec<bool> = (0..32).map(|i| v >> i & 1 != 0).collect();
    let mut s = encode(&bits);
    while s.len() > 1 && s.ends_with('0') {
        s.pop();
    }
    s
}

/// The number of up to six characters.
pub fn decode_int(s: &str) -> u32 {
    s.bytes()
        .take(6)
        .enumerate()
        .fold(0u64, |v, (i, c)| v | (value(c) as u64) << (6 * i)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        assert_eq!(encode_int(0), "0");
        assert_eq!(encode_int(5), "5");
        assert_eq!(encode_int(64), "01");
        assert_eq!(encode_int(63), "+");
        for v in [0, 1, 37, 4095, 123_456, u32::MAX] {
            assert_eq!(decode_int(&encode_int(v)), v);
        }
        let bits = [true, false, false, true, true, false, true, true];
        assert_eq!(encode(&bits), "p3");
        assert_eq!(decode("p3", 8), bits);
        assert_eq!(decode("", 3), [false; 3]);
    }
}
