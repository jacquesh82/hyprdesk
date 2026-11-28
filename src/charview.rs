//! Visualiseur de caractères et emoji (MLG-365) : l'équivalent de
//! Contrôle-Commande-Espace de macOS. `SUPER + CTRL + Space` (raccourci
//! `keys.characters`, `hyprdesk characters`) ouvre le lanceur sur le mode
//! `:e` : une grille d'emoji et de caractères spéciaux, par catégorie, avec
//! les récents, la recherche par nom en français et en anglais et les
//! teintes de peau. Entrée insère le caractère dans la fenêtre active
//! (presse-papiers puis collage) ; Maj + Entrée le copie seulement.
//! L'insertion ne touche pas au presse-papiers, comme sur macOS (MLG-413) :
//! son contenu est gardé avant le collage puis remis, et le caractère de
//! passage est marqué sensible pour que cliphist ne le garde pas.
//!
//! Les données sont un fichier embarqué, `assets/charview/chars.tsv`,
//! fabriqué par `scripts/charview-data.py` depuis les fichiers d'Unicode
//! (emoji-test.txt) et de CLDR (noms et mots-clés français et anglais) :
//! aucune dépendance nouvelle. Les récents et la teinte choisie vivent dans
//! `$XDG_STATE_HOME/hyprdesk/characters`.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

/// Préfixe du mode dans le lanceur (`:e sourire`).
pub const PREFIX: &str = ":e";
/// Alias long du préfixe.
pub const PREFIX_LONG: &str = ":emoji";
/// Récents gardés au plus.
pub const RECENT_MAX: usize = 32;
/// Résultats d'une recherche au plus.
pub const LIMIT: usize = 400;

/// Données embarquées.
const DATA: &str = include_str!("../assets/charview/chars.tsv");

/// Une catégorie de la grille : identifiant des données, libellé (traduit à
/// l'affichage), caractère qui la représente sur sa puce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Category {
    pub id: &'static str,
    pub label: &'static str,
    pub glyph: &'static str,
}

/// Indice de la catégorie des récents.
pub const RECENT: usize = 0;
/// Dernière catégorie d'emoji (les suivantes sont des caractères spéciaux).
const LAST_EMOJI: usize = 9;
/// Police des emoji en couleur.
pub const EMOJI_FONT: &str = "Noto Color Emoji";

impl Category {
    /// Puce d'une catégorie d'emoji (récents compris).
    pub fn emoji(&self) -> bool {
        CATEGORIES
            .iter()
            .position(|c| c.id == self.id)
            .is_some_and(|i| i <= LAST_EMOJI)
    }
}

/// Catégories, dans l'ordre des puces : les récents, les groupes d'emoji
/// d'Unicode, puis les caractères spéciaux.
pub const CATEGORIES: &[Category] = &[
    Category {
        id: "recent",
        label: "Récents",
        glyph: "🕘",
    },
    Category {
        id: "smileys",
        label: "Émoticônes et émotions",
        glyph: "😀",
    },
    Category {
        id: "people",
        label: "Personnes et corps",
        glyph: "👋",
    },
    Category {
        id: "nature",
        label: "Animaux et nature",
        glyph: "🐻",
    },
    Category {
        id: "food",
        label: "Nourriture et boissons",
        glyph: "🍔",
    },
    Category {
        id: "travel",
        label: "Voyages et lieux",
        glyph: "🚗",
    },
    Category {
        id: "activities",
        label: "Activités",
        glyph: "⚽",
    },
    Category {
        id: "objects",
        label: "Objets",
        glyph: "💡",
    },
    Category {
        id: "symbols",
        label: "Symboles",
        glyph: "🔣",
    },
    Category {
        id: "flags",
        label: "Drapeaux",
        glyph: "🏁",
    },
    Category {
        id: "punctuation",
        label: "Ponctuation",
        glyph: "§",
    },
    Category {
        id: "arrows",
        label: "Flèches",
        glyph: "→",
    },
    Category {
        id: "math",
        label: "Symboles mathématiques",
        glyph: "±",
    },
    Category {
        id: "currency",
        label: "Symboles monétaires",
        glyph: "€",
    },
    Category {
        id: "signs",
        label: "Signes et lettres",
        glyph: "©",
    },
];

/// Teintes de peau, de la plus claire à la plus foncée (0 : jaune, sans
/// teinte) : le caractère montré sur chaque pastille.
pub const TONE_SWATCHES: [&str; 6] = ["✋", "✋🏻", "✋🏼", "✋🏽", "✋🏾", "✋🏿"];

/// Libellés des teintes (bulles des pastilles).
pub const TONE_LABELS: [&str; 6] = [
    "Sans teinte",
    "Peau claire",
    "Peau moyennement claire",
    "Peau légèrement mate",
    "Peau mate",
    "Peau foncée",
];

/// Un caractère des données.
#[derive(Debug, Clone, PartialEq)]
pub struct Char {
    /// Indice dans [`CATEGORIES`].
    pub cat: usize,
    pub ch: &'static str,
    pub en: &'static str,
    pub fr: &'static str,
    /// Variantes de teinte (claire à foncée), si l'emoji en a.
    pub tones: Option<[&'static str; 5]>,
    /// Noms, puis mots-clés, repliés (minuscules, sans accents) pour la
    /// recherche.
    names: String,
    keywords: String,
}

impl Char {
    /// Un emoji (et non un caractère spécial) : dessiné par la police
    /// couleur.
    pub fn emoji(&self) -> bool {
        (1..=LAST_EMOJI).contains(&self.cat)
    }

    /// Nom dans la langue de l'interface.
    pub fn name(&self) -> &'static str {
        match crate::i18n::current() {
            crate::i18n::Lang::En => self.en,
            crate::i18n::Lang::Fr => self.fr,
        }
    }

    /// Le caractère dans la teinte `tone` (0 : sans teinte), s'il en a.
    pub fn with_tone(&self, tone: u8) -> &'static str {
        match (tone, self.tones) {
            (1..=5, Some(t)) => t[usize::from(tone) - 1],
            _ => self.ch,
        }
    }
}

/// Repli pour la recherche : minuscules, sans accents, ligatures défaites
/// (« cœur » se trouve en tapant « coeur »), apostrophe droite.
fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '’' | '‘' => out.push('\''),
            'œ' | 'Œ' => out.push_str("oe"),
            'æ' | 'Æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            c => out.push(crate::search::fold(c)),
        }
    }
    out
}

/// Lit les données (lignes `catégorie  car  anglais  français  mots|clés
/// teintes`) ; une ligne illisible ou d'une catégorie inconnue est ignorée.
pub fn parse(src: &'static str) -> Vec<Char> {
    src.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let mut f = l.split('\t');
            let cat = f.next()?;
            let cat = CATEGORIES
                .iter()
                .position(|c| c.id == cat && c.id != "recent")?;
            let ch = f.next().filter(|c| !c.is_empty())?;
            let en = f.next()?;
            let fr = f.next()?;
            let kw = f.next().unwrap_or("");
            let tones = f.next().and_then(|t| {
                let v: Vec<&'static str> = t.split(' ').filter(|x| !x.is_empty()).collect();
                <[&'static str; 5]>::try_from(v).ok()
            });
            Some(Char {
                cat,
                ch,
                en,
                fr,
                tones,
                names: fold(&format!("{fr} | {en}")),
                keywords: fold(&kw.replace('|', " | ")),
            })
        })
        .collect()
}

/// Tous les caractères, dans l'ordre d'Unicode.
pub fn all() -> &'static [Char] {
    static ALL: OnceLock<Vec<Char>> = OnceLock::new();
    ALL.get_or_init(|| parse(DATA))
}

/// Requête du mode si `q` commence par le préfixe (`:e mot`, `:emoji mot`).
pub fn query(q: &str) -> Option<&str> {
    let q = q.trim_start();
    for p in [PREFIX_LONG, PREFIX] {
        if let Some(rest) = q.strip_prefix(p)
            && (rest.is_empty() || rest.starts_with(' '))
        {
            return Some(rest.trim());
        }
    }
    None
}

/// Le mot `w` commence-t-il un mot de `hay` (début, ou après un séparateur) ?
fn word_prefix(hay: &str, w: &str) -> bool {
    hay.match_indices(w).any(|(i, _)| {
        hay[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    })
}

/// Score d'un caractère pour des mots repliés : chaque mot doit se trouver
/// dans le nom ou les mots-clés ; un début de mot du nom compte le plus.
fn score(c: &Char, words: &[String], whole: &str) -> Option<u32> {
    let mut total = 0;
    for w in words {
        total += if word_prefix(&c.names, w) {
            8
        } else if word_prefix(&c.keywords, w) {
            4
        } else if c.names.contains(w.as_str()) || c.keywords.contains(w.as_str()) {
            1
        } else {
            return None;
        };
    }
    // Le nom exact, puis un nom qui commence par la requête, d'abord.
    if c.names.split(" | ").any(|n| n == whole) {
        total += 20;
    } else if c.names.split(" | ").any(|n| n.starts_with(whole)) {
        total += 6;
    }
    Some(total)
}

/// Recherche dans `chars` (noms et mots-clés, en français et en anglais) :
/// indices du meilleur au moins bon, au plus `limit` ; un caractère tapé
/// tel quel (« € ») se trouve aussi.
pub fn search_in(chars: &[Char], q: &str, limit: usize) -> Vec<usize> {
    let whole = fold(q.trim());
    let words: Vec<String> = whole.split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, usize)> = chars
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            if c.ch == q.trim() {
                return Some((100, i));
            }
            score(c, &words, &whole).map(|s| (s, i))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().take(limit).map(|(_, i)| i).collect()
}

/// Recherche dans toutes les données.
pub fn search(q: &str) -> Vec<usize> {
    search_in(all(), q, LIMIT)
}

/// Indices des caractères d'une catégorie (pas des récents).
pub fn in_category(chars: &[Char], cat: usize) -> Vec<usize> {
    chars
        .iter()
        .enumerate()
        .filter(|(_, c)| c.cat == cat)
        .map(|(i, _)| i)
        .collect()
}

/// Indice du caractère `ch` (sans teinte, ou l'une de ses teintes).
pub fn find(chars: &[Char], ch: &str) -> Option<usize> {
    chars
        .iter()
        .position(|c| c.ch == ch || c.tones.is_some_and(|t| t.contains(&ch)))
}

/// Points de code, pour le pied de la grille (« U+1F44B U+1F3FD »).
pub fn codepoints(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\u{fe0f}')
        .map(|c| format!("U+{:04X}", c as u32))
        .collect::<Vec<_>>()
        .join(" ")
}

/// État gardé : la teinte choisie et les récents (le plus récent d'abord,
/// sans teinte : la teinte du moment s'y applique).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub tone: u8,
    pub recent: Vec<String>,
}

impl State {
    /// Fichier `tone N` puis un caractère par ligne.
    pub fn parse(s: &str) -> Self {
        let mut st = State::default();
        for l in s.lines() {
            if let Some(t) = l.strip_prefix("tone ") {
                st.tone = t.trim().parse::<u8>().unwrap_or(0).min(5);
            } else if !l.is_empty()
                && st.recent.len() < RECENT_MAX
                && !st.recent.iter().any(|r| r == l)
            {
                st.recent.push(l.to_string());
            }
        }
        st
    }

    pub fn serialize(&self) -> String {
        let mut s = format!("tone {}\n", self.tone);
        for r in &self.recent {
            s.push_str(r);
            s.push('\n');
        }
        s
    }

    /// Note un caractère choisi (sa forme sans teinte) en tête des récents.
    pub fn push(&mut self, ch: &str) {
        self.recent.retain(|r| r != ch);
        self.recent.insert(0, ch.to_string());
        self.recent.truncate(RECENT_MAX);
    }

    /// Indices des récents dans `chars` (ceux qui n'y sont plus, ignorés).
    pub fn indices(&self, chars: &[Char]) -> Vec<usize> {
        self.recent.iter().filter_map(|r| find(chars, r)).collect()
    }
}

pub fn state_path() -> std::path::PathBuf {
    crate::layout::state_dir().join("characters")
}

pub fn load_state() -> State {
    State::parse(&std::fs::read_to_string(state_path()).unwrap_or_default())
}

pub fn save_state(st: &State) -> std::io::Result<()> {
    let p = state_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(p, st.serialize())
}

/// Le collage passe par Contrôle-V, Contrôle-Maj-V dans un terminal (où
/// Contrôle-V est une touche de la ligne de commande).
pub fn paste_mods(class: &str) -> &'static str {
    const TERMINALS: &[&str] = &[
        "kitty",
        "foot",
        "alacritty",
        "wezterm",
        "ghostty",
        "konsole",
        "terminal",
        "ptyxis",
        "xterm",
        "urxvt",
        "terminator",
        "tilix",
        "terminology",
        "rio",
    ];
    let c = class.to_lowercase();
    let last = c.rsplit('.').next().unwrap_or(&c);
    if TERMINALS.iter().any(|t| c.contains(t)) || last == "st" || last == "st-256color" {
        "CTRL SHIFT"
    } else {
        "CTRL"
    }
}

/// L'outil de copie est-il là ?
pub fn available() -> bool {
    crate::launch::executable("wl-copy")
}

/// Met `ch` dans le presse-papiers.
pub fn copy(ch: &str) -> Result<(), String> {
    wl_copy(&[], ch.as_bytes())
}

/// `wl-copy args`, `data` sur l'entrée.
fn wl_copy(args: &[String], data: &[u8]) -> Result<(), String> {
    let mut child = Command::new("wl-copy")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(data)
            .map_err(|e| format!("wl-copy : {e}"))?;
    }
    let st = child.wait().map_err(|e| format!("wl-copy : {e}"))?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("wl-copy : {st}"))
    }
}

/// Fenêtre active (adresse, classe) : celle qui recevra le collage.
pub fn target() -> Option<(String, String)> {
    let v = hyprpanel_core::ipc::query_json("activewindow").ok()?;
    let a = v["address"].as_str().filter(|a| !a.is_empty())?;
    Some((a.to_string(), v["class"].as_str().unwrap_or("").to_string()))
}

/// Commande Lua du collage dans la fenêtre `address`.
pub fn paste_lua(address: &str, class: &str) -> String {
    format!(
        "hl.dispatch(hl.dsp.send_shortcut({{ mods = \"{}\", key = \"V\", window = \"address:{}\" }}))",
        paste_mods(class),
        hyprpanel_core::ipc::lua_escape(address)
    )
}

/// Ce qu'une insertion a fait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inserted {
    /// Collé dans la fenêtre active.
    Pasted,
    /// Copié seulement (demandé, ou aucune fenêtre active).
    Copied,
}

/// Délai entre le collage et la remise du presse-papiers (MLG-413) : le
/// temps que l'application ait lu le caractère.
pub const RESTORE_DELAY: Duration = Duration::from_millis(600);
/// Contenu gardé au plus : une grande capture d'écran passe, pas plus.
const SAVE_MAX: usize = 64 << 20;
/// Lecture du presse-papiers au plus : l'application qui le tient peut être
/// figée, l'insertion ne l'attend pas.
const READ_TIMEOUT: Duration = Duration::from_secs(2);
/// Type par lequel une application marque une copie sensible (gestionnaire
/// de mots de passe) ; `wl-copy --sensitive` le pose, et cliphist ne garde
/// pas ce qui le porte.
pub const SENSITIVE_HINT: &str = "x-kde-passwordManagerHint";
/// Type du texte remis quand l'application ne l'offrait que sous un nom X11.
const PLAIN: &str = "text/plain;charset=utf-8";
/// Noms X11 du texte (application XWayland).
const X11_TEXT: [&str; 3] = ["UTF8_STRING", "STRING", "TEXT"];

/// Le presse-papiers d'avant une insertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    /// Rien n'était copié : il est vidé après le collage.
    Empty,
    /// Un contenu, sous son type principal ([`main_type`]).
    Content {
        /// Type sous lequel il est remis.
        mime: String,
        data: Vec<u8>,
        /// Copie marquée sensible : remise marquée de même.
        sensitive: bool,
    },
    /// Illisible (wl-paste absent, application figée, contenu trop gros) :
    /// le caractère reste dans le presse-papiers, faute de mieux.
    Unknown,
}

/// Types offerts, un par ligne (`wl-paste --list-types`).
pub fn parse_types(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Type à garder parmi ceux qu'offre le presse-papiers. `wl-copy` ne remet
/// qu'un type (avec les alias du texte) : celui du collage le plus probable.
/// Une liste de fichiers d'abord (le gestionnaire de fichiers offre aussi
/// les chemins en texte), puis le texte brut (un tableur offre aussi une
/// image du tableau), puis une image (le navigateur offre l'image et son
/// HTML), sinon le premier type de données.
pub fn main_type(types: &[String]) -> Option<&str> {
    let has = |t: &str| types.iter().find(|x| x.eq_ignore_ascii_case(t));
    has("text/uri-list")
        .or_else(|| has(PLAIN))
        .or_else(|| has("text/plain"))
        .or_else(|| types.iter().find(|t| t.starts_with("text/plain;")))
        .or_else(|| has("image/png"))
        .or_else(|| types.iter().find(|t| t.starts_with("image/")))
        .or_else(|| X11_TEXT.iter().find_map(|t| has(t)))
        .or_else(|| {
            types
                .iter()
                .find(|t| t.contains('/') && !t.eq_ignore_ascii_case(SENSITIVE_HINT))
        })
        .map(String::as_str)
}

/// Contenu à garder : `list` est la sortie de `wl-paste --list-types`
/// (réussite, octets ; `None` si illisible), `read` lit un type.
pub fn save_with(
    list: Option<(bool, Vec<u8>)>,
    read: impl FnOnce(&str) -> Option<Vec<u8>>,
) -> Saved {
    let Some((ok, out)) = list else {
        return Saved::Unknown;
    };
    let types = parse_types(&String::from_utf8_lossy(&out));
    // « Nothing is copied » : wl-paste échoue sans rien écrire.
    if types.is_empty() {
        return if ok { Saved::Unknown } else { Saved::Empty };
    }
    let Some(mime) = main_type(&types) else {
        return Saved::Unknown;
    };
    let Some(data) = read(mime).filter(|d| d.len() <= SAVE_MAX) else {
        return Saved::Unknown;
    };
    Saved::Content {
        mime: if X11_TEXT.contains(&mime) {
            PLAIN.into()
        } else {
            mime.into()
        },
        data,
        sensitive: types.iter().any(|t| t.eq_ignore_ascii_case(SENSITIVE_HINT)),
    }
}

/// Arguments de `wl-copy` qui remettent `saved` (`None` : ne rien faire).
/// `sensitive_ok` : ce wl-copy connaît `--sensitive`.
pub fn restore_args(saved: &Saved, sensitive_ok: bool) -> Option<Vec<String>> {
    match saved {
        Saved::Empty => Some(vec!["--clear".into()]),
        Saved::Content {
            mime, sensitive, ..
        } => {
            let mut a = vec!["--type".to_string(), mime.clone()];
            if *sensitive && sensitive_ok {
                a.push("--sensitive".into());
            }
            Some(a)
        }
        Saved::Unknown => None,
    }
}

/// L'aide de wl-copy annonce-t-elle `--sensitive` (wl-clipboard 2.2 et
/// suivants) ?
pub fn help_has_sensitive(help: &str) -> bool {
    help.contains("--sensitive")
}

/// Ce que fait une insertion au-dehors : le vrai presse-papiers et Hyprland
/// ([`System`]), simulés dans les tests.
pub trait Clip {
    /// Fenêtre qui recevra le collage.
    fn target(&self) -> Option<(String, String)>;
    /// Garde le presse-papiers.
    fn save(&self) -> Saved;
    /// Met `ch` dans le presse-papiers ; `transient` : copie de passage, que
    /// l'historique ne garde pas.
    fn copy(&self, ch: &str, transient: bool) -> Result<(), String>;
    /// Colle dans la fenêtre `address`.
    fn paste(&self, address: &str, class: &str) -> Result<(), String>;
    /// Remet ce qui avait été gardé.
    fn restore(&self, saved: &Saved) -> Result<(), String>;
    fn sleep(&self, d: Duration);
}

/// Insère `ch` dans la fenêtre active une fois le lanceur refermé (`wait`) :
/// le presse-papiers est gardé, le caractère y passe le temps du collage
/// (sans entrer dans l'historique), puis le contenu d'avant est remis, comme
/// sur macOS (MLG-413). Avec `copy_only`, ou sans fenêtre active, le
/// caractère est copié et y reste : c'est ce qui est demandé.
pub fn insert_with(
    c: &impl Clip,
    ch: &str,
    copy_only: bool,
    wait: Duration,
) -> Result<Inserted, String> {
    let target = if copy_only { None } else { c.target() };
    let Some((address, class)) = target else {
        c.copy(ch, false)?;
        return Ok(Inserted::Copied);
    };
    let saved = c.save();
    c.copy(ch, true)?;
    c.sleep(wait);
    let pasted = c.paste(&address, &class);
    if pasted.is_ok() {
        c.sleep(RESTORE_DELAY);
    }
    // Remis même si le collage a échoué : la copie de l'utilisateur prime.
    if let Err(e) = c.restore(&saved) {
        tracing::warn!(
            "{}",
            crate::tr!("caractères : presse-papiers non remis : {e}", e = e)
        );
    }
    pasted.map(|_| Inserted::Pasted)
}

/// Insère `ch` (voir [`insert_with`]).
pub fn insert(ch: &str, copy_only: bool, wait: Duration) -> Result<Inserted, String> {
    insert_with(&System, ch, copy_only, wait)
}

/// Le vrai presse-papiers (wl-clipboard) et Hyprland.
pub struct System;

/// Lance `wl-paste args` et lit sa sortie, [`READ_TIMEOUT`] au plus :
/// (réussite, octets), `None` si l'outil manque, traîne ou déborde.
fn wl_paste(args: &[&str]) -> Option<(bool, Vec<u8>)> {
    use std::io::Read;
    let mut child = Command::new("wl-paste")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let r = (&mut out)
            .take(SAVE_MAX as u64 + 1)
            .read_to_end(&mut buf)
            .map(|_| buf);
        let _ = tx.send(r);
    });
    match rx.recv_timeout(READ_TIMEOUT) {
        Ok(Ok(buf)) if buf.len() <= SAVE_MAX => {
            let ok = child.wait().ok()?.success();
            Some((ok, buf))
        }
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

/// Ce wl-copy connaît-il `--sensitive` ? (lu une fois)
fn sensitive_ok() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        Command::new("wl-copy")
            .arg("--help")
            .stdin(Stdio::null())
            .output()
            .map(|o| {
                help_has_sensitive(&String::from_utf8_lossy(&o.stdout))
                    || help_has_sensitive(&String::from_utf8_lossy(&o.stderr))
            })
            .unwrap_or(false)
    })
}

impl Clip for System {
    fn target(&self) -> Option<(String, String)> {
        target()
    }

    fn save(&self) -> Saved {
        save_with(wl_paste(&["--list-types"]), |mime| {
            wl_paste(&["--no-newline", "--type", mime])
                .filter(|(ok, _)| *ok)
                .map(|(_, d)| d)
        })
    }

    fn copy(&self, ch: &str, transient: bool) -> Result<(), String> {
        let args: Vec<String> = if transient && sensitive_ok() {
            vec!["--sensitive".into()]
        } else {
            Vec::new()
        };
        wl_copy(&args, ch.as_bytes())
    }

    fn paste(&self, address: &str, class: &str) -> Result<(), String> {
        hyprpanel_core::ipc::eval(&paste_lua(address, class))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn restore(&self, saved: &Saved) -> Result<(), String> {
        let Some(args) = restore_args(saved, sensitive_ok()) else {
            return Ok(());
        };
        let data = match saved {
            Saved::Content { data, .. } => data.as_slice(),
            _ => &[],
        };
        wl_copy(&args, data)
    }

    fn sleep(&self, d: Duration) {
        std::thread::sleep(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# en-tête\n\
smileys\t😀\tgrinning face\tvisage rieur\tcontent|sourire|smile\t\n\
people\t👋\twaving hand\tsigne de la main\tau revoir|salut|wave\t👋🏻 👋🏼 👋🏽 👋🏾 👋🏿\n\
smileys\t❤️\tred heart\tcœur rouge\tamour|love\t\n\
currency\t€\teuro\teuro\tdevise|EUR\t\n\
arrows\t→\tright-pointing arrow\tflèche vers la droite\tdroite|flèche\t\n\
inconnue\tx\tx\tx\t\t\n\
people\t\tvide\tvide\t\t\n";

    fn sample() -> Vec<Char> {
        parse(SAMPLE)
    }

    #[test]
    fn donnees_lues() {
        let c = sample();
        // La catégorie inconnue et le caractère vide sont ignorés.
        assert_eq!(c.len(), 5);
        assert_eq!(c[1].tones.map(|t| t[2]), Some("👋🏽"));
        assert_eq!(c[0].tones, None);
        assert_eq!(CATEGORIES[c[3].cat].id, "currency");
        // Emoji ou caractère spécial : la police couleur pour les premiers.
        assert!(c[0].emoji() && !c[3].emoji() && !c[4].emoji());
        assert!(CATEGORIES[0].emoji() && CATEGORIES[9].emoji() && !CATEGORIES[10].emoji());
        assert_eq!(CATEGORIES[LAST_EMOJI].id, "flags");
    }

    #[test]
    fn donnees_embarquees() {
        let all = all();
        assert!(all.len() > 2000, "{}", all.len());
        // Chaque catégorie (hors récents) a ses caractères.
        for (i, cat) in CATEGORIES.iter().enumerate().skip(1) {
            assert!(all.iter().any(|c| c.cat == i), "{}", cat.id);
        }
        // Teintes de peau là où Unicode en donne.
        let wave = &all[find(all, "👋").unwrap()];
        assert_eq!(wave.with_tone(5), "👋🏿");
        assert!(all.iter().filter(|c| c.tones.is_some()).count() > 250);
        // Noms français et anglais.
        assert_eq!((wave.fr, wave.en), ("signe de la main", "waving hand"));
    }

    #[test]
    fn prefixe() {
        assert_eq!(query(":e"), Some(""));
        assert_eq!(query(":e  sourire "), Some("sourire"));
        assert_eq!(query(":emoji coeur"), Some("coeur"));
        assert_eq!(query(":ex"), None);
        assert_eq!(query(":f e"), None);
        assert_eq!(query("e"), None);
    }

    #[test]
    fn recherche_en_deux_langues() {
        let c = sample();
        // Français, sans accents, anglais, mots-clés.
        assert_eq!(search_in(&c, "coeur", 10), [2]);
        assert_eq!(search_in(&c, "heart", 10), [2]);
        assert_eq!(search_in(&c, "Salut", 10), [1]);
        assert_eq!(search_in(&c, "wave", 10), [1]);
        // Tous les mots doivent se trouver.
        assert_eq!(search_in(&c, "flèche droite", 10), [4]);
        assert!(search_in(&c, "flèche gauche", 10).is_empty());
        // Le caractère lui-même.
        assert_eq!(search_in(&c, "€", 10), [3]);
        assert!(search_in(&c, "  ", 10).is_empty());
    }

    #[test]
    fn nom_avant_mot_cle() {
        let all = all();
        // « sourire » : un visage nommé ainsi passe avant les mots-clés.
        let r = search_in(all, "chat", 5);
        assert!(all[r[0]].fr.starts_with("chat"), "{}", all[r[0]].fr);
        let r = search_in(all, "euro", 3);
        assert_eq!(all[r[0]].ch, "€");
        let r = search_in(all, "thumbs up", 3);
        assert_eq!(all[r[0]].ch, "👍");
    }

    #[test]
    fn categories() {
        let c = sample();
        assert_eq!(in_category(&c, 1), [0, 2]);
        assert!(in_category(&c, RECENT).is_empty());
    }

    #[test]
    fn teintes() {
        let c = sample();
        assert_eq!(c[1].with_tone(0), "👋");
        assert_eq!(c[1].with_tone(1), "👋🏻");
        assert_eq!(c[1].with_tone(9), "👋");
        // Sans variantes : le caractère tel quel.
        assert_eq!(c[0].with_tone(3), "😀");
        assert_eq!(find(&c, "👋🏾"), Some(1));
    }

    #[test]
    fn points_de_code() {
        assert_eq!(codepoints("👋🏽"), "U+1F44B U+1F3FD");
        // Le sélecteur de variante n'est pas montré.
        assert_eq!(codepoints("❤️"), "U+2764");
        assert_eq!(codepoints("é"), "U+00E9");
    }

    #[test]
    fn etat_recents() {
        let mut st = State::parse("tone 3\n😀\n👋\n😀\n\n");
        assert_eq!(st.tone, 3);
        assert_eq!(st.recent, ["😀", "👋"]);
        st.push("👋");
        assert_eq!(st.recent, ["👋", "😀"]);
        for i in 0..40 {
            st.push(&i.to_string());
        }
        assert_eq!(st.recent.len(), RECENT_MAX);
        assert_eq!(st.recent[0], "39");
        let back = State::parse(&st.serialize());
        assert_eq!(back, st);
        // Teinte hors bornes : ramenée.
        assert_eq!(State::parse("tone 9\n").tone, 5);
        assert_eq!(State::parse("tone x\n").tone, 0);
        // Indices : les disparus ignorés.
        let c = sample();
        let st = State::parse("€\nzz\n👋\n");
        assert_eq!(st.indices(&c), [3, 1]);
    }

    #[test]
    fn collage_par_application() {
        assert_eq!(paste_mods("firefox"), "CTRL");
        assert_eq!(paste_mods("org.gnome.TextEditor"), "CTRL");
        assert_eq!(paste_mods("kitty"), "CTRL SHIFT");
        assert_eq!(paste_mods("org.wezfurlong.wezterm"), "CTRL SHIFT");
        assert_eq!(paste_mods("com.mitchellh.ghostty"), "CTRL SHIFT");
        assert_eq!(paste_mods("org.gnome.Terminal"), "CTRL SHIFT");
        assert_eq!(paste_mods("st-256color"), "CTRL SHIFT");
        // « st » dans un autre nom n'est pas un terminal.
        assert_eq!(paste_mods("steam"), "CTRL");
        let lua = paste_lua("0xab\"c", "kitty");
        assert!(lua.contains("mods = \"CTRL SHIFT\", key = \"V\""), "{lua}");
        assert!(lua.contains("address:0xab\\\"c"), "{lua}");
    }

    #[test]
    fn libelles_traduits() {
        let missing = crate::i18n::untranslated(
            "charview",
            CATEGORIES
                .iter()
                .map(|c| c.label)
                .chain(TONE_LABELS.iter().copied()),
        );
        assert!(missing.is_empty(), "{missing:?}");
    }

    /// Ce qu'offre le presse-papiers simulé : (type, octets), marque sensible.
    type Offer = Option<(Vec<(String, Vec<u8>)>, bool)>;

    /// Presse-papiers simulé : ce qu'il offre, la fenêtre active et le
    /// journal des gestes.
    struct FakeClip {
        offer: std::cell::RefCell<Offer>,
        window: Option<(String, String)>,
        paste_fails: bool,
        log: std::cell::RefCell<Vec<String>>,
    }

    impl FakeClip {
        fn new(offer: &[(&str, &[u8])], sensitive: bool) -> FakeClip {
            let offer = (!offer.is_empty()).then(|| {
                (
                    offer
                        .iter()
                        .map(|(t, d)| (t.to_string(), d.to_vec()))
                        .collect(),
                    sensitive,
                )
            });
            FakeClip {
                offer: std::cell::RefCell::new(offer),
                window: Some(("0xabc".into(), "kitty".into())),
                paste_fails: false,
                log: Default::default(),
            }
        }

        /// Contenu offert sous `mime`, et la marque sensible.
        fn get(&self, mime: &str) -> Option<(Vec<u8>, bool)> {
            let offer = self.offer.borrow();
            let (types, sensitive) = offer.as_ref()?;
            types
                .iter()
                .find(|(t, _)| t == mime)
                .map(|(_, d)| (d.clone(), *sensitive))
        }

        fn log(&self) -> Vec<String> {
            self.log.borrow().clone()
        }
    }

    impl Clip for FakeClip {
        fn target(&self) -> Option<(String, String)> {
            self.window.clone()
        }

        fn save(&self) -> Saved {
            self.log.borrow_mut().push("save".into());
            // Comme wl-paste : la liste des types (la marque comprise),
            // échec sans rien écrire quand rien n'est copié.
            let list = match &*self.offer.borrow() {
                None => (false, Vec::new()),
                Some((types, sensitive)) => {
                    let mut l: Vec<&str> = types.iter().map(|(t, _)| t.as_str()).collect();
                    if *sensitive {
                        l.push(SENSITIVE_HINT);
                    }
                    (true, l.join("\n").into_bytes())
                }
            };
            save_with(Some(list), |mime| self.get(mime).map(|(d, _)| d))
        }

        fn copy(&self, ch: &str, transient: bool) -> Result<(), String> {
            self.log.borrow_mut().push(format!("copy {ch} {transient}"));
            *self.offer.borrow_mut() = Some((vec![(PLAIN.into(), ch.into())], transient));
            Ok(())
        }

        fn paste(&self, address: &str, _class: &str) -> Result<(), String> {
            // Ce que l'application lit au collage.
            let got = self
                .get(PLAIN)
                .map(|(d, _)| String::from_utf8(d).unwrap())
                .unwrap_or_default();
            self.log.borrow_mut().push(format!("paste {address} {got}"));
            if self.paste_fails {
                Err("refusé".into())
            } else {
                Ok(())
            }
        }

        fn restore(&self, saved: &Saved) -> Result<(), String> {
            self.log.borrow_mut().push("restore".into());
            match saved {
                Saved::Empty => *self.offer.borrow_mut() = None,
                Saved::Content {
                    mime,
                    data,
                    sensitive,
                } => {
                    *self.offer.borrow_mut() =
                        Some((vec![(mime.clone(), data.clone())], *sensitive))
                }
                Saved::Unknown => {}
            }
            Ok(())
        }

        fn sleep(&self, d: Duration) {
            self.log
                .borrow_mut()
                .push(format!("sleep {}", d.as_millis()));
        }
    }

    const WAIT: Duration = Duration::from_millis(220);

    #[test]
    fn insertion_remet_le_texte() {
        let c = FakeClip::new(&[("text/plain;charset=utf-8", b"bonjour")], false);
        assert_eq!(insert_with(&c, "😀", false, WAIT), Ok(Inserted::Pasted));
        // Le caractère est collé, de passage (hors de l'historique), puis la
        // copie d'avant revient après le délai.
        assert_eq!(
            c.log(),
            [
                "save",
                "copy 😀 true",
                "sleep 220",
                "paste 0xabc 😀",
                "sleep 600",
                "restore"
            ]
        );
        assert_eq!(c.get(PLAIN), Some((b"bonjour".to_vec(), false)));
    }

    #[test]
    fn insertion_remet_une_image() {
        let png: &[u8] = &[0x89, b'P', b'N', b'G', 0, 1, 2];
        // Le navigateur offre l'image et son HTML : l'image est gardée.
        let c = FakeClip::new(&[("text/html", b"<img src=x>"), ("image/png", png)], false);
        assert_eq!(insert_with(&c, "→", false, WAIT), Ok(Inserted::Pasted));
        assert!(c.log().contains(&"paste 0xabc →".to_string()));
        assert_eq!(c.get("image/png"), Some((png.to_vec(), false)));
        assert_eq!(c.get(PLAIN), None);
    }

    #[test]
    fn insertion_dans_un_presse_papiers_vide() {
        let c = FakeClip::new(&[], false);
        assert_eq!(insert_with(&c, "€", false, WAIT), Ok(Inserted::Pasted));
        assert!(c.log().contains(&"paste 0xabc €".to_string()));
        // Vide avant, vide après.
        assert!(c.offer.borrow().is_none());
    }

    #[test]
    fn copie_seule_garde_le_caractere() {
        let c = FakeClip::new(&[("text/plain", b"bonjour")], false);
        assert_eq!(insert_with(&c, "😀", true, WAIT), Ok(Inserted::Copied));
        // Rien de gardé ni remis ; le caractère reste, comme une copie de
        // l'utilisateur (l'historique le garde).
        assert_eq!(c.log(), ["copy 😀 false"]);
        assert_eq!(c.get(PLAIN), Some(("😀".as_bytes().to_vec(), false)));
        // Sans fenêtre active, de même.
        let mut c = FakeClip::new(&[("text/plain", b"bonjour")], false);
        c.window = None;
        assert_eq!(insert_with(&c, "😀", false, WAIT), Ok(Inserted::Copied));
        assert_eq!(c.log(), ["copy 😀 false"]);
    }

    #[test]
    fn copie_sensible_remise_sensible() {
        let c = FakeClip::new(&[("text/plain", b"secret")], true);
        insert_with(&c, "😀", false, WAIT).unwrap();
        assert_eq!(c.get("text/plain"), Some((b"secret".to_vec(), true)));
    }

    #[test]
    fn collage_refuse_remet_quand_meme() {
        let mut c = FakeClip::new(&[("text/plain", b"bonjour")], false);
        c.paste_fails = true;
        assert!(insert_with(&c, "😀", false, WAIT).is_err());
        assert_eq!(c.log().last().map(String::as_str), Some("restore"));
        assert_eq!(c.get("text/plain"), Some((b"bonjour".to_vec(), false)));
    }

    #[test]
    fn type_garde() {
        let t = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Gestionnaire de fichiers : la liste de fichiers, pas les chemins.
        let files = t(&[
            "x-special/gnome-copied-files",
            "text/uri-list",
            "text/plain",
        ]);
        assert_eq!(main_type(&files), Some("text/uri-list"));
        // Tableur : le texte, pas l'image du tableau.
        let calc = t(&[
            "application/x-openoffice-embed-source-xml",
            "text/html",
            "image/png",
            "text/plain;charset=utf-8",
        ]);
        assert_eq!(main_type(&calc), Some(PLAIN));
        // Capture d'écran.
        assert_eq!(main_type(&t(&["image/jpeg"])), Some("image/jpeg"));
        // Application X11 : remise en texte UTF-8.
        let x11 = t(&["TARGETS", "UTF8_STRING", "STRING"]);
        assert_eq!(main_type(&x11), Some("UTF8_STRING"));
        let s = save_with(Some((true, b"TARGETS\nUTF8_STRING\n".to_vec())), |m| {
            (m == "UTF8_STRING").then(|| b"abc".to_vec())
        });
        assert_eq!(
            s,
            Saved::Content {
                mime: PLAIN.into(),
                data: b"abc".to_vec(),
                sensitive: false
            }
        );
        // Autre type de données ; la marque seule ne compte pas.
        assert_eq!(
            main_type(&t(&["application/x-thing", SENSITIVE_HINT])),
            Some("application/x-thing")
        );
        assert_eq!(main_type(&t(&[SENSITIVE_HINT, "TARGETS"])), None);
    }

    #[test]
    fn presse_papiers_illisible() {
        // wl-paste absent ou figé : rien à remettre.
        assert_eq!(save_with(None, |_| None), Saved::Unknown);
        // Type listé mais illisible, ou trop gros.
        let list = Some((true, b"text/plain\n".to_vec()));
        assert_eq!(save_with(list.clone(), |_| None), Saved::Unknown);
        assert_eq!(
            save_with(list, |_| Some(vec![0; SAVE_MAX + 1])),
            Saved::Unknown
        );
        // Rien de copié : wl-paste échoue sans rien écrire.
        assert_eq!(save_with(Some((false, Vec::new())), |_| None), Saved::Empty);
        assert_eq!(restore_args(&Saved::Unknown, true), None);
    }

    #[test]
    fn arguments_de_remise() {
        let a = |s: &Saved, ok| restore_args(s, ok).unwrap().join(" ");
        assert_eq!(a(&Saved::Empty, true), "--clear");
        let mut s = Saved::Content {
            mime: "image/png".into(),
            data: vec![1],
            sensitive: false,
        };
        assert_eq!(a(&s, true), "--type image/png");
        if let Saved::Content { sensitive, .. } = &mut s {
            *sensitive = true;
        }
        assert_eq!(a(&s, true), "--type image/png --sensitive");
        // wl-copy trop ancien : remis sans la marque plutôt que pas du tout.
        assert_eq!(a(&s, false), "--type image/png");
        assert!(help_has_sensitive(
            "    --sensitive\t\tHint that the content is sensitive."
        ));
        assert!(!help_has_sensitive("Usage: wl-copy [options]"));
        assert_eq!(
            parse_types("text/plain\n\n  image/png \n"),
            ["text/plain", "image/png"]
        );
    }
}
