//! FN-UEGDI-025/026: fixed-width evidence identity encoding and decoding.
const HEX: &[u8; 16] = b"0123456789abcdef";

pub(super) fn encode(bytes: &[u8; 64]) -> String {
    let mut out = [0u8; 128];
    for (i, &byte) in bytes.iter().enumerate() {
        out[2 * i] = HEX[(byte >> 4) as usize];
        out[2 * i + 1] = HEX[(byte & 15) as usize];
    }
    // Every byte comes from the ASCII hexadecimal alphabet.
    String::from_utf8(out.to_vec()).expect("hex alphabet is valid UTF-8")
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

pub(super) fn decode(hex: &str) -> Result<[u8; 64], &'static str> {
    let input = hex.as_bytes();
    if input.len() != 128 {
        return Err("invalid identity length");
    }
    let mut out = [0u8; 64];
    for (i, pair) in input.chunks_exact(2).enumerate() {
        let hi = nibble(pair[0]).ok_or("invalid identity hex")?;
        let lo = nibble(pair[1]).ok_or("invalid identity hex")?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}
