// Portage de kitty/vt-parser.c — Copyright (C) 2023 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.

//! Analyseur des séquences d'échappement du terminal.
//!
//! [`Parser::feed`] reçoit les octets du programme, dans l'ordre et coupés
//! n'importe où : une séquence entamée reprend à l'appel suivant. Chaque
//! commande reconnue devient un appel d'un [`Handler`] (l'écran), sous le nom
//! de la fonction correspondante de kitty (`screen_cursor_position` →
//! [`Handler::cursor_position`]).
//!
//! Le texte arrive par [`Handler::draw_text`], caractères de contrôle C0
//! compris (BEL, BS, HT, LF, VT, FF, CR, SO, SI) : c'est à l'écran de les
//! exécuter, comme dans kitty.
//!
//! Écarts voulus avec kitty : pas de fil de lecture ni de verrou (l'appelant
//! fournit les octets), pas de tampon borné à 1 Mio (une séquence ST trop
//! longue est toujours abandonnée au-delà de [`MAX_ESCAPE_CODE_LENGTH`]).

use crate::utf8::Utf8Decoder;
use std::sync::atomic::{AtomicBool, Ordering};

/// Taille du tampon de lecture de kitty, d'où découle la longueur maximale
/// d'une séquence.
pub const BUF_SZ: usize = 1024 * 1024;
/// Au-delà, une séquence OSC, DCS, APC, PM ou SOS est abandonnée (OSC 52
/// excepté : il est transmis par morceaux).
pub const MAX_ESCAPE_CODE_LENGTH: usize = BUF_SZ / 4;
/// Nombre maximal de paramètres d'une séquence CSI.
pub const MAX_CSI_PARAMS: usize = 256;
const MAX_CSI_DIGITS: u32 = 16;

const BEL: u8 = 0x07;
const BS: u8 = 0x08;
const HT: u8 = 0x09;
const LF: u8 = 0x0a;
const VT: u8 = 0x0b;
const FF: u8 = 0x0c;
const CR: u8 = 0x0d;
const SO: u8 = 0x0e;
const SI: u8 = 0x0f;
const ESC: u8 = 0x1b;

/// Numéros d'OSC propres à kitty.
pub mod osc {
    pub const TEXT_SIZE: i32 = 66;
    pub const DND: i32 = 72;
    pub const SMOOTH_SCROLL: i32 = 2254;
    pub const FILE_TRANSFER: i32 = 5113;
    pub const ACTIVATION_TOKEN: i32 = 5524;
}

/// Code SGR de la couleur des soulignés.
pub const DECORATION_FG_CODE: i32 = 58;

/// État de l'automate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VteState {
    Normal,
    Esc,
    Csi,
    Osc,
    Dcs,
    Apc,
    Pm,
    Sos,
}

impl VteState {
    /// Nom de l'état, comme kitty l'écrit dans ses messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "VTE_NORMAL",
            Self::Esc => "VTE_ESC",
            Self::Csi => "VTE_CSI",
            Self::Osc => "VTE_OSC",
            Self::Dcs => "VTE_DCS",
            Self::Apc => "VTE_APC",
            Self::Pm => "VTE_PM",
            Self::Sos => "VTE_SOS",
        }
    }
}

/// Rectangle d'une commande DECCARA (`CSI … $ r`), bornes telles que reçues.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Region {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
}

/// Ce que l'analyseur demande à l'écran. Toutes les méthodes ont une
/// implémentation vide : un écran n'implémente que ce qu'il sait faire.
///
/// Les noms suivent les fonctions de kitty (`screen_*`, sans le préfixe), les
/// paramètres sont ceux que kitty leur passe. Les charges utiles (OSC, DCS,
/// APC) sont des octets bruts : rien ne garantit qu'ils soient de l'UTF-8.
#[allow(unused_variables)]
pub trait Handler {
    /// Message d'erreur sur une séquence mal formée ou non prise en charge.
    fn report_error(&mut self, msg: &str) {}

    // Texte et ESC
    /// Texte à dessiner, caractères de contrôle C0 compris.
    fn draw_text(&mut self, chars: &[u32]) {}
    fn reset(&mut self) {}
    fn index(&mut self) {}
    /// ESC E : retour chariot puis saut de ligne.
    fn nel(&mut self) {}
    fn reverse_index(&mut self) {}
    fn set_tab_stop(&mut self) {}
    fn save_cursor(&mut self) {}
    fn restore_cursor(&mut self) {}
    fn normal_keypad_mode(&mut self) {}
    fn alternate_keypad_mode(&mut self) {}
    /// ESC # 8 (DECALN).
    fn align(&mut self) {}
    /// ESC ( x (`which` = 0) ou ESC ) x (`which` = 1).
    fn designate_charset(&mut self, which: u32, charset: u32) {}

    // OSC
    fn set_title(&mut self, title: &[u8]) {}
    fn set_icon(&mut self, icon: &[u8]) {}
    fn set_color_table_color(&mut self, code: i32, payload: &[u8]) {}
    /// OSC 7, ou OSC 9 ; 9 (ConEmu).
    fn process_cwd_notification(&mut self, code: i32, payload: &[u8]) {}
    /// OSC 8 ; `id` et `url` absents s'ils sont vides.
    fn set_active_hyperlink(&mut self, id: Option<&[u8]>, url: Option<&[u8]>) {}
    /// OSC 9, 99, 777, 1337.
    fn desktop_notify(&mut self, code: i32, payload: &[u8]) {}
    fn set_dynamic_color(&mut self, code: i32, payload: &[u8]) {}
    /// OSC 21 (couleurs de kitty).
    fn color_control(&mut self, code: i32, payload: &[u8]) {}
    /// OSC 52 et 5522 ; `code` vaut -52 pour un morceau d'un OSC 52 trop long.
    fn clipboard_control(&mut self, code: i32, payload: &[u8]) {}
    /// OSC 66 : protocole de taille de texte (cellules multiples).
    fn multicell_command(&mut self, payload: &[u8]) {}
    /// OSC 72 : glisser-déposer.
    fn dnd_command(&mut self, payload: &[u8]) {}
    /// OSC 133 : marques de l'intégration du shell.
    fn shell_prompt_marking(&mut self, payload: &[u8]) {}
    /// OSC 2254 : défilement doux.
    fn smooth_scroll_command(&mut self, payload: &[u8]) {}
    /// OSC 5113 : transfert de fichiers.
    fn file_transmission(&mut self, payload: &[u8]) {}
    /// OSC 30001.
    fn push_dynamic_colors(&mut self) {}
    /// OSC 30101.
    fn pop_dynamic_colors(&mut self) {}
    /// OSC 3008.
    fn osc_context(&mut self, payload: &[u8]) {}
    /// OSC 7501.
    fn program_status_report(&mut self, payload: &[u8]) {}
    /// OSC 5524.
    fn activation_token_request(&mut self, payload: &[u8]) {}

    // DCS
    /// DCS + q (XTGETTCAP) ou DCS $ q (DECRQSS).
    fn request_capabilities(&mut self, kind: u8, query: &[u8]) {}
    /// DCS = 1 s ; rend `false` si le mode était déjà actif.
    fn start_pending_mode(&mut self) -> bool {
        true
    }
    /// DCS = 2 s ; rend `false` si le mode n'était pas actif.
    fn stop_pending_mode(&mut self) -> bool {
        true
    }
    /// DCS @ kitty-… ; `name` est le nom de la fonction de kitty
    /// (`handle_remote_cmd`, `handle_remote_print`…).
    fn kitty_dcs(&mut self, name: &'static str, payload: &[u8]) {}

    // APC
    /// APC G : protocole graphique (charge utile entière, `G` compris).
    fn graphics_command(&mut self, payload: &[u8]) {}
    /// APC 2 : protocole des glyphes.
    fn glyph_command(&mut self, payload: &[u8]) {}

    // CSI
    fn insert_characters(&mut self, count: u32) {}
    fn repeat_character(&mut self, count: u32) {}
    /// CUU : `screen_cursor_up(count, false, -1)`.
    fn cursor_up2(&mut self, count: u32) {}
    fn cursor_down(&mut self, count: u32) {}
    fn cursor_forward(&mut self, count: u32) {}
    /// CUB : `screen_cursor_move(count, -1)`.
    fn cursor_back1(&mut self, count: u32) {}
    /// CNL.
    fn cursor_down1(&mut self, count: u32) {}
    /// CPL.
    fn cursor_up1(&mut self, count: u32) {}
    fn cursor_to_column(&mut self, column: u32) {}
    fn cursor_to_line(&mut self, line: u32) {}
    fn backtab(&mut self, count: u32) {}
    fn tabn(&mut self, count: u32) {}
    fn cursor_position(&mut self, line: u32, column: u32) {}
    fn erase_in_display(&mut self, how: u32, private: bool) {}
    fn erase_in_line(&mut self, how: u32, private: bool) {}
    fn insert_lines(&mut self, count: u32) {}
    fn delete_lines(&mut self, count: u32) {}
    fn delete_characters(&mut self, count: u32) {}
    fn erase_characters(&mut self, count: u32) {}
    /// CSI # P (XTPUSHCOLORS).
    fn push_colors(&mut self, index: u32) {}
    /// CSI # Q (XTPOPCOLORS).
    fn pop_colors(&mut self, index: u32) {}
    /// CSI # R (XTREPORTCOLORS).
    fn report_color_stack(&mut self) {}
    /// CSI ? 5 W.
    fn reset_tab_stops(&mut self) {}
    /// DA ; `start_modifier` est le marqueur privé (`>`, `=`…) ou 0.
    fn report_device_attributes(&mut self, mode: u32, start_modifier: u8) {}
    fn clear_tab_stop(&mut self, how: u32) {}
    /// SM ; `private` pour `CSI ? … h` (kitty décale alors le mode de 5 bits).
    fn set_mode(&mut self, mode: u32, private: bool) {}
    fn reset_mode(&mut self, mode: u32, private: bool) {}
    /// XTSAVE (`CSI ? … s`).
    fn save_mode(&mut self, mode: u32, private: bool) {}
    /// XTRESTORE (`CSI ? … r`).
    fn restore_mode(&mut self, mode: u32, private: bool) {}
    /// `CSI ? s` sans paramètre.
    fn save_modes(&mut self) {}
    /// `CSI ? r` sans paramètre.
    fn restore_modes(&mut self) {}
    fn report_device_status(&mut self, which: u32, private: bool) {}
    /// CSI 14/16/18 t.
    fn report_size(&mut self, which: u32, arg: u32) {}
    /// CSI 22/23 t.
    fn manipulate_title_stack(&mut self, op: u32, which: u32) {}
    /// CSI ? u.
    fn report_key_encoding_flags(&mut self) {}
    /// CSI = flags ; mode u.
    fn set_key_encoding_flags(&mut self, flags: u32, how: u32) {}
    /// CSI > flags u.
    fn push_key_encoding_flags(&mut self, flags: u32) {}
    /// CSI < n u.
    fn pop_key_encoding_flags(&mut self, count: u32) {}
    /// DECSTBM.
    fn set_margins(&mut self, top: u32, bottom: u32) {}
    /// SGR (`region` absente) ou DECCARA. `is_group` : paramètres d'un même
    /// groupe (séparés par `:` dans la séquence d'origine ou couleur étendue).
    fn select_graphic_rendition(&mut self, params: &[i32], is_group: bool, region: Option<Region>) {
    }
    /// DECSACE (`CSI … * x`).
    fn decsace(&mut self, how: u32) {}
    /// `CSI … SP k`.
    fn set_bidi_direction(&mut self, direction: u32, which: u32) {}
    /// DECSCUSR ; `secondary` est l'intermédiaire (espace).
    fn set_cursor(&mut self, shape: u32, secondary: u8) {}
    /// `CSI > … SP q` : curseurs multiples.
    fn multi_cursor(&mut self, kind: i32, params: &[i32]) {}
    /// XTVERSION (`CSI > q`).
    fn xtversion(&mut self, arg: u32) {}
    /// SU.
    fn scroll(&mut self, count: u32) {}
    /// `CSI + T`.
    fn reverse_scroll_and_fill_from_scrollback(&mut self, count: u32) {}
    /// SD.
    fn reverse_scroll(&mut self, count: u32) {}
    /// DECRQM (`CSI … $ p`).
    fn report_mode_status(&mut self, mode: u32, private: bool) {}
    /// DECSTR (`CSI ! p`).
    fn soft_reset(&mut self) {}
    /// XTMODKEYS (`CSI > … m`).
    fn modify_other_keys(&mut self, resource: u32, value: u32) {}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CsiState {
    Start,
    Body,
    PostSecondary,
}

/// Séquence CSI en cours d'analyse.
struct ParsedCsi {
    primary: u8,
    secondary: u8,
    trailer: u8,
    state: CsiState,
    num_params: usize,
    num_digits: u32,
    is_valid: bool,
    accumulator: u64,
    mult: i32,
    params: [i32; MAX_CSI_PARAMS],
    is_sub_param: [bool; MAX_CSI_PARAMS],
}

impl ParsedCsi {
    fn new() -> Self {
        Self {
            primary: 0,
            secondary: 0,
            trailer: 0,
            state: CsiState::Start,
            num_params: 0,
            num_digits: 0,
            is_valid: false,
            accumulator: 0,
            mult: 1,
            params: [0; MAX_CSI_PARAMS],
            is_sub_param: [false; MAX_CSI_PARAMS],
        }
    }

    fn reset(&mut self) {
        self.num_params = 0;
        self.primary = 0;
        self.secondary = 0;
        self.trailer = 0;
        self.state = CsiState::Start;
        self.num_digits = 0;
        self.is_valid = false;
        self.accumulator = 0;
        self.mult = 1;
        self.is_sub_param = [false; MAX_CSI_PARAMS];
    }

    fn add_digit(&mut self, ch: u8) {
        if self.num_digits >= MAX_CSI_DIGITS {
            return;
        }
        self.num_digits += 1;
        self.accumulator = self
            .accumulator
            .wrapping_mul(10)
            .wrapping_add((ch - b'0') as u64);
    }

    fn commit_param<H: Handler>(&mut self, h: &mut H) -> bool {
        if self.num_digits == 0 {
            return true;
        }
        if self.num_params >= MAX_CSI_PARAMS {
            h.report_error("CSI escape code has too many parameters, ignoring it");
            return false;
        }
        // Troncature en entier C, comme kitty.
        self.params[self.num_params] =
            (self.mult as i64).wrapping_mul(self.accumulator as i64) as i32;
        self.num_params += 1;
        self.num_digits = 0;
        self.mult = 1;
        self.accumulator = 0;
        true
    }
}

/// Analyseur d'un terminal (un par écran).
pub struct Parser {
    buf: Vec<u8>,
    /// Début de la séquence en cours (octets non encore traités).
    consumed: usize,
    /// Prochain octet à lire.
    pos: usize,
    state: VteState,
    csi: Box<ParsedCsi>,
    utf8: Utf8Decoder,
    chars: Vec<u32>,
    csi_parse_simple: bool,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            consumed: 0,
            pos: 0,
            state: VteState::Normal,
            csi: Box::new(ParsedCsi::new()),
            utf8: Utf8Decoder::default(),
            chars: Vec::new(),
            csi_parse_simple: true,
        }
    }

    /// État courant de l'automate.
    pub fn state(&self) -> VteState {
        self.state
    }

    /// Revient à l'état initial et oublie la séquence entamée.
    pub fn reset(&mut self) {
        self.state = VteState::Normal;
        self.csi.reset();
        self.utf8.reset();
        self.buf.clear();
        self.consumed = 0;
        self.pos = 0;
    }

    /// Octets reçus mais pas encore traités (séquence entamée).
    pub fn pending(&self) -> usize {
        self.buf.len() - self.consumed
    }

    /// Coupe le chemin rapide des séquences CSI simples (essais : les deux
    /// chemins doivent donner le même résultat).
    #[doc(hidden)]
    pub fn set_csi_parse_simple(&mut self, enabled: bool) {
        self.csi_parse_simple = enabled;
    }

    /// Traite les octets reçus du programme.
    pub fn feed<H: Handler>(&mut self, data: &[u8], h: &mut H) {
        if data.is_empty() {
            return;
        }
        self.buf.extend_from_slice(data);
        while self.pos < self.buf.len() {
            self.consume_input(h);
        }
        // Ne garder que la séquence entamée.
        if self.consumed > 0 {
            self.buf.drain(..self.consumed);
            self.pos -= self.consumed;
            self.consumed = 0;
        }
    }

    fn consume_input<H: Handler>(&mut self, h: &mut H) {
        match self.state {
            VteState::Normal => {
                if self.buf[self.pos] == ESC && self.utf8.is_accepting() {
                    // Séquences à la suite : pas de décodage pour rien.
                    self.utf8.reset();
                    self.pos += 1;
                    self.state = VteState::Esc;
                } else {
                    self.consume_normal(h);
                }
                self.consumed = self.pos;
            }
            VteState::Esc => {
                if self.consume_esc(h) {
                    self.consumed = self.pos;
                }
                // Lire la séquence CSI tout de suite plutôt qu'au tour suivant.
                if self.state == VteState::Csi && self.pos < self.buf.len() {
                    self.consume_csi_state(h);
                }
            }
            VteState::Csi => self.consume_csi_state(h),
            VteState::Osc | VteState::Apc | VteState::Pm | VteState::Dcs | VteState::Sos => {
                if self.accumulate_st_terminated(h) {
                    self.consumed = self.pos;
                    self.state = VteState::Normal;
                }
            }
        }
    }

    fn consume_normal<H: Handler>(&mut self, h: &mut H) {
        loop {
            let (found, n) = self
                .utf8
                .decode_to_esc(&self.buf[self.pos..], &mut self.chars);
            self.pos += n;
            if !self.chars.is_empty() {
                h.draw_text(&self.chars);
            }
            if found {
                self.state = VteState::Esc;
                break;
            }
            if self.pos >= self.buf.len() {
                break;
            }
        }
    }

    fn consume_esc<H: Handler>(&mut self, h: &mut H) -> bool {
        let ch = self.buf[self.pos];
        self.pos += 1;
        let is_first_char = self.pos - self.consumed == 1;
        if is_first_char {
            match ch {
                b'P' => self.state = VteState::Dcs,
                b']' => self.state = VteState::Osc,
                b'[' => {
                    self.state = VteState::Csi;
                    self.csi.reset();
                }
                b'_' => self.state = VteState::Apc,
                b'X' => self.state = VteState::Sos,
                b'^' => self.state = VteState::Pm,
                b'%' | b'(' | b')' | b'*' | b'+' | b'-' | b'.' | b'/' | b' ' | b'#' => {
                    return false;
                }
                _ => {
                    match ch {
                        b'c' => h.reset(),
                        b'D' => h.index(),
                        b'E' => h.nel(),
                        b'M' => h.reverse_index(),
                        b'H' => h.set_tab_stop(),
                        b'7' => h.save_cursor(),
                        b'8' => h.restore_cursor(),
                        b'>' => h.normal_keypad_mode(),
                        b'=' => h.alternate_keypad_mode(),
                        _ => h.report_error(&format!("Unknown char after ESC: 0x{ch:x}")),
                    }
                    self.state = VteState::Normal;
                }
            }
            return true;
        }
        let prev = self.buf[self.pos - 2];
        self.state = VteState::Normal;
        match prev {
            b'%' => match ch {
                b'@' => h.report_error("Ignoring attempt to switch to non-utf8 encoding"),
                b'G' => h.report_error(
                    "Ignoring attempt to switch to utf8 encoding as we are always utf-8",
                ),
                _ => h.report_error(&format!("Unhandled Esc % code: 0x{ch:x}")),
            },
            b'#' => {
                if ch == b'8' {
                    h.align();
                } else {
                    h.report_error(&format!("Unhandled Esc # code: 0x{ch:x}"));
                }
            }
            b'(' | b')' => match ch {
                b'A' | b'B' | b'0' | b'U' | b'V' => {
                    h.designate_charset((prev - b'(') as u32, ch as u32)
                }
                _ => h.report_error(&format!("Unknown charset: 0x{ch:x}")),
            },
            b' ' => match ch {
                b'F' | b'G' => h.report_error(
                    "Ignoring attempt to turn on/off C1 controls as we only support C0 controls",
                ),
                _ => h.report_error(&format!("Unhandled ESC SP escape code: 0x{ch:x}")),
            },
            _ => h.report_error(&format!(
                "Unhandled charset related escape code: 0x{prev:x} 0x{ch:x}"
            )),
        }
        true
    }

    /// Cherche BEL ou ESC \ à partir de `pos` ; rend la fin de la charge utile.
    fn find_st_terminator(&mut self) -> Option<usize> {
        let rest = &self.buf[self.pos..];
        let Some(off) = memchr::memchr2(BEL, b'\\', rest) else {
            self.pos = self.buf.len();
            return None;
        };
        let q = self.pos + off;
        if self.buf[q] == BEL {
            self.pos = q + 1;
            return Some(q);
        }
        if q > 0 && self.buf[q - 1] == ESC {
            self.pos = q + 1;
            return Some(q - 1);
        }
        self.pos = q + 1;
        None
    }

    fn accumulate_st_terminated<H: Handler>(&mut self, h: &mut H) -> bool {
        loop {
            if let Some(end) = self.find_st_terminator() {
                // Séquence complète : on l'accepte même au-delà de la limite.
                self.dispatch_st(self.consumed, end, false, h);
                return true;
            }
            let len = self.pos - self.consumed;
            if len <= MAX_ESCAPE_CODE_LENGTH {
                return false;
            }
            if self.state == VteState::Osc && self.buf[self.consumed..].starts_with(b"52;") {
                // OSC 52 trop long : envoyer ce qu'on a, puis continuer la
                // séquence comme un nouvel OSC 52 (`52;;…`).
                self.pos -= 1;
                self.dispatch_st(self.consumed, self.pos, true, h);
                self.pos -= 4;
                self.consumed = self.pos;
                self.buf[self.pos..self.pos + 4].copy_from_slice(b"52;;");
                self.pos += 4;
                continue;
            }
            h.report_error(&format!(
                "{} escape code too long ({len} bytes), ignoring it",
                self.state.name()
            ));
            return true;
        }
    }

    fn dispatch_st<H: Handler>(&self, start: usize, end: usize, extended: bool, h: &mut H) {
        let payload = &self.buf[start..end];
        match self.state {
            VteState::Osc => dispatch_osc(payload, extended, h),
            VteState::Dcs => dispatch_dcs(payload, h),
            VteState::Apc => dispatch_apc(payload, h),
            VteState::Pm => {
                if payload.len() >= 2 {
                    h.report_error(&format!("Unrecognized PM code: 0x{:x}", payload[0]));
                }
            }
            VteState::Sos => {
                if payload.len() >= 2 {
                    h.report_error(&format!("Unrecognized SOS code: 0x{:x}", payload[0]));
                }
            }
            VteState::Normal | VteState::Esc | VteState::Csi => {}
        }
    }

    fn consume_csi_state<H: Handler>(&mut self, h: &mut H) {
        let done = if self.csi.state == CsiState::Start
            && self.csi_parse_simple
            && csi_parse_simple(&mut self.csi, &self.buf, &mut self.pos)
        {
            true
        } else {
            let start = self.consumed;
            csi_parse_loop(&mut self.csi, &self.buf, &mut self.pos, start, h)
        };
        if done {
            self.consumed = self.pos;
            if self.csi.is_valid {
                dispatch_csi(&mut self.csi, h);
            }
            self.state = VteState::Normal;
        }
    }
}

// OSC {{{

fn unknown_escape_code<H: Handler>(name: &str, payload: &[u8], h: &mut H) {
    let end = payload
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(payload.len());
    let payload = &payload[..end];
    let shown = String::from_utf8_lossy(&payload[..payload.len().min(64)]);
    let more = if payload.len() < 64 { "" } else { "..." };
    h.report_error(&format!("Unknown {name} escape code: {shown}{more}"));
}

/// Identifiant et adresse d'un lien OSC 8.
type Hyperlink<'a> = (Option<&'a [u8]>, Option<&'a [u8]>);

/// OSC 8 : `params;url`, `params` en `clé=valeur` séparés par `:`.
fn parse_osc_8(buf: &[u8]) -> Option<Hyperlink<'_>> {
    let boundary = buf.iter().position(|&b| b == b';')?;
    let rest = &buf[boundary + 1..];
    let url = (!rest.is_empty()).then_some(rest);
    let id = buf[..boundary]
        .split(|&b| b == b':')
        .find(|t| t.len() > 3 && t.starts_with(b"id="))
        .map(|t| &t[3..]);
    Some((id, url))
}

static REPORTED_OSC_6: AtomicBool = AtomicBool::new(false);

fn dispatch_osc<H: Handler>(buf: &[u8], extended: bool, h: &mut H) {
    let limit = buf.len();
    let mut code: i32 = 0;
    let mut i = 0;
    while i < limit.min(5) {
        let num = buf[i].wrapping_sub(b'0');
        if num > 9 {
            break;
        }
        code = code * 10 + num as i32;
        i += 1;
    }
    if i < limit && buf[i] == b';' {
        i += 1;
    }
    let p = &buf[i..];
    let err = |h: &mut H, msg: &str| h.report_error(msg);
    match code {
        0 => {
            h.set_title(p);
            h.set_icon(p);
        }
        1 => h.set_icon(p),
        2 => h.set_title(p),
        5 | 105 => err(
            h,
            "Ignoring OSC 5/105, used by XTerm to change special colors used for rendering bold/italic/underline",
        ),
        6 | 106 => {
            // Une seule fois : le kitten benchmark s'en sert en boucle.
            if !REPORTED_OSC_6.swap(true, Ordering::Relaxed) {
                err(
                    h,
                    "Ignoring OSC 6/106, used by XTerm to enable/disable special colors used for rendering bold/italic/underline",
                );
            }
        }
        4 | 104 => h.set_color_table_color(code, p),
        7 => h.process_cwd_notification(code, p),
        8 => match parse_osc_8(p) {
            Some((id, url)) => h.set_active_hyperlink(id, url),
            None => err(h, "Ignoring malformed OSC 8 code"),
        },
        9 if p.len() >= 2 && p[0] == b'9' && p[1] == b';' => {
            h.process_cwd_notification(code, &p[2..])
        }
        9 | 99 | 777 | 1337 => h.desktop_notify(code, p),
        13..=16 | 18 => err(
            h,
            "Ignoring OSC 13,14,15,16 and 18 used for pointer and Textronic colors by XTerm",
        ),
        10 | 11 | 12 | 17 | 19 | 22 | 110 | 111 | 112 | 117 | 119 => h.set_dynamic_color(code, p),
        21 => h.color_control(code, p),
        52 | 5522 => h.clipboard_control(if extended && code == 52 { -52 } else { code }, p),
        46 => err(h, "Ignoring OSC 46 used for file logging in XTerm"),
        50 => err(h, "Ignoring OSC 50 used for font changing in XTerm"),
        51 => err(h, "Ignoring OSC 51 used by emacs shell"),
        60 | 61 => err(h, "Ignoring OSC 60/61 used for query control in XTerm"),
        osc::TEXT_SIZE => h.multicell_command(p),
        osc::DND => h.dnd_command(p),
        133 => {
            if !p.is_empty() {
                h.shell_prompt_marking(p);
            }
        }
        osc::SMOOTH_SCROLL => h.smooth_scroll_command(p),
        osc::FILE_TRANSFER => h.file_transmission(p),
        30001 => h.push_dynamic_colors(),
        30101 => h.pop_dynamic_colors(),
        440 => err(h, "Ignoring OSC 440 used for audio by mintty"),
        633 => err(
            h,
            "Ignoring OSC 633, use by Windows Terminal for VSCode actions",
        ),
        666 => err(
            h,
            "Ignoring OSC 666, typically used by VTE terminals for shell integration",
        ),
        697 => err(
            h,
            "Ignoring OSC 697, typically used by Fig for shell integration",
        ),
        701 => err(h, "Ignoring OSC 701, used by mintty for locale"),
        3008 => h.osc_context(p),
        7501 => h.program_status_report(p),
        osc::ACTIVATION_TOKEN => h.activation_token_request(p),
        7704 => err(h, "Ignoring OSC 7704, used by mintty for ANSI colors"),
        7750 => err(h, "Ignoring OSC 7750, used by mintty for Emoji style"),
        7770 => err(h, "Ignoring OSC 7770, used by mintty for font size"),
        7721 => err(h, "Ignoring OSC 7721, used by mintty for copy window title"),
        7771 => err(h, "Ignoring OSC 7771, used by mintty for glyph coverage"),
        7777 => err(h, "Ignoring OSC 7777, used by mintty for window size"),
        77119 => err(h, "Ignoring OSC 77119, used by mintty for wide chars"),
        9001 => err(h, "Ignoring OSC 9001, used by windows terminal"),
        _ => unknown_escape_code("OSC", buf, h),
    }
}

// }}}

// DCS, APC {{{

const KITTY_DCS: [(&[u8], &str, usize); 11] = [
    (b"cmd{", "handle_remote_cmd", 1),
    (b"overlay-ready|", "handle_overlay_ready", 0),
    (b"kitten-result|", "handle_kitten_result", 0),
    (b"print|", "handle_remote_print", 0),
    (b"echo|", "handle_remote_echo", 0),
    (b"ssh|", "handle_remote_ssh", 0),
    (b"ask|", "handle_remote_askpass", 0),
    (b"clone|", "handle_remote_clone", 0),
    (b"edit|", "handle_remote_edit", 0),
    (b"color-scheme|", "handle_remote_color_scheme", 0),
    (
        b"restore-cursor-appearance|",
        "handle_restore_cursor_appearance",
        0,
    ),
];

fn parse_kitty_dcs<H: Handler>(buf: &[u8], h: &mut H) -> bool {
    let Some(rest) = buf.strip_prefix(b"kitty-") else {
        return false;
    };
    for (prefix, name, keep) in KITTY_DCS {
        if rest.starts_with(prefix) {
            h.kitty_dcs(name, &rest[prefix.len() - keep..]);
            return true;
        }
    }
    false
}

fn dispatch_dcs<H: Handler>(buf: &[u8], h: &mut H) {
    if buf.len() < 2 {
        return;
    }
    match buf[0] {
        b'+' | b'$' => {
            if buf[1] == b'q' {
                h.request_capabilities(buf[0], &buf[2..]);
            } else {
                unknown_escape_code("DCS", buf, h);
            }
        }
        b'=' => {
            if buf.len() > 2 && (buf[1] == b'1' || buf[1] == b'2') && buf[2] == b's' {
                if buf[1] == b'1' {
                    if !h.start_pending_mode() {
                        h.report_error(
                            "Pending mode start requested while already in pending mode. This is most likely an application error.",
                        );
                    }
                } else if !h.stop_pending_mode() {
                    h.report_error(
                        "Pending mode stop command issued while not in pending mode, this can be either a bug in the terminal application or caused by a timeout with no data received for too long or by too much data in pending mode",
                    );
                }
            } else {
                unknown_escape_code("DCS", buf, h);
            }
        }
        b'@' => {
            if !parse_kitty_dcs(&buf[1..], h) {
                unknown_escape_code("DCS", buf, h);
            }
        }
        _ => unknown_escape_code("DCS", buf, h),
    }
}

fn dispatch_apc<H: Handler>(buf: &[u8], h: &mut H) {
    if buf.len() < 2 {
        return;
    }
    match buf[0] {
        b'G' => h.graphics_command(buf),
        b'2' => h.glyph_command(buf),
        c => h.report_error(&format!("Unrecognized APC code: 0x{c:x}")),
    }
}

// }}}

// CSI {{{

fn is_csi_secondary(ch: u8) -> bool {
    (b' '..=b'/').contains(&ch)
}

fn is_csi_trailer(ch: u8) -> bool {
    matches!(ch, b'@' | b'a'..=b'z' | b'A'..=b'Z' | b'`' | b'{' | b'|' | b'}' | b'~')
}

fn is_normal_mode_embedding(ch: u8) -> bool {
    matches!(ch, BEL | BS | HT | LF | VT | FF | CR | SO | SI)
}

/// Lettre d'une séquence pour les messages (`0x..` hors ASCII imprimable).
fn csi_letter(code: u8) -> String {
    if (33..=126).contains(&code) {
        (code as char).to_string()
    } else {
        format!("0x{code:x}")
    }
}

/// Un caractère comme `%c` en C (0 compris).
fn c(ch: u8) -> char {
    ch as char
}

fn invalid_csi_char<H: Handler>(ch: u8, h: &mut H) {
    h.report_error(&format!(
        "Invalid character in CSI: {} (0x{ch:x}), ignoring the sequence",
        csi_letter(ch)
    ));
}

/// Analyse octet par octet ; rend `true` quand la séquence est finie
/// (valide ou abandonnée).
fn csi_parse_loop<H: Handler>(
    csi: &mut ParsedCsi,
    buf: &[u8],
    pos: &mut usize,
    start: usize,
    h: &mut H,
) -> bool {
    let sz = buf.len();
    while *pos < sz {
        let ch = buf[*pos];
        *pos += 1;
        match csi.state {
            CsiState::Start => {
                if is_normal_mode_embedding(ch) {
                    h.draw_text(&[ch as u32]);
                } else if ch == b';' {
                    csi.params[csi.num_params] = 0;
                    csi.num_params += 1;
                    csi.state = CsiState::Body;
                } else if ch.is_ascii_digit() {
                    csi.add_digit(ch);
                    consume_digit_run(csi, buf, pos);
                    csi.state = CsiState::Body;
                } else if matches!(ch, b'?' | b'>' | b'<' | b'=') {
                    csi.state = CsiState::Body;
                    csi.primary = ch;
                } else if is_csi_secondary(ch) {
                    if ch == b'-' {
                        csi.mult = -1;
                        csi.num_digits += 1;
                        csi.state = CsiState::Body;
                    } else {
                        csi.secondary = ch;
                        csi.state = CsiState::PostSecondary;
                    }
                } else if is_csi_trailer(ch) {
                    csi.is_valid = true;
                    csi.trailer = ch;
                    return true;
                } else {
                    invalid_csi_char(ch, h);
                    return true;
                }
            }
            CsiState::PostSecondary => {
                if is_normal_mode_embedding(ch) {
                    h.draw_text(&[ch as u32]);
                } else if is_csi_trailer(ch) {
                    csi.is_valid = true;
                    csi.trailer = ch;
                } else {
                    invalid_csi_char(ch, h);
                }
                return true;
            }
            CsiState::Body => {
                if is_normal_mode_embedding(ch) {
                    h.draw_text(&[ch as u32]);
                } else if is_csi_secondary(ch) {
                    if ch == b'-' && csi.num_digits == 0 {
                        csi.mult = -1;
                        csi.num_digits = 1;
                    } else {
                        if !csi.commit_param(h) {
                            return true;
                        }
                        csi.secondary = ch;
                        csi.state = CsiState::PostSecondary;
                    }
                } else if is_csi_trailer(ch) {
                    if csi.num_digits == 1 && csi.secondary == 0 && csi.mult == -1 {
                        csi.num_digits = 0;
                        csi.secondary = b'-';
                    }
                    if !csi.commit_param(h) {
                        return true;
                    }
                    csi.is_valid = true;
                    csi.trailer = ch;
                    return true;
                } else if ch == b':' {
                    if !csi.commit_param(h) {
                        return true;
                    }
                    if csi.num_params < MAX_CSI_PARAMS {
                        csi.is_sub_param[csi.num_params] = true;
                    }
                } else if ch == b';' {
                    if csi.num_digits == 0 {
                        // Vide vaut zéro.
                        csi.num_digits += 1;
                    }
                    if !csi.commit_param(h) {
                        return true;
                    }
                    if csi.num_params < MAX_CSI_PARAMS {
                        csi.is_sub_param[csi.num_params] = false;
                    }
                } else if ch.is_ascii_digit() {
                    csi.add_digit(ch);
                    consume_digit_run(csi, buf, pos);
                } else {
                    invalid_csi_char(ch, h);
                    return true;
                }
            }
        }
    }
    if *pos - start > MAX_ESCAPE_CODE_LENGTH {
        h.report_error("CSI escape too long ignoring and truncating");
        return true;
    }
    false
}

fn consume_digit_run(csi: &mut ParsedCsi, buf: &[u8], pos: &mut usize) {
    while *pos < buf.len() && buf[*pos].is_ascii_digit() {
        csi.add_digit(buf[*pos]);
        *pos += 1;
    }
}

/// Chemin rapide de la forme courante : marqueur privé facultatif, nombres
/// non vides séparés par `;` ou `:`, lettre finale, le tout déjà reçu. Ne
/// touche à `pos` et ne rend `true` que si toute la séquence a cette forme ;
/// sinon l'analyse octet par octet reprend du début. Seulement à l'état
/// `Start`.
fn csi_parse_simple(csi: &mut ParsedCsi, buf: &[u8], pos: &mut usize) -> bool {
    let sz = buf.len();
    let mut p = *pos;
    if p >= sz {
        return false;
    }
    let mut primary = 0;
    if matches!(buf[p], b'?' | b'>' | b'<' | b'=') {
        primary = buf[p];
        p += 1;
    }
    let mut num_params = 0;
    loop {
        if p >= sz {
            return false;
        }
        let mut ch = buf[p];
        if ch.is_ascii_digit() {
            let mut accumulator: u64 = 0;
            let digits_start = p;
            loop {
                accumulator = accumulator
                    .wrapping_mul(10)
                    .wrapping_add((ch - b'0') as u64);
                p += 1;
                if p >= sz {
                    return false;
                }
                ch = buf[p];
                if !ch.is_ascii_digit() {
                    break;
                }
            }
            if p - digits_start > MAX_CSI_DIGITS as usize || num_params >= MAX_CSI_PARAMS {
                return false;
            }
            csi.params[num_params] = accumulator as i64 as i32;
            num_params += 1;
            if ch == b';' || ch == b':' {
                // Un paramètre vide n'a pas cette forme : vu au tour suivant.
                if num_params >= MAX_CSI_PARAMS {
                    return false;
                }
                csi.is_sub_param[num_params] = ch == b':';
                p += 1;
                if p >= sz || !buf[p].is_ascii_digit() {
                    return false;
                }
                continue;
            }
        } else if num_params > 0 {
            return false;
        }
        if !is_csi_trailer(ch) {
            return false;
        }
        csi.primary = primary;
        csi.num_params = num_params;
        csi.trailer = ch;
        csi.is_valid = true;
        if primary != 0 || num_params > 0 {
            csi.state = CsiState::Body;
        }
        *pos = p + 1;
        return true;
    }
}

fn parse_region(csi: &ParsedCsi) -> (Region, usize) {
    let p = &csi.params;
    let mut r = Region::default();
    let n = csi.num_params.min(4);
    if n >= 1 {
        r.top = p[0] as u32;
    }
    if n >= 2 {
        r.left = p[1] as u32;
    }
    if n >= 3 {
        r.bottom = p[2] as u32;
    }
    if n >= 4 {
        r.right = p[3] as u32;
    }
    (r, n)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SgrState {
    Normal,
    SubParams,
    Color,
    Color1,
    Color3,
}

/// Découpe une séquence SGR (ou DECCARA) en groupes : une couleur étendue
/// ou des sous-paramètres forment un groupe à eux seuls.
// `send_sgr!` remet l'état à zéro même quand l'appelant le réécrit aussitôt.
#[allow(unused_assignments)]
fn parse_sgr_csi<H: Handler>(csi: &mut ParsedCsi, h: &mut H) -> bool {
    let mut pos = 0;
    let mut region = None;
    if csi.trailer == b'r' {
        if csi.num_params == 0 {
            while csi.num_params < 5 {
                csi.params[csi.num_params] = 0;
                csi.num_params += 1;
            }
        }
        let (r, n) = parse_region(csi);
        region = Some(r);
        pos = n;
    } else if csi.num_params == 0 {
        csi.params[0] = 0;
        csi.num_params = 1;
    }
    let mut state = SgrState::Normal;
    let mut first_param = pos;
    let mut num_params = 0;
    macro_rules! send_sgr {
        () => {
            if num_params > 0 {
                h.select_graphic_rendition(
                    &csi.params[first_param..first_param + num_params],
                    state != SgrState::Normal,
                    region,
                );
                state = SgrState::Normal;
                first_param += num_params;
                num_params = 0;
            }
        };
    }
    while pos < csi.num_params {
        match state {
            SgrState::Normal => {
                if csi.is_sub_param[pos] {
                    if num_params == 0 || pos == 0 {
                        h.report_error("SGR escape code has an unexpected sub-parameter ignoring the full code");
                        return false;
                    }
                    num_params -= 1;
                    send_sgr!();
                    state = SgrState::SubParams;
                    first_param = pos - 1;
                    num_params = 1;
                }
                match csi.params[pos] {
                    38 | 48 | DECORATION_FG_CODE => {
                        send_sgr!();
                        state = SgrState::Color;
                        first_param = pos;
                        num_params = 1;
                    }
                    _ => num_params += 1,
                }
            }
            SgrState::SubParams => {
                if csi.is_sub_param[pos] {
                    num_params += 1;
                } else {
                    send_sgr!();
                    // Relire ce paramètre hors du groupe.
                    continue;
                }
            }
            SgrState::Color => match csi.params[pos] {
                2 => {
                    state = if csi.is_sub_param[pos] {
                        SgrState::SubParams
                    } else {
                        SgrState::Color3
                    };
                    num_params += 1;
                }
                5 => {
                    state = if csi.is_sub_param[pos] {
                        SgrState::SubParams
                    } else {
                        SgrState::Color1
                    };
                    num_params += 1;
                }
                other => {
                    h.report_error(&format!(
                        "SGR escape code has unknown color type: {other} ignoring the full code"
                    ));
                    return false;
                }
            },
            SgrState::Color1 => {
                num_params += 1;
                send_sgr!();
            }
            SgrState::Color3 => {
                num_params += 1;
                if num_params >= 5 {
                    send_sgr!();
                }
            }
        }
        pos += 1;
    }
    send_sgr!();
    true
}

/// Analyse les paramètres d'une SGR (sans `CSI` ni `m`) ou d'une DECCARA
/// (sans `$ r`), comme `parse_sgr` de kitty (réponses DECRQSS, `@set`…).
pub fn parse_sgr<H: Handler>(params: &[u8], is_deccara: bool, h: &mut H) -> bool {
    let mut buf = params.to_vec();
    buf.extend_from_slice(if is_deccara { b"$r" } else { b"m" });
    let mut csi = ParsedCsi::new();
    let mut pos = 0;
    if !csi_parse_loop(&mut csi, &buf, &mut pos, 0, h) {
        return false;
    }
    parse_sgr_csi(&mut csi, h)
}

fn parse_multi_cursors<H: Handler>(csi: &ParsedCsi, h: &mut H) {
    let n = csi.num_params;
    let p = &csi.params;
    match n {
        0 => h.multi_cursor(0, &[]),
        1 => h.multi_cursor(p[0], &[]),
        _ => {
            let mut first = 1;
            for pos in 1..n {
                if pos > first && !csi.is_sub_param[pos] {
                    h.multi_cursor(p[0], &p[first..pos]);
                    first = pos;
                }
            }
            if n > first {
                h.multi_cursor(p[0], &p[first..n]);
            }
        }
    }
}

fn handle_mode<H: Handler>(csi: &ParsedCsi, h: &mut H) {
    let private = csi.primary == b'?';
    for &p in &csi.params[..csi.num_params] {
        if p < 0 {
            continue;
        }
        let p = p as u32;
        match csi.trailer {
            b'h' => h.set_mode(p, private),
            b'l' => h.reset_mode(p, private),
            b's' => h.save_mode(p, private),
            b'r' => h.restore_mode(p, private),
            _ => {}
        }
    }
}

fn repr_csi_params(params: &[i32]) -> String {
    params
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn dispatch_csi<H: Handler>(csi: &mut ParsedCsi, h: &mut H) {
    let code = csi.trailer;
    let sm = csi.primary;
    let em = csi.secondary;
    let mut np = csi.num_params;
    let params = csi.params;

    macro_rules! err {
        ($($arg:tt)*) => {{
            h.report_error(&format!($($arg)*));
            return;
        }};
    }
    macro_rules! non_negative {
        ($x:expr) => {
            if $x < 0 {
                err!(
                    "CSI code {} is not allowed to have negative parameter ({})",
                    csi_letter(code),
                    $x
                );
            }
        };
    }
    macro_rules! p1 {
        ($def:expr) => {{
            if np > 1 {
                err!("CSI code {} has {} > 1 parameters", csi_letter(code), np);
            }
            let p1: i32 = if np > 0 { params[0] } else { $def };
            non_negative!(p1);
            p1 as u32
        }};
    }
    macro_rules! p2 {
        ($d1:expr, $d2:expr) => {{
            if np > 2 {
                err!("CSI code {} has {} > 2 parameters", csi_letter(code), np);
            }
            let p1: i32 = if np > 0 { params[0] } else { $d1 };
            let p2: i32 = if np > 1 { params[1] } else { $d2 };
            non_negative!(p1);
            non_negative!(p2);
            (p1 as u32, p2 as u32)
        }};
    }
    macro_rules! no_modifiers {
        ($modifier:expr, $special:expr, $msg:expr) => {
            if sm != 0 || em != 0 {
                if $special != 0 && $modifier == $special {
                    err!("{}", $msg);
                }
                err!(
                    "CSI code {} has unsupported start modifier: {} or end modifier: {}",
                    csi_letter(code),
                    csi_letter(sm),
                    csi_letter(em)
                );
            }
        };
    }

    match code {
        b'@' => {
            no_modifiers!(em, b' ', "Shift left escape code not implemented");
            let n = p1!(1);
            h.insert_characters(n);
        }
        b'b' => {
            let n = p1!(1);
            h.repeat_character(n);
        }
        b'A' => {
            no_modifiers!(em, b' ', "Shift right escape code not implemented");
            let n = p1!(1);
            h.cursor_up2(n);
        }
        b'B' | b'e' => {
            let n = p1!(1);
            h.cursor_down(n);
        }
        b'C' | b'a' => {
            let n = p1!(1);
            h.cursor_forward(n);
        }
        b'D' => {
            let n = p1!(1);
            h.cursor_back1(n);
        }
        b'E' => {
            let n = p1!(1);
            h.cursor_down1(n);
        }
        b'F' => {
            let n = p1!(1);
            h.cursor_up1(n);
        }
        b'G' | b'`' => {
            let n = p1!(1);
            h.cursor_to_column(n);
        }
        b'd' => {
            let n = p1!(1);
            h.cursor_to_line(n);
        }
        b'Z' => {
            let n = p1!(1);
            h.backtab(n);
        }
        b'I' => {
            let n = p1!(1);
            h.tabn(n);
        }
        b'H' | b'f' => {
            let (l, c) = p2!(1, 1);
            h.cursor_position(l, c);
        }
        b'J' => {
            let n = p1!(0);
            h.erase_in_display(n, sm == b'?');
        }
        b'K' => {
            let n = p1!(0);
            h.erase_in_line(n, sm == b'?');
        }
        b'L' => {
            let n = p1!(1);
            h.insert_lines(n);
        }
        b'M' => {
            let n = p1!(1);
            h.delete_lines(n);
        }
        b'P' => {
            if em == b'#' && sm == 0 {
                let n = p1!(0);
                h.push_colors(n);
            } else {
                let n = p1!(1);
                h.delete_characters(n);
            }
        }
        b'Q' => {
            if em == b'#' && sm == 0 {
                let n = p1!(0);
                h.pop_colors(n);
                return;
            }
            err!(
                "Unknown CSI Q sequence with start and end modifiers: '{}' '{}' and {} parameters",
                c(sm),
                c(em),
                np
            );
        }
        b'R' => {
            if em == b'#' && sm == 0 {
                h.report_color_stack();
                return;
            }
            err!(
                "Unknown CSI R sequence with start and end modifiers: '{}' '{}' and {} parameters",
                c(sm),
                c(em),
                np
            );
        }
        b'W' => {
            if sm == b'?' && em == 0 && np == 1 && params[0] == 5 {
                h.reset_tab_stops();
                return;
            }
            err!(
                "Unknown CSI W sequence with start and end modifiers: '{}' '{}' and {} parameters",
                c(sm),
                c(em),
                np
            );
        }
        b'X' => {
            let n = p1!(1);
            h.erase_characters(n);
        }
        b'c' => {
            let n = p1!(0);
            h.report_device_attributes(n, sm);
        }
        b'g' => {
            let n = p1!(0);
            h.clear_tab_stop(n);
        }
        b'h' | b'l' => handle_mode(csi, h),
        b'n' => {
            let n = p1!(0);
            h.report_device_status(n, sm == b'?');
        }
        b's' => {
            if sm == 0 && em == 0 && np == 0 {
                h.save_cursor();
                return;
            }
            if sm == b'?' && em == 0 {
                if np == 0 {
                    h.save_modes();
                } else {
                    handle_mode(csi, h);
                }
                return;
            }
            err!(
                "Unknown CSI s sequence with start and end modifiers: '{}' '{}' and {} parameters",
                c(sm),
                c(em),
                np
            );
        }
        b't' => {
            if np == 0 {
                err!(
                    "Unknown CSI t sequence with start and end modifiers: '{}' '{}' and no parameters",
                    c(sm),
                    c(em)
                );
            }
            if sm != 0 || em != 0 {
                err!(
                    "Unknown CSI t sequence with start and end modifiers: '{}' '{}', {} parameters and first parameter: {}",
                    c(sm),
                    c(em),
                    np,
                    params[0]
                );
            }
            match params[0] {
                4 | 8 => err!("Escape codes to resize text area are not supported"),
                14 | 16 | 18 => {
                    let (a, b) = p2!(0, 0);
                    h.report_size(a, b);
                }
                22 | 23 => {
                    // 0 en trop, envoyé par weechat ou ncurses.
                    if np == 3 && params[2] == 0 {
                        np = 2;
                    }
                    let (a, b) = p2!(22, 0);
                    h.manipulate_title_stack(a, b);
                }
                first => err!(
                    "Unknown CSI t window manipulation sequence with {} parameters and first parameter: {}",
                    np,
                    first
                ),
            }
        }
        b'u' => {
            if sm == 0 && em == 0 && np == 0 {
                h.restore_cursor();
                return;
            }
            if em == 0 {
                match sm {
                    b'?' => {
                        h.report_key_encoding_flags();
                        return;
                    }
                    b'=' => {
                        let (a, b) = p2!(0, 1);
                        h.set_key_encoding_flags(a, b);
                        return;
                    }
                    b'>' => {
                        let n = p1!(0);
                        h.push_key_encoding_flags(n);
                        return;
                    }
                    b'<' => {
                        let n = p1!(1);
                        h.pop_key_encoding_flags(n);
                        return;
                    }
                    _ => {}
                }
            }
            err!(
                "Unknown CSI u sequence with start and end modifiers: '{}' '{}' and {} parameters",
                c(sm),
                c(em),
                np
            );
        }
        b'r' => {
            if sm == 0 && em == 0 {
                let (t, b) = p2!(0, 0);
                h.set_margins(t, b);
            } else if sm == b'?' && em == 0 {
                if np == 0 {
                    h.restore_modes();
                } else {
                    handle_mode(csi, h);
                }
            } else if sm == 0 && em == b'$' {
                parse_sgr_csi(csi, h);
            } else {
                err!(
                    "Unknown CSI r sequence with start and end modifiers: '{}' '{}' and {} parameters",
                    c(sm),
                    c(em),
                    np
                );
            }
        }
        b'x' => {
            if sm == 0 && em == b'*' {
                let n = p1!(0);
                h.decsace(n);
                return;
            }
            err!(
                "Unknown CSI x sequence with start and end modifiers: '{}' '{}'",
                c(sm),
                c(em)
            );
        }
        b'k' => {
            if em == b' ' && sm == 0 {
                let (a, b) = p2!(0, 0);
                h.set_bidi_direction(a, b);
                return;
            }
            err!(
                "Unknown CSI k sequence with start and end modifiers: '{}' '{}'",
                c(sm),
                c(em)
            );
        }
        b'q' => {
            if em == b' ' {
                if sm == 0 {
                    let n = p1!(1);
                    h.set_cursor(n, em);
                    return;
                }
                if sm == b'>' {
                    parse_multi_cursors(csi, h);
                    return;
                }
            } else if em == 0 && sm == b'>' {
                let n = p1!(0);
                h.xtversion(n);
                return;
            }
            err!(
                "Unknown CSI q sequence with start and end modifiers: '{}' '{}'",
                c(sm),
                c(em)
            );
        }
        b'S' => {
            no_modifiers!(
                em,
                b' ',
                "Select presentation directions escape code not implemented"
            );
            let n = p1!(1);
            h.scroll(n);
        }
        b'T' => {
            if sm == 0 && em == b'+' {
                let n = p1!(1);
                h.reverse_scroll_and_fill_from_scrollback(n);
            } else {
                no_modifiers!(sm, 0, "");
                let n = p1!(1);
                h.reverse_scroll(n);
            }
        }
        b'p' => match em {
            b'$' => {
                let n = p1!(0);
                h.report_mode_status(n, sm == b'?');
            }
            b'!' => {
                if np > 0 {
                    err!("DECSTR escape code with parameters is invalid");
                }
                h.soft_reset();
            }
            _ => err!(
                "Unknown CSI p sequence with start and end modifiers: '{}' '{}'",
                c(sm),
                c(em)
            ),
        },
        b'm' if sm == 0 && em == 0 => {
            parse_sgr_csi(csi, h);
        }
        b'm' if sm == b'>' && em == 0 => {
            let (a, b) = p2!(0, i32::MAX);
            h.modify_other_keys(a, b);
        }
        _ => err!(
            "Unknown CSI code: '{}' with start_modifier: '{}' and end_modifier: '{}' and parameters: '{}'",
            c(code),
            c(sm),
            c(em),
            repr_csi_params(&params[..np])
        ),
    }
}

// }}}
