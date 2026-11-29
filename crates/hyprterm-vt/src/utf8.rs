// Portage de kitty/charsets.c et kitty/simd-string.c (décodeur scalaire)
// Copyright (C) 2016-2023 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.
// Automate de Björn Höhrmann : https://bjoern.hoehrmann.de/utf-8/decoder/dfa/

//! Décodeur UTF-8 incrémental du flux du terminal.
//!
//! Un octet invalide donne U+FFFD ; une séquence coupée entre deux lectures
//! reprend à la lecture suivante ; ESC arrête le décodage (sentinelle de
//! l'analyseur), en rendant U+FFFD si une séquence était entamée.

/// État d'acceptation : un point de code complet vient d'être lu.
pub const ACCEPT: u32 = 0;
/// État de rejet : octet invalide à cet endroit.
pub const REJECT: u32 = 1;

const ESC: u8 = 0x1b;
const REPLACEMENT: u32 = 0xfffd;

#[rustfmt::skip]
static UTF8_DATA: [u8; 400] = [
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0, // 00..1f
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0, // 20..3f
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0, // 40..5f
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0, // 60..7f
    1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9, // 80..9f
    7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7, // a0..bf
    8,8,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2, // c0..df
    0xa,0x3,0x3,0x3,0x3,0x3,0x3,0x3,0x3,0x3,0x3,0x3,0x3,0x4,0x3,0x3, // e0..ef
    0xb,0x6,0x6,0x6,0x5,0x8,0x8,0x8,0x8,0x8,0x8,0x8,0x8,0x8,0x8,0x8, // f0..ff
    0x0,0x1,0x2,0x3,0x5,0x8,0x7,0x1,0x1,0x1,0x4,0x6,0x1,0x1,0x1,0x1, // s0..s0
    1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,0,1,1,1,1,1,0,1,0,1,1,1,1,1,1, // s1..s2
    1,2,1,1,1,1,1,2,1,2,1,1,1,1,1,1,1,1,1,1,1,1,1,2,1,1,1,1,1,1,1,1, // s3..s4
    1,2,1,1,1,1,1,1,1,2,1,1,1,1,1,1,1,1,1,1,1,1,1,3,1,3,1,1,1,1,1,1, // s5..s6
    1,3,1,1,1,1,1,3,1,3,1,1,1,1,1,1,1,3,1,1,1,1,1,1,1,1,1,1,1,1,1,1, // s7..s8
];

/// Fait avancer l'automate d'un octet ; rend le nouvel état
/// ([`ACCEPT`] : `codep` contient un point de code complet).
#[inline]
pub fn decode_utf8(state: &mut u32, codep: &mut u32, byte: u8) -> u32 {
    let kind = UTF8_DATA[byte as usize] as u32;
    *codep = if *state != ACCEPT {
        (byte as u32 & 0x3f) | (*codep << 6)
    } else {
        (0xff >> kind) & byte as u32
    };
    *state = UTF8_DATA[256 + (*state * 16 + kind) as usize] as u32;
    *state
}

/// Décode une chaîne complète ; les octets invalides sont sautés
/// (`decode_utf8_string` de kitty, sans caractère de remplacement).
pub fn decode_utf8_string(src: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(src.len());
    let (mut state, mut codep, mut prev) = (ACCEPT, 0u32, ACCEPT);
    let mut i = 0;
    while i < src.len() {
        match decode_utf8(&mut state, &mut codep, src[i]) {
            ACCEPT => out.push(codep),
            REJECT => {
                state = ACCEPT;
                if prev != ACCEPT && i > 0 {
                    // Relire l'octet : il peut ouvrir une séquence valide.
                    prev = state;
                    continue;
                }
            }
            _ => {}
        }
        prev = state;
        i += 1;
    }
    out
}

/// Décodeur incrémental : garde la séquence entamée d'un appel à l'autre.
#[derive(Debug, Clone, Default)]
pub struct Utf8Decoder {
    cur: u32,
    prev: u32,
    codep: u32,
}

impl Utf8Decoder {
    /// Aucune séquence entamée.
    pub fn is_accepting(&self) -> bool {
        self.cur == ACCEPT
    }

    /// Oublie la séquence entamée.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Décode `src` dans `out` (vidé d'abord) jusqu'au premier ESC compris.
    /// Rend (ESC trouvé, octets consommés).
    pub fn decode_to_esc(&mut self, src: &[u8], out: &mut Vec<u32>) -> (bool, usize) {
        out.clear();
        out.reserve(src.len());
        let mut consumed = 0;
        while consumed < src.len() {
            let ch = src[consumed];
            consumed += 1;
            if ch == ESC {
                if self.cur != ACCEPT {
                    out.push(REPLACEMENT);
                }
                self.reset();
                return (true, consumed);
            }
            match decode_utf8(&mut self.cur, &mut self.codep, ch) {
                ACCEPT => out.push(self.codep),
                REJECT => {
                    let prev_was_accept = self.prev == ACCEPT;
                    self.reset();
                    out.push(REPLACEMENT);
                    if !prev_was_accept && consumed > 0 {
                        // Relire l'octet hors de la séquence avortée.
                        consumed -= 1;
                        continue;
                    }
                }
                _ => {}
            }
            self.prev = self.cur;
        }
        (false, consumed)
    }
}

/// Encode un point de code (rend 0 octet au-delà de U+10FFFF), comme
/// `encode_utf8` de kitty : les demi-codets sont encodés tels quels.
pub fn encode_utf8(ch: u32, dest: &mut Vec<u8>) -> usize {
    if ch < 0x80 {
        dest.push(ch as u8);
        1
    } else if ch < 0x800 {
        dest.extend_from_slice(&[((ch >> 6) | 0xc0) as u8, ((ch & 0x3f) | 0x80) as u8]);
        2
    } else if ch < 0x10000 {
        dest.extend_from_slice(&[
            ((ch >> 12) | 0xe0) as u8,
            (((ch >> 6) & 0x3f) | 0x80) as u8,
            ((ch & 0x3f) | 0x80) as u8,
        ]);
        3
    } else if ch < 0x110000 {
        dest.extend_from_slice(&[
            ((ch >> 18) | 0xf0) as u8,
            (((ch >> 12) & 0x3f) | 0x80) as u8,
            (((ch >> 6) & 0x3f) | 0x80) as u8,
            ((ch & 0x3f) | 0x80) as u8,
        ]);
        4
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_parts(parts: &[&[u8]]) -> (bool, String, usize) {
        let mut d = Utf8Decoder::default();
        let mut out = Vec::new();
        let (mut found, mut text, mut total) = (false, String::new(), 0);
        for p in parts {
            let (f, n) = d.decode_to_esc(p, &mut out);
            found |= f;
            total += n;
            text.extend(out.iter().map(|&c| char::from_u32(c).unwrap()));
            if f {
                break;
            }
        }
        (found, text, total)
    }

    #[test]
    fn valid_and_split() {
        assert_eq!(
            decode_parts(&["2:α3:≤4:😸|".as_bytes()]),
            (false, "2:α3:≤4:😸|".into(), 16)
        );
        let cat = "😸".as_bytes();
        for cut in 1..cat.len() {
            let (a, b) = cat.split_at(cut);
            assert_eq!(decode_parts(&[b"abcd", a, b, b"1234"]).1, "abcd😸1234");
        }
    }

    #[test]
    fn esc_is_a_sentinel() {
        assert_eq!(decode_parts(&[b"abc\x1bdef"]), (true, "abc".into(), 4));
        // Séquence entamée avant ESC : remplacement.
        assert_eq!(
            decode_parts(&[b"z\xe2\x89", b"\x1bcd"]),
            (true, "z\u{fffd}".into(), 4)
        );
    }

    #[test]
    fn invalid_bytes() {
        assert_eq!(decode_parts(&[b"ab\x80cd"]).1, "ab\u{fffd}cd");
        assert_eq!(decode_parts(&[b"ab\xffcd"]).1, "ab\u{fffd}cd");
        // Séquence coupée par un octet ASCII : remplacement puis l'octet.
        assert_eq!(decode_parts(&[b"\xe2\x89a"]).1, "\u{fffd}a");
        assert_eq!(decode_parts(&[b"\xc3\xc3\xa9"]).1, "\u{fffd}é");
    }

    #[test]
    fn whole_string() {
        assert_eq!(
            decode_utf8_string("aé日😸".as_bytes()),
            "aé日😸".chars().map(|c| c as u32).collect::<Vec<_>>()
        );
        assert_eq!(decode_utf8_string(b"a\xffb"), vec!['a' as u32, 'b' as u32]);
    }

    #[test]
    fn encode() {
        for s in ["a", "é", "日", "😸"] {
            let mut out = Vec::new();
            encode_utf8(s.chars().next().unwrap() as u32, &mut out);
            assert_eq!(out, s.as_bytes());
        }
        assert_eq!(encode_utf8(0x110000, &mut Vec::new()), 0);
    }
}
