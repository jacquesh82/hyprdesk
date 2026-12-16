// Portage de kitty/parse-graphics-command.h et de GraphicsCommand
// (kitty/graphics.h) — Copyright (C) 2017-2026 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Analyse d'une commande du protocole graphique (`APC G … ST`).

/// `N=1` : image éphémère, évincée la première.
pub const USAGE_HINT_TRANSIENT: u32 = 1;

/// Une commande. Plusieurs champs changent de sens selon l'action, comme
/// dans le protocole : les accesseurs portent le second nom.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GraphicsCommand {
    /// `a`, 0 si absente.
    pub action: u8,
    /// `d`.
    pub delete_action: u8,
    /// `t`.
    pub transmission_type: u8,
    /// `o`.
    pub compressed: u8,
    /// `e` : question sur une action.
    pub report_supported: u8,
    /// `f`.
    pub format: u32,
    /// `m`.
    pub more: u32,
    /// `i`.
    pub id: u32,
    /// `I`.
    pub image_number: u32,
    /// `p`.
    pub placement_id: u32,
    /// `q`.
    pub quiet: u32,
    /// `w`, `h`.
    pub width: u32,
    pub height: u32,
    /// `x`, `y`.
    pub x_offset: u32,
    pub y_offset: u32,
    /// `s`, `v`.
    pub data_width: u32,
    pub data_height: u32,
    /// `S`, `O`.
    pub data_sz: u32,
    pub data_offset: u32,
    /// `c`, `r`.
    pub num_cells: u32,
    pub num_lines: u32,
    /// `X`, `Y`.
    pub cell_x_offset: u32,
    pub cell_y_offset: u32,
    /// `z`.
    pub z_index: i32,
    /// `C`.
    pub cursor_movement: u32,
    /// `U`.
    pub unicode_placement: u32,
    /// `P`, `Q`, `H`, `V`.
    pub parent_id: u32,
    pub parent_placement_id: u32,
    pub offset_from_parent_x: i32,
    pub offset_from_parent_y: i32,
    /// `N`.
    pub usage_hints: u32,
}

impl GraphicsCommand {
    pub(super) fn gap(&self) -> i32 {
        self.z_index
    }
    pub(super) fn frame_number(&self) -> u32 {
        self.num_lines
    }
    pub(super) fn other_frame_number(&self) -> u32 {
        self.num_cells
    }
    pub(super) fn blend_mode(&self) -> u32 {
        self.cell_x_offset
    }
    pub(super) fn bgcolor(&self) -> u32 {
        self.cell_y_offset
    }
    pub(super) fn animation_state(&self) -> u32 {
        self.data_width
    }
    pub(super) fn loop_count(&self) -> u32 {
        self.data_height
    }
    pub(super) fn compose_mode(&self) -> u32 {
        self.cursor_movement
    }
    pub(super) fn transient(&self) -> bool {
        self.usage_hints & USAGE_HINT_TRANSIENT != 0
    }

    /// Analyse `buf`, `G` initial compris ; rend la commande et sa charge
    /// utile décodée. L'erreur est le texte du journal de kitty.
    pub fn parse(buf: &[u8]) -> Result<(Self, Vec<u8>), String> {
        let mut g = GraphicsCommand::default();
        let control_end = memchr::memchr(b';', buf).unwrap_or(buf.len());
        let control = buf.get(1..control_end).unwrap_or(&[]);
        let payload = buf.get(control_end + 1..).unwrap_or(&[]);
        let mut p = Control {
            buf: control,
            pos: 0,
        };
        while let Some(key) = p.next() {
            g.parse_value(key, &mut p)?;
            match p.next() {
                None | Some(b',') => {}
                Some(c) => {
                    return Err(malformed(&format!(
                        "expecting a , or semi-colon after a value, found: 0x{c:x}"
                    )));
                }
            }
        }
        Ok((g, base64_decode(payload)))
    }

    fn parse_value(&mut self, key: u8, p: &mut Control) -> Result<(), String> {
        if !b"adtofmiIpqwhxyvsSOcrXYzCUPQNHVe".contains(&key) {
            return Err(malformed(&format!("invalid key character: 0x{key:x}")));
        }
        match p.next() {
            Some(b'=') => {}
            None => return Err(malformed("no = after key")),
            Some(c) => {
                return Err(malformed(&format!(
                    "no = after key, found: 0x{c:x} instead"
                )));
            }
        }
        match key {
            b'a' => self.action = p.flag("action", b"Tacdfpqt")?,
            b'd' => self.delete_action = p.flag("delete_action", b"ACFINPQRXYZacfinpqrxyz")?,
            b't' => self.transmission_type = p.flag("transmission_type", b"dfst")?,
            b'o' => self.compressed = p.flag("compressed", b"z")?,
            b'e' => {
                let v = p.flag("report_supported", &[])?;
                if !v.is_ascii_alphabetic() {
                    return Err(unknown_flag("report_supported", v));
                }
                self.report_supported = v;
            }
            b'z' => self.z_index = p.int(key)?,
            b'H' => self.offset_from_parent_x = p.int(key)?,
            b'V' => self.offset_from_parent_y = p.int(key)?,
            _ => {
                let v = p.uint(key)?;
                *match key {
                    b'f' => &mut self.format,
                    b'm' => &mut self.more,
                    b'i' => &mut self.id,
                    b'I' => &mut self.image_number,
                    b'p' => &mut self.placement_id,
                    b'q' => &mut self.quiet,
                    b'w' => &mut self.width,
                    b'h' => &mut self.height,
                    b'x' => &mut self.x_offset,
                    b'y' => &mut self.y_offset,
                    b's' => &mut self.data_width,
                    b'v' => &mut self.data_height,
                    b'S' => &mut self.data_sz,
                    b'O' => &mut self.data_offset,
                    b'c' => &mut self.num_cells,
                    b'r' => &mut self.num_lines,
                    b'X' => &mut self.cell_x_offset,
                    b'Y' => &mut self.cell_y_offset,
                    b'C' => &mut self.cursor_movement,
                    b'U' => &mut self.unicode_placement,
                    b'P' => &mut self.parent_id,
                    b'Q' => &mut self.parent_placement_id,
                    _ => &mut self.usage_hints,
                } = v;
            }
        }
        Ok(())
    }
}

fn malformed(msg: &str) -> String {
    format!("Malformed GraphicsCommand control block, {msg}")
}

fn unknown_flag(name: &str, v: u8) -> String {
    malformed(&format!("unknown flag value for {name}: 0x{v:x}"))
}

/// Bloc de contrôle en cours de lecture.
struct Control<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl Control<'_> {
    fn next(&mut self) -> Option<u8> {
        let c = self.buf.get(self.pos).copied();
        self.pos += c.is_some() as usize;
        c
    }

    /// Une lettre parmi `allowed` (toutes si vide).
    fn flag(&mut self, name: &str, allowed: &[u8]) -> Result<u8, String> {
        let v = self
            .next()
            .ok_or_else(|| malformed("expecting a flag value"))?;
        if !allowed.is_empty() && !allowed.contains(&v) {
            return Err(unknown_flag(name, v));
        }
        Ok(v)
    }

    fn uint(&mut self, key: u8) -> Result<u32, String> {
        if self.pos >= self.buf.len() {
            return Err(malformed("expecting an integer value"));
        }
        let rest = &self.buf[self.pos..];
        let n = rest
            .iter()
            .take(10)
            .take_while(|c| c.is_ascii_digit())
            .count();
        if n == 0 {
            return Err(malformed(&format!(
                "expecting an integer value for key: {}",
                key as char
            )));
        }
        let v = rest[..n]
            .iter()
            .fold(0u64, |v, c| v * 10 + u64::from(c - b'0'));
        self.pos += n;
        u32::try_from(v).map_err(|_| malformed("number is too large"))
    }

    fn int(&mut self, key: u8) -> Result<i32, String> {
        let negative = self.buf.get(self.pos) == Some(&b'-');
        self.pos += negative as usize;
        let v = i64::from(self.uint(key)?);
        i32::try_from(if negative { -v } else { v }).map_err(|_| malformed("number is too large"))
    }
}

/// Décode du base64 (RFC 4648) comme `base64_decode8` de kitty : le
/// remplissage peut manquer, la lecture s'arrête au premier octet étranger
/// à l'alphabet.
pub(super) fn base64_decode(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() / 4 * 3 + 2);
    let (mut acc, mut bits) = (0u32, 0);
    for &c in src {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => break,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}
