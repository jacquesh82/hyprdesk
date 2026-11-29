//! Coup d'œil (MLG-362) : ce qu'un aperçu instantané montre d'un chemin,
//! sans interface. Le type d'un fichier, les premières lignes d'un texte et
//! leur coloration simple, le compte d'un dossier, ce que `ffprobe` dit d'un
//! son ou d'une vidéo, les commandes des outils de vignettes (`pdftoppm`,
//! `ffmpegthumbnailer`, `ffmpeg`), l'outil qui manque, et les applications
//! qui savent ouvrir le type. La carte elle-même est dans `ui/quicklook.rs`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Lignes d'un texte montrées au plus.
pub const TEXT_LINES: usize = 200;
/// Octets lus au plus pour un texte : un fichier énorme ne bloque rien.
pub const TEXT_BYTES: usize = 256 * 1024;
/// Caractères gardés par ligne de texte (au-delà : « … »).
pub const LINE_CHARS: usize = 240;
/// Côté des vignettes demandées aux outils, en pixels.
pub const THUMB_SIZE: u32 = 1024;

/// Ce que la carte montre d'un chemin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Image matricielle ; `animated` : GIF ou WebP, peut-être animé.
    Image {
        animated: bool,
    },
    /// Image vectorielle (SVG).
    Vector,
    /// Texte ou code, coloré selon sa famille.
    Text(Syntax),
    Pdf,
    /// Document de bureautique (Writer, Calc, Impress, Word, Excel,
    /// PowerPoint, RTF) : converti en PDF par LibreOffice (MLG-416).
    Office,
    Video,
    Audio,
    Dir,
    /// Rien à montrer du contenu : la fiche (icône, nom, taille, date, chemin).
    Other,
}

/// Famille de coloration d'un texte : comment s'y écrivent les commentaires,
/// et ses mots-clés.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    /// Pas de coloration.
    Plain,
    /// `//` et `/* */` : Rust, C, C++, Java, JavaScript, TypeScript, Go, CSS…
    CLike,
    /// `#` : Python, shell, TOML, YAML, Makefile, configuration.
    Hash,
    /// `--` : Lua, SQL, Haskell.
    Dash,
    /// `<!-- -->` : HTML, XML.
    Markup,
}

/// Morceau d'une ligne colorée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    Plain,
    Comment,
    Str,
    Number,
    Keyword,
}

/// Type d'un fichier d'après son nom et son type MIME (`None` : inconnu).
/// Un dossier est [`Kind::Dir`] avant tout. `None` en retour : à décider
/// d'après le contenu ([`sniff`]).
pub fn kind_of(name: &str, mime: Option<&str>, is_dir: bool) -> Option<Kind> {
    if is_dir {
        return Some(Kind::Dir);
    }
    let ext = extension(name);
    if OFFICE_EXT.contains(&ext.as_str()) {
        return Some(Kind::Office);
    }
    if let Some(s) = syntax_of_ext(&ext) {
        return Some(Kind::Text(s));
    }
    match ext.as_str() {
        "gif" | "webp" => return Some(Kind::Image { animated: true }),
        "svg" | "svgz" => return Some(Kind::Vector),
        "png" | "jpg" | "jpeg" | "bmp" | "ico" | "tif" | "tiff" | "avif" | "qoi" | "tga"
        | "pnm" | "ppm" | "pgm" | "pbm" | "hdr" | "exr" | "dds" | "ff" => {
            return Some(Kind::Image { animated: false });
        }
        "pdf" => return Some(Kind::Pdf),
        _ => {}
    }
    let mime = mime?;
    if mime == "application/pdf" {
        return Some(Kind::Pdf);
    }
    if mime == "image/svg+xml" {
        return Some(Kind::Vector);
    }
    if is_office_mime(mime) {
        return Some(Kind::Office);
    }
    let (media, sub) = mime.split_once('/')?;
    match media {
        "image" => Some(Kind::Image {
            animated: matches!(sub, "gif" | "webp"),
        }),
        "video" => Some(Kind::Video),
        "audio" => Some(Kind::Audio),
        "text" => Some(Kind::Text(syntax_of_mime(sub))),
        "application" if is_text_application(sub) => Some(Kind::Text(syntax_of_mime(sub))),
        _ => Some(Kind::Other),
    }
}

/// Type d'un fichier dont ni le nom ni le type ne disent rien, d'après son
/// début : du texte s'il se lit en UTF-8 sans octet nul.
pub fn sniff(head: &[u8]) -> Kind {
    if !head.is_empty() && text_lines(head, 1).is_some() {
        Kind::Text(Syntax::Plain)
    } else {
        Kind::Other
    }
}

fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// L'extension (en minuscules) est celle d'un code source ou d'un fichier
/// de configuration : une famille colorée, hors texte simple (MLG-417).
pub fn is_code_ext(ext: &str) -> bool {
    matches!(syntax_of_ext(ext), Some(s) if s != Syntax::Plain)
        || matches!(ext, "json" | "diff" | "patch")
}

/// Famille d'un nom de fichier de texte ou de code connu.
fn syntax_of_ext(ext: &str) -> Option<Syntax> {
    Some(match ext {
        "rs" | "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "java" | "js" | "mjs" | "cjs"
        | "jsx" | "ts" | "tsx" | "go" | "kt" | "kts" | "swift" | "cs" | "scala" | "dart"
        | "css" | "scss" | "less" | "zig" | "wgsl" | "glsl" | "vert" | "frag" | "php" | "json5"
        | "jsonc" | "proto" | "groovy" | "gradle" => Syntax::CLike,
        "py" | "pyi" | "sh" | "bash" | "zsh" | "fish" | "toml" | "yaml" | "yml" | "conf"
        | "cfg" | "ini" | "rb" | "pl" | "r" | "mk" | "cmake" | "nix" | "desktop" | "service"
        | "env" | "dockerfile" | "tf" | "ps1" | "nim" | "jl" | "ex" | "exs" => Syntax::Hash,
        "lua" | "sql" | "hs" | "elm" | "ada" => Syntax::Dash,
        "html" | "htm" | "xml" | "xhtml" | "vue" | "svelte" | "plist" | "xsl" | "xaml" => {
            Syntax::Markup
        }
        "txt" | "md" | "markdown" | "rst" | "adoc" | "log" | "csv" | "tsv" | "json" | "tex"
        | "bib" | "srt" | "vtt" | "diff" | "patch" | "lock" | "org" | "nfo" => Syntax::Plain,
        _ => return None,
    })
}

fn syntax_of_mime(sub: &str) -> Syntax {
    let sub = sub.strip_prefix("x-").unwrap_or(sub);
    match sub {
        "rust" | "csrc" | "chdr" | "c++src" | "c++hdr" | "java" | "javascript" | "typescript"
        | "go" | "css" | "scss" => Syntax::CLike,
        "python" | "python3" | "shellscript" | "sh" | "toml" | "yaml" | "ruby" | "perl"
        | "makefile" | "cmake" => Syntax::Hash,
        "lua" | "sql" | "haskell" => Syntax::Dash,
        "html" | "xml" | "xhtml+xml" => Syntax::Markup,
        _ => Syntax::Plain,
    }
}

fn is_text_application(sub: &str) -> bool {
    let sub = sub.strip_prefix("x-").unwrap_or(sub);
    matches!(
        sub,
        "json"
            | "xml"
            | "javascript"
            | "typescript"
            | "shellscript"
            | "sh"
            | "toml"
            | "yaml"
            | "sql"
            | "perl"
            | "ruby"
            | "python"
            | "lua"
            | "desktop"
            | "subrip"
            | "xhtml+xml"
    ) || sub.ends_with("+json")
        || sub.ends_with("+xml")
}

/// Les premières lignes d'un début de fichier, s'il est du texte : UTF-8
/// sans octet nul, une coupure en fin de tampon tolérée. Tabulations en
/// quatre espaces, lignes longues coupées. Le booléen dit si le texte va
/// au-delà de `max` lignes.
pub fn text_lines(buf: &[u8], max: usize) -> Option<(Vec<String>, bool)> {
    if buf.contains(&0) {
        return None;
    }
    let s = match std::str::from_utf8(buf) {
        Ok(s) => s,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&buf[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    let mut it = s.lines();
    let lines: Vec<String> = it
        .by_ref()
        .take(max)
        .map(|l| {
            let l = l.trim_end().replace('\t', "    ");
            if l.chars().count() > LINE_CHARS {
                let mut c: String = l.chars().take(LINE_CHARS - 1).collect();
                c.push('…');
                c
            } else {
                l
            }
        })
        .collect();
    let more = it.next().is_some();
    Some((lines, more))
}

/// Lit les [`TEXT_LINES`] premières lignes d'un fichier texte (au plus
/// [`TEXT_BYTES`] octets) ; le booléen dit si le fichier va au-delà.
pub fn read_text(path: &Path) -> Option<(Vec<String>, bool)> {
    use std::io::Read;
    let mut buf = Vec::with_capacity(16 * 1024);
    let f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.take(TEXT_BYTES as u64).read_to_end(&mut buf).ok()?;
    let (lines, more) = text_lines(&buf, TEXT_LINES)?;
    Some((lines, more || len > TEXT_BYTES as u64))
}

/// Mots-clés colorés d'une famille (réunion des langages qu'elle couvre).
fn keywords(s: Syntax) -> &'static [&'static str] {
    match s {
        Syntax::CLike => &[
            "as",
            "async",
            "await",
            "break",
            "case",
            "class",
            "const",
            "continue",
            "default",
            "do",
            "else",
            "enum",
            "export",
            "extends",
            "false",
            "fn",
            "for",
            "func",
            "function",
            "if",
            "impl",
            "import",
            "in",
            "interface",
            "let",
            "loop",
            "match",
            "mod",
            "mut",
            "new",
            "null",
            "package",
            "pub",
            "return",
            "self",
            "static",
            "struct",
            "switch",
            "this",
            "trait",
            "true",
            "type",
            "typedef",
            "use",
            "var",
            "void",
            "where",
            "while",
        ],
        Syntax::Hash => &[
            "and", "case", "class", "def", "do", "done", "elif", "else", "esac", "export", "fi",
            "for", "from", "function", "if", "import", "in", "lambda", "local", "not", "or",
            "return", "then", "true", "false", "while", "with", "yield", "None", "True", "False",
        ],
        Syntax::Dash => &[
            "and", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local",
            "nil", "not", "or", "repeat", "return", "then", "true", "until", "while", "select",
            "from", "where", "insert", "update", "delete", "create", "table", "SELECT", "FROM",
            "WHERE", "INSERT", "UPDATE", "DELETE", "CREATE", "TABLE",
        ],
        Syntax::Markup | Syntax::Plain => &[],
    }
}

fn line_comment(s: Syntax) -> Option<&'static str> {
    match s {
        Syntax::CLike => Some("//"),
        Syntax::Hash => Some("#"),
        Syntax::Dash => Some("--"),
        Syntax::Markup | Syntax::Plain => None,
    }
}

fn block_comment(s: Syntax) -> Option<(&'static str, &'static str)> {
    match s {
        Syntax::CLike => Some(("/*", "*/")),
        Syntax::Markup => Some(("<!--", "-->")),
        _ => None,
    }
}

/// Colore une ligne : commentaires, chaînes, nombres et mots-clés.
/// `in_block` porte d'une ligne à la suivante un commentaire de bloc ouvert.
/// Les morceaux voisins de même genre sont réunis.
pub fn highlight(line: &str, syntax: Syntax, in_block: &mut bool) -> Vec<(Tok, String)> {
    let mut out: Vec<(Tok, String)> = Vec::new();
    let push = |out: &mut Vec<(Tok, String)>, t: Tok, s: &str| {
        if s.is_empty() {
            return;
        }
        match out.last_mut() {
            Some((lt, ls)) if *lt == t => ls.push_str(s),
            _ => out.push((t, s.to_string())),
        }
    };
    if syntax == Syntax::Plain {
        push(&mut out, Tok::Plain, line);
        return out;
    }
    let kw = keywords(syntax);
    let lc = line_comment(syntax);
    let bc = block_comment(syntax);
    let mut i = 0;
    let b = line.as_bytes();
    while i < line.len() {
        let rest = &line[i..];
        if *in_block {
            let (_, close) = bc.unwrap_or(("", ""));
            match rest.find(close).filter(|_| !close.is_empty()) {
                Some(k) => {
                    push(&mut out, Tok::Comment, &rest[..k + close.len()]);
                    i += k + close.len();
                    *in_block = false;
                }
                None => {
                    push(&mut out, Tok::Comment, rest);
                    break;
                }
            }
            continue;
        }
        if let Some((open, _)) = bc
            && rest.starts_with(open)
        {
            push(&mut out, Tok::Comment, open);
            i += open.len();
            *in_block = true;
            continue;
        }
        if let Some(c) = lc
            && rest.starts_with(c)
            // `#` dans un mot (`a#b`, `$#`) n'ouvre pas de commentaire.
            && (c != "#" || i == 0 || b[i - 1].is_ascii_whitespace())
        {
            push(&mut out, Tok::Comment, rest);
            break;
        }
        let ch = rest.chars().next().unwrap_or(' ');
        if ch == '"' || ch == '\'' || (ch == '`' && syntax == Syntax::CLike) {
            // Une apostrophe entre deux lettres (`l'œil`, `'a` de Rust) n'est
            // pas une chaîne.
            let word_before = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'&');
            if ch == '\'' && (word_before || syntax == Syntax::Markup || lifetime(syntax, rest)) {
                push(&mut out, Tok::Plain, "'");
                i += 1;
                continue;
            }
            let mut j = 1;
            let rb = rest.as_bytes();
            while j < rb.len() {
                if rb[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if rb[j] == ch as u8 {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let j = j.min(rest.len());
            // `j` tombe sur une frontière : les délimiteurs sont ASCII et
            // un octet de continuation UTF-8 n'est jamais ASCII.
            let j = (j..=rest.len())
                .find(|k| rest.is_char_boundary(*k))
                .unwrap_or(rest.len());
            push(&mut out, Tok::Str, &rest[..j]);
            i += j;
            continue;
        }
        if ch.is_ascii_digit() && (i == 0 || !is_word(b[i - 1])) {
            let j = rest
                .bytes()
                .position(|c| !(c.is_ascii_alphanumeric() || c == b'.' || c == b'_'))
                .unwrap_or(rest.len());
            push(&mut out, Tok::Number, &rest[..j]);
            i += j;
            continue;
        }
        if is_word(ch as u8) && ch.is_ascii() {
            let j = rest.bytes().position(|c| !is_word(c)).unwrap_or(rest.len());
            let w = &rest[..j];
            let t = if kw.contains(&w) {
                Tok::Keyword
            } else {
                Tok::Plain
            };
            push(&mut out, t, w);
            i += j;
            continue;
        }
        let n = ch.len_utf8();
        push(&mut out, Tok::Plain, &rest[..n]);
        i += n;
    }
    out
}

/// En C et Rust, `'` ouvre un caractère (`'a'`, `'\n'`, `'\u{e9}'`) ; sinon
/// c'est une durée de vie (`'a`, `'static`) : pas une chaîne.
fn lifetime(syntax: Syntax, rest: &str) -> bool {
    if syntax != Syntax::CLike {
        return false;
    }
    let r = &rest[1..];
    match r.chars().next() {
        Some('\\') => !r
            .get(2..)
            .is_some_and(|t| t.find('\'').is_some_and(|k| k <= 10)),
        Some(c) => !r[c.len_utf8()..].starts_with('\''),
        None => true,
    }
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Ce que la carte dit d'un dossier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DirStats {
    /// Éléments directement dedans.
    pub items: u64,
    /// Taille cumulée des fichiers, sous-dossiers compris.
    pub size: u64,
    /// Le parcours est allé au bout ; sinon la taille est un minimum.
    pub complete: bool,
}

/// Compte un dossier : ses éléments, et la taille de tout ce qu'il contient,
/// au plus `budget` entrées et jusqu'à `deadline`. Les liens ne sont pas
/// suivis.
pub fn dir_stats(path: &Path, budget: u64, deadline: Instant) -> DirStats {
    let mut st = DirStats {
        complete: true,
        ..Default::default()
    };
    let Ok(rd) = std::fs::read_dir(path) else {
        st.complete = false;
        return st;
    };
    let mut stack: Vec<PathBuf> = Vec::new();
    let mut seen = 0u64;
    for e in rd.flatten() {
        st.items += 1;
        seen += 1;
        match e.file_type() {
            Ok(t) if t.is_dir() => stack.push(e.path()),
            Ok(t) if t.is_file() => st.size += e.metadata().map_or(0, |m| m.len()),
            _ => {}
        }
    }
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            seen += 1;
            if seen > budget || (seen.is_multiple_of(256) && Instant::now() > deadline) {
                st.complete = false;
                return st;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => st.size += e.metadata().map_or(0, |m| m.len()),
                _ => {}
            }
        }
    }
    st
}

/// Ce que `ffprobe` dit d'un son ou d'une vidéo.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaInfo {
    pub duration: Option<Duration>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Une pochette est jointe (flux vidéo `attached_pic`).
    pub cover: bool,
    /// Dimensions du premier flux vidéo qui n'est pas une pochette.
    pub size: Option<(u32, u32)>,
}

/// Commande `ffprobe` dont [`parse_ffprobe`] lit la sortie.
pub fn ffprobe_args(src: &Path) -> Vec<std::ffi::OsString> {
    let mut v: Vec<std::ffi::OsString> = [
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    v.push(src.into());
    v
}

/// Lit la sortie JSON de `ffprobe -show_format -show_streams`. Les
/// étiquettes se lisent sans égard à la casse (`TITLE`, `title`).
pub fn parse_ffprobe(json: &str) -> Option<MediaInfo> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let format = v.get("format");
    let tag = |name: &str| -> Option<String> {
        let from = |o: Option<&serde_json::Value>| {
            o.and_then(|t| t.as_object())?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .and_then(|(_, v)| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        from(format.and_then(|f| f.get("tags"))).or_else(|| {
            v.get("streams")?
                .as_array()?
                .iter()
                .find_map(|s| from(s.get("tags")))
        })
    };
    let duration = format
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(Duration::from_secs_f64);
    let mut info = MediaInfo {
        duration,
        title: tag("title"),
        artist: tag("artist").or_else(|| tag("album_artist")),
        album: tag("album"),
        ..Default::default()
    };
    for s in v
        .get("streams")
        .and_then(|s| s.as_array())
        .into_iter()
        .flatten()
    {
        if s.get("codec_type").and_then(|c| c.as_str()) != Some("video") {
            continue;
        }
        let pic = s
            .get("disposition")
            .and_then(|d| d.get("attached_pic"))
            .and_then(|a| a.as_i64())
            == Some(1);
        if pic {
            info.cover = true;
        } else if info.size.is_none() {
            let dim = |k: &str| s.get(k).and_then(|w| w.as_u64()).map(|w| w as u32);
            if let (Some(w), Some(h)) = (dim("width"), dim("height")) {
                info.size = Some((w, h));
            }
        }
    }
    Some(info)
}

/// Durée lisible : `0:07`, `3:07`, `1:02:03`.
pub fn format_duration(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Un temps de lecture (position, durée, en secondes) comme
/// [`format_duration`] ; négatif, inconnu ou démesuré : « 0:00 » (MLG-437).
pub fn temps_de_lecture(s: f64) -> String {
    let s = if s.is_finite() {
        s.clamp(0.0, 1.0e7)
    } else {
        0.0
    };
    format_duration(Duration::from_secs_f64(s))
}

// Forme d'onde d'un son sans pochette (MLG-437) : ffmpeg décode le son en
// mono, 8 bits, à basse fréquence, dans un fichier du cache ; ses crêtes,
// réduites à `ONDE_BARRES` barres, sont gardées en cache (un octet par
// barre) et dessinées aux couleurs du thème (pas une image de ffmpeg : ses
// couleurs seraient figées au rendu).

/// Barres de la forme d'onde.
pub const ONDE_BARRES: usize = 120;
/// Fréquence du décodage : assez pour les crêtes, peu de données.
const ONDE_HZ: u32 = 4000;
/// Durée décodée au plus (un son plus long : son début).
const ONDE_MAX_S: u32 = 1800;

/// Commande `ffmpeg` qui décode `src` en échantillons bruts dans `out`
/// (mono, 8 bits non signés, [`ONDE_HZ`]).
pub fn onde_args(src: &Path, out: &Path) -> Vec<std::ffi::OsString> {
    let mut v: Vec<std::ffi::OsString> = ["-y", "-v", "error", "-i"]
        .into_iter()
        .map(Into::into)
        .collect();
    v.push(src.into());
    let hz = ONDE_HZ.to_string();
    let max = ONDE_MAX_S.to_string();
    v.extend(
        ["-vn", "-ac", "1", "-ar", &hz, "-t", &max, "-f", "u8"]
            .into_iter()
            .map(std::ffi::OsString::from),
    );
    v.push(out.into());
    v
}

/// Crêtes d'échantillons 8 bits non signés (silence à 128), en `n` barres
/// de 0 à 1, rapportées à la plus haute (un son faible reste lisible) ;
/// silence complet : des barres nulles ; aucun échantillon : rien.
pub fn crêtes(échantillons: &[u8], n: usize) -> Vec<f32> {
    if échantillons.is_empty() || n == 0 {
        return Vec::new();
    }
    let n = n.min(échantillons.len());
    let brutes: Vec<u8> = (0..n)
        .map(|i| {
            let (a, b) = (i * échantillons.len() / n, (i + 1) * échantillons.len() / n);
            échantillons[a..b.max(a + 1)]
                .iter()
                .map(|&x| x.abs_diff(128))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let haut = brutes.iter().copied().max().unwrap_or(0);
    if haut == 0 {
        return vec![0.0; n];
    }
    brutes
        .iter()
        .map(|&b| f32::from(b) / f32::from(haut))
        .collect()
}

/// Crêtes en octets, pour le cache.
pub fn crêtes_en_octets(c: &[f32]) -> Vec<u8> {
    c.iter()
        .map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// Crêtes relues du cache.
pub fn crêtes_des_octets(o: &[u8]) -> Vec<f32> {
    o.iter().map(|&b| f32::from(b) / 255.0).collect()
}

/// Fichier de cache de la forme d'onde d'un son.
pub fn onde_cache_file(dir: &Path, src: &Path, mtime: i64, size: u64) -> PathBuf {
    cache_file(dir, src, mtime, size).with_extension("onde")
}

/// Ce qui illustre un son (MLG-437) : sa pochette jointe (lue par ffmpeg),
/// sinon l'image que le lecteur lui trouve (mpv prend aussi la pochette du
/// dossier, `cover.jpg`), sinon sa forme d'onde, sinon l'icône du type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtSon {
    Pochette,
    PochetteDuLecteur,
    Onde,
    Icône,
}

pub fn art_du_son(pochette: bool, pochette_du_lecteur: bool, onde: bool) -> ArtSon {
    match (pochette, pochette_du_lecteur, onde) {
        (true, _, _) => ArtSon::Pochette,
        (_, true, _) => ArtSon::PochetteDuLecteur,
        (_, _, true) => ArtSon::Onde,
        _ => ArtSon::Icône,
    }
}

/// Barres de la forme d'onde déjà jouées à `position` sur `durée`.
pub fn barres_jouées(n: usize, position: f64, durée: Option<f64>) -> usize {
    match durée.filter(|d| d.is_finite() && *d > 0.0) {
        Some(d) if position.is_finite() => {
            ((position / d).clamp(0.0, 1.0) * n as f64).round() as usize
        }
        _ => 0,
    }
}

/// Outil externe d'un aperçu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Première page d'un PDF (poppler).
    Pdftoppm,
    /// Vignette d'une vidéo, l'outil préféré.
    Ffmpegthumbnailer,
    /// Vignette d'une vidéo à défaut, pochette d'un son.
    Ffmpeg,
    /// Durée, titre et artiste d'un son ou d'une vidéo.
    Ffprobe,
}

impl Tool {
    pub fn program(self) -> &'static str {
        match self {
            Tool::Pdftoppm => "pdftoppm",
            Tool::Ffmpegthumbnailer => "ffmpegthumbnailer",
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
        }
    }
}

/// Outil qui fera la vignette d'un type, d'après ceux présents ; `None` : pas
/// de vignette pour ce type, ou aucun outil là.
pub fn thumb_tool(kind: Kind, present: impl Fn(&str) -> bool) -> Option<Tool> {
    let pick = |t: Tool| present(t.program()).then_some(t);
    match kind {
        Kind::Pdf => pick(Tool::Pdftoppm),
        Kind::Video => pick(Tool::Ffmpegthumbnailer).or_else(|| pick(Tool::Ffmpeg)),
        Kind::Audio => pick(Tool::Ffmpeg),
        _ => None,
    }
}

/// Ce que la carte annonce quand l'outil d'un type manque : l'aperçu se
/// dégrade en fiche, jamais en échec muet.
pub fn missing_note(kind: Kind, present: impl Fn(&str) -> bool) -> Option<String> {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    match kind {
        Kind::Pdf if !present("pdftoppm") => Some(tr(
            "Aperçu de la page indisponible : installer poppler (pdftoppm).",
        )),
        Kind::Video if !present("ffmpegthumbnailer") && !present("ffmpeg") => Some(tr(
            "Vignette indisponible : installer ffmpegthumbnailer ou ffmpeg.",
        )),
        Kind::Audio | Kind::Video if !present("ffprobe") => Some(tr(
            "Durée et titre indisponibles : installer ffmpeg (ffprobe).",
        )),
        _ => None,
    }
}

/// Programme et arguments qui écrivent la vignette de `src` dans `out`
/// (PNG). `pdftoppm` ajoute lui-même `.png` au préfixe donné : `out` doit
/// donc finir en `.png`, retiré ici.
/// Instant d'une vidéo où prendre sa vignette : le dixième de sa durée,
/// comme `ffmpegthumbnailer` (un film commence souvent au noir), borné à
/// cinq minutes ; inconnu ou sous dix secondes : le début.
pub fn video_seek(duration: Option<Duration>) -> Option<Duration> {
    let d = duration?;
    (d >= Duration::from_secs(10)).then(|| (d / 10).min(Duration::from_secs(300)))
}

/// Commande d'un outil de vignette ; `at` : instant d'une vidéo (`ffmpeg`).
pub fn thumb_command(
    tool: Tool,
    src: &Path,
    out: &Path,
    at: Option<Duration>,
) -> (String, Vec<std::ffi::OsString>) {
    use std::ffi::OsString;
    let size = THUMB_SIZE.to_string();
    let s = |x: &str| OsString::from(x);
    let args: Vec<OsString> = match tool {
        Tool::Pdftoppm => vec![
            s("-png"),
            s("-f"),
            s("1"),
            s("-l"),
            s("1"),
            s("-singlefile"),
            s("-scale-to"),
            s(&size),
            src.into(),
            out.with_extension("").into(),
        ],
        Tool::Ffmpegthumbnailer => vec![
            s("-i"),
            src.into(),
            s("-o"),
            out.into(),
            s("-s"),
            s(&size),
            s("-q"),
            s("8"),
        ],
        // Une vidéo : l'image la plus parlante des premières (`thumbnail`) ;
        // un son : sa pochette, premier flux image.
        Tool::Ffmpeg => {
            let mut v = vec![s("-y"), s("-v"), s("error")];
            // Placé avant `-i` : recherche rapide par les images clés.
            if let Some(t) = at {
                v.extend([s("-ss"), s(&format!("{:.3}", t.as_secs_f64()))]);
            }
            v.extend([
                s("-i"),
                src.into(),
                s("-an"),
                s("-vf"),
                s(&format!("thumbnail,scale='min({size},iw)':-2")),
                s("-frames:v"),
                s("1"),
                out.into(),
            ]);
            v
        }
        Tool::Ffprobe => ffprobe_args(src),
    };
    (tool.program().to_string(), args)
}

/// Lance un outil et attend sa fin au plus `limit` ; au-delà, il est tué.
/// Rend sa sortie standard s'il a réussi.
pub fn run_tool(prog: &str, args: &[std::ffi::OsString], limit: Duration) -> Option<String> {
    run_tool_tant_que(prog, args, limit, &|| true)
}

/// [`run_tool`], abandonné dès que `garder` devient faux (aperçu quitté,
/// autre fichier demandé). L'outil est lancé dans son propre groupe de
/// processus, tué en entier : LibreOffice (`soffice`, un script) laisse
/// sinon `soffice.bin` derrière lui.
pub fn run_tool_tant_que(
    prog: &str,
    args: &[std::ffi::OsString],
    limit: Duration,
    garder: &dyn Fn() -> bool,
) -> Option<String> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let group = child.id() as i32;
    // La sortie est lue à part : un tuyau plein bloquerait l'outil.
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let end = Instant::now() + limit;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if Instant::now() < end && garder() => {
                std::thread::sleep(Duration::from_millis(30))
            }
            _ => {
                // SAFETY : signal envoyé au groupe que l'outil mène seul.
                unsafe {
                    libc::kill(-group, libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    // Le groupe aussi, l'outil fini : un descendant qui garderait la sortie
    // ouverte bloquerait la lecture.
    if !ok {
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
    }
    let s = reader.join().unwrap_or_default();
    ok.then_some(s)
}

/// Vrai si `after` est `before` avec une seule espace insérée (à n'importe
/// quelle place) : la barre d'espace tapée dans le champ de `:f`.
pub fn one_space_inserted(before: &str, after: &str) -> bool {
    if after.len() != before.len() + 1 {
        return false;
    }
    let i = before
        .bytes()
        .zip(after.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(before.len());
    after.as_bytes()[i] == b' ' && after[..i] == before[..i] && after[i + 1..] == before[i..]
}

/// Identifiant (`.desktop` retiré) de l'application qui ouvre `mime` par
/// défaut, d'après la chaîne de la spécification MIME Applications — la
/// copie de hyprdesk d'abord (MLG-383). À appeler hors du fil de
/// l'interface.
pub fn default_app(mime: &str) -> Option<String> {
    crate::launch::default_app(mime)
}

/// Vignettes gardées au plus dans le cache.
pub const CACHE_KEEP: usize = 400;

/// Entrées d'un cache à retirer pour n'en garder que `keep`, les plus
/// récemment écrites.
pub fn stale_entries(mut entries: Vec<(PathBuf, SystemTime)>, keep: usize) -> Vec<PathBuf> {
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    entries.into_iter().skip(keep).map(|(p, _)| p).collect()
}

/// Ramène le cache des vignettes à [`CACHE_KEEP`] fichiers.
pub fn prune_cache(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let entries: Vec<(PathBuf, SystemTime)> = rd
        .flatten()
        .filter_map(|e| {
            let t = e.metadata().ok()?.modified().ok()?;
            Some((e.path(), t))
        })
        .collect();
    if entries.len() <= CACHE_KEEP {
        return;
    }
    for p in stale_entries(entries, CACHE_KEEP) {
        let _ = std::fs::remove_file(p);
    }
}

/// Fichier de cache de la vignette d'un chemin : le nom change avec la date
/// et la taille du fichier, une vignette périmée n'est jamais reprise.
pub fn cache_file(dir: &Path, src: &Path, mtime: i64, size: u64) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // Révision des vignettes : 2, vidéo prise au dixième de sa durée.
    CACHE_REV.hash(&mut h);
    src.hash(&mut h);
    mtime.hash(&mut h);
    size.hash(&mut h);
    dir.join(format!("{:016x}.png", h.finish()))
}

/// Révision des vignettes en cache : la changer écarte les anciennes.
const CACHE_REV: u32 = 2;

/// Dossier des vignettes du Coup d'œil.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")
        })
        .join("hyprdesk/quicklook")
}

// Pages HTML (MLG-436) : la page rendue par Firefox sans interface, en une
// capture de toute sa hauteur. Firefox seul : Chromium et Brave sans
// interface ne rendent pas sur un profil neuf, et ne savent pas capturer
// toute la page ; une vue web demanderait WebKitGTK et ses crates (plan
// MLG-436).

/// Programme qui rend les pages HTML.
pub const PAGE_TOOL: &str = "firefox";
/// Largeur de la page rendue, en pixels CSS (une fenêtre de bureau étroite).
pub const PAGE_WIDTH: u32 = 1024;
/// Hauteur au-delà de laquelle la page n'est rendue que jusque-là : une page
/// sans fin ne remplit pas la mémoire.
pub const PAGE_MAX_H: u32 = 12_000;

/// Vrai si le chemin est une page HTML, d'après son nom ou son type MIME.
pub fn is_html(name: &str, mime: Option<&str>) -> bool {
    matches!(extension(name).as_str(), "html" | "htm" | "xhtml" | "shtml")
        || matches!(mime, Some("text/html" | "application/xhtml+xml"))
}

/// Réglages (`user.js`) du profil de Firefox qui rend les pages : JavaScript
/// coupé ; tout le réseau envoyé vers un mandataire mort (`127.0.0.1:9`),
/// boucle locale comprise, sans repli direct ; les services qui joignent
/// Internet d'eux-mêmes coupés. Mesuré sous `strace` : aucune connexion
/// hors du mandataire mort (plan MLG-436).
pub fn page_prefs() -> &'static str {
    concat!(
        "// Écrit par hyprdesk (Coup d'œil) à chaque rendu : ne pas modifier.\n",
        "user_pref(\"javascript.enabled\", false);\n",
        "user_pref(\"network.proxy.type\", 1);\n",
        "user_pref(\"network.proxy.socks\", \"127.0.0.1\");\n",
        "user_pref(\"network.proxy.socks_port\", 9);\n",
        "user_pref(\"network.proxy.socks_remote_dns\", true);\n",
        "user_pref(\"network.proxy.allow_hijacking_localhost\", true);\n",
        "user_pref(\"network.proxy.no_proxies_on\", \"\");\n",
        "user_pref(\"network.proxy.failover_direct\", false);\n",
        "user_pref(\"network.proxy.allow_bypass\", false);\n",
        "user_pref(\"network.dns.disablePrefetch\", true);\n",
        "user_pref(\"network.prefetch-next\", false);\n",
        "user_pref(\"network.predictor.enabled\", false);\n",
        "user_pref(\"network.http.speculative-parallel-limit\", 0);\n",
        "user_pref(\"network.http.http3.enable\", false);\n",
        "user_pref(\"network.trr.mode\", 5);\n",
        "user_pref(\"network.captive-portal-service.enabled\", false);\n",
        "user_pref(\"network.connectivity-service.enabled\", false);\n",
        "user_pref(\"media.peerconnection.enabled\", false);\n",
        "user_pref(\"geo.enabled\", false);\n",
        "user_pref(\"browser.safebrowsing.malware.enabled\", false);\n",
        "user_pref(\"browser.safebrowsing.phishing.enabled\", false);\n",
        "user_pref(\"browser.safebrowsing.downloads.enabled\", false);\n",
        "user_pref(\"browser.safebrowsing.update.enabled\", false);\n",
        "user_pref(\"services.settings.server\", \"http://127.0.0.1:9/\");\n",
        "user_pref(\"app.normandy.enabled\", false);\n",
        "user_pref(\"app.update.enabled\", false);\n",
        "user_pref(\"extensions.update.enabled\", false);\n",
        "user_pref(\"extensions.getAddons.cache.enabled\", false);\n",
        "user_pref(\"browser.region.update.enabled\", false);\n",
        "user_pref(\"browser.region.network.url\", \"\");\n",
        "user_pref(\"browser.shell.checkDefaultBrowser\", false);\n",
        "user_pref(\"browser.ping-centre.telemetry\", false);\n",
        "user_pref(\"datareporting.policy.dataSubmissionEnabled\", false);\n",
        "user_pref(\"datareporting.healthreport.uploadEnabled\", false);\n",
        "user_pref(\"toolkit.telemetry.enabled\", false);\n",
        "user_pref(\"toolkit.telemetry.unified\", false);\n",
    )
}

/// Commande de Firefox qui écrit la capture de `src` dans `out` (PNG), avec
/// le profil `profile` : toute la page (`limit` vide), ou ses `limit`
/// premiers pixels.
pub fn page_command(
    src: &Path,
    out: &Path,
    profile: &Path,
    limit: Option<u32>,
) -> (String, Vec<std::ffi::OsString>) {
    use std::ffi::OsString;
    let size = match limit {
        Some(h) => format!("{PAGE_WIDTH},{h}"),
        None => PAGE_WIDTH.to_string(),
    };
    let url = file_url(src);
    let args = vec![
        OsString::from("--headless"),
        OsString::from("--no-remote"),
        OsString::from("--profile"),
        profile.into(),
        OsString::from("--window-size"),
        OsString::from(size),
        OsString::from("--screenshot"),
        out.into(),
        OsString::from(url),
    ];
    (PAGE_TOOL.to_string(), args)
}

/// URL `file://` d'un chemin, octets hors des caractères sûrs encodés
/// (espaces, apostrophes, accents) : Firefox la lit telle quelle.
pub fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut url = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Capture d'une page de cette hauteur : bornée (le début seul est montré).
pub fn page_truncated(height: u32) -> bool {
    height >= PAGE_MAX_H
}

/// Fichier de cache de la capture d'une page : à côté des vignettes, dans le
/// même cache borné, sous un nom à part.
pub fn page_cache_file(dir: &Path, src: &Path, mtime: i64, size: u64) -> PathBuf {
    let f = cache_file(dir, src, mtime, size);
    let name = f
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    f.with_file_name(format!("page-{name}"))
}

/// Profil de Firefox propre au Coup d'œil, hors du cache des vignettes (qui
/// ne garde que des fichiers).
pub fn page_profile_dir() -> PathBuf {
    cache_dir().with_file_name("quicklook-page-profile")
}

/// Ce que la carte annonce d'une page HTML quand Firefox manque : la source
/// colorée est montrée à la place.
pub fn page_missing_note(present: impl Fn(&str) -> bool) -> Option<String> {
    (!present(PAGE_TOOL))
        .then(|| crate::i18n::tr("Rendu de la page indisponible : installer Firefox.").to_string())
}

// Pages d'un PDF (MLG-416) : les premières, l'une sous l'autre, qui
// défilent ; un document de bureautique y passe après sa conversion en PDF
// par LibreOffice.

/// Pages d'un PDF montrées au plus (chacune à [`THUMB_SIZE`] de côté : une
/// dizaine de Mo en mémoire).
pub const PAGES_MAX: u32 = 10;

/// Commande de `pdftoppm` qui écrit les [`PAGES_MAX`] premières pages de
/// `pdf` sous `prefix-<n>.png`.
pub fn pages_command(pdf: &Path, prefix: &Path) -> (String, Vec<std::ffi::OsString>) {
    use std::ffi::OsString;
    let s = |x: &str| OsString::from(x);
    let args = vec![
        s("-png"),
        s("-f"),
        s("1"),
        s("-l"),
        s(&PAGES_MAX.to_string()),
        s("-scale-to"),
        s(&THUMB_SIZE.to_string()),
        pdf.into(),
        prefix.into(),
    ];
    (Tool::Pdftoppm.program().to_string(), args)
}

/// Les pages écrites par [`pages_command`] (`<prefix>-<n>.png`, `n` sans
/// zéros ou avec, selon le nombre de pages), dans l'ordre des pages ; les
/// autres noms écartés.
pub fn page_order(names: &[String], prefix: &str) -> Vec<String> {
    let mut v: Vec<(u32, String)> = names
        .iter()
        .filter_map(|n| {
            let num = n
                .strip_prefix(prefix)?
                .strip_prefix('-')?
                .strip_suffix(".png")?;
            Some((num.parse().ok()?, n.clone()))
        })
        .collect();
    v.sort();
    v.into_iter().map(|(_, n)| n).collect()
}

/// Nombre de pages d'un PDF, d'après la sortie de `pdfinfo`.
pub fn parse_pdfinfo_pages(out: &str) -> Option<u32> {
    out.lines()
        .find_map(|l| l.strip_prefix("Pages:"))
        .and_then(|n| n.trim().parse().ok())
}

/// Fichier de cache de la page `n` (dès 1) d'un PDF ou d'un document : le
/// nom change avec la date et la taille du fichier.
pub fn pages_cache_file(dir: &Path, src: &Path, mtime: i64, size: u64, n: u32) -> PathBuf {
    let f = cache_file(dir, src, mtime, size);
    let stem = f
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    f.with_file_name(format!("pages-{stem}-{n:02}.png"))
}

/// Ce que la carte dit d'un PDF plus long que les pages montrées.
pub fn pages_more_note(total: Option<u32>, shown: usize) -> Option<String> {
    let total = total?;
    (total as usize > shown).then(|| {
        crate::tr!(
            "Document de {total} pages : les {shown} premières sont montrées.",
            total = total,
            shown = shown
        )
    })
}

/// Programme qui convertit les documents de bureautique.
pub const OFFICE_TOOL: &str = "soffice";
/// Temps laissé à LibreOffice pour convertir un document.
pub const OFFICE_LIMIT: Duration = Duration::from_secs(45);

/// Extensions des documents de bureautique que LibreOffice convertit.
const OFFICE_EXT: &[&str] = &[
    // Texte (`.dot` est aussi Graphviz : laissé au texte)
    "doc", "docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "wpd",
    // Classeurs
    "xls", "xlsx", "xlsm", "xlsb", "xlt", "xltx", "ods", "ots", "fods",
    // Présentations (`.pot` est aussi gettext, `.key` une clé : laissés)
    "ppt", "pptx", "pptm", "pps", "ppsx", "potx", "odp", "otp", "fodp", // Dessins
    "odg", "otg", "fodg",
];

/// Vrai si le type MIME est celui d'un document de bureautique.
fn is_office_mime(mime: &str) -> bool {
    mime.starts_with("application/vnd.oasis.opendocument.")
        || mime.starts_with("application/vnd.openxmlformats-officedocument.")
        || mime.starts_with("application/vnd.ms-excel")
        || mime.starts_with("application/vnd.ms-powerpoint")
        || mime.starts_with("application/vnd.ms-word")
        || matches!(
            mime,
            "application/msword" | "application/rtf" | "text/rtf" | "application/vnd.wordperfect"
        )
}

/// Commande de LibreOffice qui convertit `src` en PDF dans `outdir`
/// (`<nom sans extension>.pdf`), sur le profil `profile`, à part de celui
/// de l'utilisateur : un LibreOffice ouvert n'est ni joint ni gêné (sur le
/// même profil, la conversion lui serait passée).
pub fn office_command(
    src: &Path,
    outdir: &Path,
    profile: &Path,
) -> (String, Vec<std::ffi::OsString>) {
    use std::ffi::OsString;
    let s = |x: &str| OsString::from(x);
    let args = vec![
        s(&format!("-env:UserInstallation={}", file_url(profile))),
        s("--headless"),
        s("--invisible"),
        s("--norestore"),
        s("--nologo"),
        s("--nodefault"),
        s("--nolockcheck"),
        s("--convert-to"),
        s("pdf"),
        s("--outdir"),
        outdir.into(),
        src.into(),
    ];
    (OFFICE_TOOL.to_string(), args)
}

/// Nom du PDF que LibreOffice écrit pour `src` : son nom, extension
/// remplacée par `.pdf`.
pub fn office_output(outdir: &Path, src: &Path) -> PathBuf {
    let stem = src.file_stem().unwrap_or(src.as_os_str());
    let mut name = stem.to_os_string();
    name.push(".pdf");
    outdir.join(name)
}

/// Fichier de cache du PDF converti d'un document.
pub fn office_cache_file(dir: &Path, src: &Path, mtime: i64, size: u64) -> PathBuf {
    let f = cache_file(dir, src, mtime, size);
    let stem = f
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    f.with_file_name(format!("office-{stem}.pdf"))
}

/// Profil LibreOffice propre au Coup d'œil, et dossier de travail de ses
/// conversions (hors du cache des vignettes, qui ne garde que des fichiers).
pub fn office_profile_dir() -> PathBuf {
    cache_dir().with_file_name("quicklook-office-profile")
}

pub fn office_work_dir() -> PathBuf {
    cache_dir().with_file_name("quicklook-office-work")
}

/// Ce que la carte annonce d'un document quand un outil manque : la fiche
/// est montrée, avec l'outil à installer.
pub fn office_missing_note(present: impl Fn(&str) -> bool) -> Option<String> {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    if !present(OFFICE_TOOL) {
        Some(tr(
            "Aperçu du document indisponible : installer LibreOffice (soffice).",
        ))
    } else if !present(Tool::Pdftoppm.program()) {
        Some(tr(
            "Aperçu de la page indisponible : installer poppler (pdftoppm).",
        ))
    } else {
        None
    }
}

/// Applications qui ouvrent `mime` (« Ouvrir avec… ») : celles qui le
/// déclarent, celles de `text/plain` pour un autre texte, celles d'un motif
/// `<média>/*` ; l'application par défaut en tête, les autres par nom ; les
/// absentes du système écartées.
pub fn apps_for<'a>(
    mime: &str,
    apps: &'a [crate::launch::AppInfo],
    default_id: Option<&str>,
) -> Vec<&'a crate::launch::AppInfo> {
    let media = mime.split_once('/').map(|(m, _)| m).unwrap_or(mime);
    let wildcard = format!("{media}/*");
    let text = media == "text" || mime == "application/json" || mime == "application/xml";
    let mut v: Vec<&crate::launch::AppInfo> = apps
        .iter()
        .filter(|a| a.available)
        .filter(|a| {
            a.mime_types
                .iter()
                .any(|m| m == mime || *m == wildcard || (text && m == "text/plain"))
        })
        .collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v.dedup_by(|a, b| a.id == b.id);
    if let Some(d) = default_id.map(|d| d.trim_end_matches(".desktop"))
        && let Some(i) = v.iter().position(|a| a.id == d)
    {
        let a = v.remove(i);
        v.insert(0, a);
    }
    v
}

/// Ligne `Exec` d'une application avec le fichier : `%f %F %u %U` remplacés
/// par le chemin (une URI `file://` pour `%u %U`), les autres codes retirés ;
/// sans code de fichier, le chemin est ajouté à la fin. Prête pour `sh -c`.
pub fn exec_with(exec: &str, path: &Path) -> String {
    let q = crate::launch::sh_quote(&path.to_string_lossy());
    let uri = crate::launch::sh_quote(&format!("file://{}", path.to_string_lossy()));
    let mut used = false;
    // Mot à mot : un chemin à espaces reste entier.
    let mut words: Vec<String> = Vec::new();
    for w in exec.split_whitespace() {
        let mut out = String::with_capacity(w.len());
        let mut chars = w.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('%') => out.push('%'),
                Some('f' | 'F') if !used => {
                    out.push_str(&q);
                    used = true;
                }
                Some('u' | 'U') if !used => {
                    out.push_str(&uri);
                    used = true;
                }
                _ => {}
            }
        }
        if !out.is_empty() {
            words.push(out);
        }
    }
    if !used {
        words.push(q);
    }
    words.join(" ")
}

/// Rang du voisin dans une liste de `len` chemins : `delta` pas, borné aux
/// extrémités (pas de tour complet, comme le Finder).
pub fn neighbor(len: usize, cur: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let to = cur as isize + delta;
    to.clamp(0, len as isize - 1) as usize
}

/// Durée en deçà de laquelle l'indicateur de rendu ne paraît pas : un
/// fichier rapide passe sans clignotement (MLG-435).
pub const RENDU_SEUIL: Duration = Duration::from_millis(150);
/// Durée au-delà de laquelle un rendu est abandonné : la fiche du fichier
/// paraît, avec la raison. Au-dessus de deux appels d'outil bornés
/// (`ffprobe` puis la vignette, 8 s chacun).
pub const RENDU_DÉLAI: Duration = Duration::from_secs(20);
/// Délai d'un document de bureautique : LibreOffice démarre (1,5 s sur un
/// profil neuf, 0,7 s ensuite, mesuré), puis convertit ; un gros classeur
/// ou une présentation chargée prend bien plus. Au-dessus de la conversion
/// bornée ([`OFFICE_LIMIT`]) suivie des pages (`pdftoppm`).
pub const RENDU_DÉLAI_OFFICE: Duration = Duration::from_secs(60);

/// Le fichier se lit, d'après son nom (MLG-437) : un son ou une vidéo
/// (extensions de l'index `:f`). Les autres se décident au type lu.
pub fn se_lit(name: &str) -> bool {
    use crate::fileindex::index::{CAT_AUDIO, CAT_VIDEOS, categorie_de};
    matches!(categorie_de(name), CAT_VIDEOS | CAT_AUDIO)
}

/// Ce qui se passe pendant un rendu, dit par l'indicateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Étape {
    /// Lecture du fichier : image, texte, dossier.
    Chargement,
    /// Passage par un outil : pages d'un PDF, vignette d'une vidéo.
    Conversion,
    /// Conversion d'un document par LibreOffice, plus lente (MLG-416) : un
    /// délai plus long ([`RENDU_DÉLAI_OFFICE`]).
    Bureautique,
}

impl Étape {
    /// L'étape d'après le nom seul, sans lire le fichier (fil de
    /// l'interface) : un PDF ou une vidéo (extensions de l'index `:f`)
    /// passent par un outil.
    pub fn de(name: &str) -> Étape {
        use crate::fileindex::index::{CAT_VIDEOS, categorie_de};
        match kind_of(name, None, false) {
            Some(Kind::Pdf) => Étape::Conversion,
            Some(Kind::Office) => Étape::Bureautique,
            // Une page HTML passe par Firefox (MLG-436).
            _ if is_html(name, None) => Étape::Conversion,
            _ if categorie_de(name) == CAT_VIDEOS => Étape::Conversion,
            _ => Étape::Chargement,
        }
    }

    /// Durée au-delà de laquelle un rendu de cette étape est abandonné.
    pub fn délai(self) -> Duration {
        match self {
            Étape::Bureautique => RENDU_DÉLAI_OFFICE,
            _ => RENDU_DÉLAI,
        }
    }
}

/// Un rendu demandé : son numéro, son début et son étape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rendu {
    pub numéro: u64,
    pub début: Instant,
    pub étape: Étape,
}

impl Rendu {
    /// L'indicateur paraît : le rendu dure depuis [`RENDU_SEUIL`].
    pub fn visible(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.début) >= RENDU_SEUIL
    }

    /// Le rendu dure depuis le délai de son étape ([`Étape::délai`]) : à
    /// abandonner.
    pub fn dépassé(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.début) >= self.étape.délai()
    }
}

/// Les rendus d'une carte : chaque demande prend un numéro nouveau, seul le
/// dernier est attendu. Un résultat d'un autre numéro est périmé (un autre
/// fichier a été demandé, ou le rendu a été abandonné) et ignoré.
#[derive(Debug, Clone, Default)]
pub struct Rendus {
    dernier: u64,
    pub en_cours: Option<Rendu>,
}

impl Rendus {
    /// Un rendu commence ; le précédent, s'il courait, est abandonné.
    pub fn commence(&mut self, étape: Étape, now: Instant) -> u64 {
        self.dernier += 1;
        self.en_cours = Some(Rendu {
            numéro: self.dernier,
            début: now,
            étape,
        });
        self.dernier
    }

    /// Le résultat du rendu `numéro` arrive : vrai s'il est attendu (le
    /// rendu est alors fini), faux s'il est périmé.
    pub fn termine(&mut self, numéro: u64) -> bool {
        if self.en_cours.is_some_and(|r| r.numéro == numéro) {
            self.en_cours = None;
            true
        } else {
            false
        }
    }

    /// Le rendu en cours, s'il a passé [`RENDU_DÉLAI`] : abandonné (son
    /// résultat sera ignoré) et rendu à l'appelant, qui montre la fiche.
    pub fn abandonne_si_dépassé(&mut self, now: Instant) -> Option<Rendu> {
        if self.en_cours.is_some_and(|r| r.dépassé(now)) {
            self.en_cours.take()
        } else {
            None
        }
    }

    /// L'indicateur à montrer maintenant : le rendu en cours, passé le seuil.
    pub fn indicateur(&self, now: Instant) -> Option<Rendu> {
        self.en_cours.filter(|r| r.visible(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MLG-437 : sons et vidéos se lisent d'après leur nom.
    #[test]
    fn se_lit_d_apres_le_nom() {
        for n in ["film.mkv", "Clip.MP4", "son.mp3", "voix.opus", "a.flac"] {
            assert!(se_lit(n), "{n}");
        }
        for n in ["notes.txt", "photo.jpg", "rapport.pdf", "sans-extension"] {
            assert!(!se_lit(n), "{n}");
        }
    }

    /// MLG-435 : l'indicateur ne paraît qu'après le seuil ; un résultat
    /// périmé (autre fichier demandé, rendu abandonné) est ignoré ; un rendu
    /// trop long est abandonné.
    #[test]
    fn indicateur_de_rendu() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut r = Rendus::default();
        assert_eq!(r.indicateur(t0), None);
        let a = r.commence(Étape::de("rapport.pdf"), t0);
        assert_eq!(r.en_cours.unwrap().étape, Étape::Conversion);
        // Avant le seuil : rien ; à 150 ms : l'indicateur.
        assert_eq!(r.indicateur(ms(149)), None);
        assert_eq!(r.indicateur(ms(150)).map(|x| x.numéro), Some(a));
        // Un autre fichier : le premier résultat, arrivé ensuite, est périmé.
        let b = r.commence(Étape::de("note.txt"), ms(200));
        assert_eq!(r.en_cours.unwrap().étape, Étape::Chargement);
        assert_ne!(a, b);
        assert!(!r.termine(a));
        assert!(r.en_cours.is_some());
        // Le seuil compte depuis le début du nouveau rendu.
        assert_eq!(r.indicateur(ms(300)), None);
        assert!(r.termine(b));
        assert_eq!(r.en_cours, None);
        assert!(!r.termine(b));
        // Délai dépassé : abandonné, et son résultat ignoré ensuite.
        let c = r.commence(Étape::de("film.mkv"), ms(1000));
        assert_eq!(r.en_cours.unwrap().étape, Étape::Conversion);
        assert_eq!(r.abandonne_si_dépassé(ms(1000) + RENDU_DÉLAI / 2), None);
        let gone = r.abandonne_si_dépassé(ms(1000) + RENDU_DÉLAI);
        assert_eq!(gone.map(|x| x.numéro), Some(c));
        assert!(!r.termine(c));
        assert_eq!(r.indicateur(ms(1000) + RENDU_DÉLAI), None);
    }

    #[test]
    fn type_d_apres_le_nom_puis_le_mime() {
        assert_eq!(
            kind_of("a.rs", None, false),
            Some(Kind::Text(Syntax::CLike))
        );
        assert_eq!(kind_of("x", None, true), Some(Kind::Dir));
        assert_eq!(
            kind_of("Photo.JPG", None, false),
            Some(Kind::Image { animated: false })
        );
        assert_eq!(
            kind_of("chat.gif", None, false),
            Some(Kind::Image { animated: true })
        );
        assert_eq!(kind_of("logo.svg", None, false), Some(Kind::Vector));
        assert_eq!(kind_of("doc.pdf", None, false), Some(Kind::Pdf));
        assert_eq!(
            kind_of("film.mkv", Some("video/x-matroska"), false),
            Some(Kind::Video)
        );
        assert_eq!(
            kind_of("son.flac", Some("audio/flac"), false),
            Some(Kind::Audio)
        );
        assert_eq!(
            kind_of("x.conf", Some("text/plain"), false),
            Some(Kind::Text(Syntax::Hash))
        );
        assert_eq!(
            kind_of("data", Some("application/json"), false),
            Some(Kind::Text(Syntax::Plain))
        );
        assert_eq!(
            kind_of("a.zip", Some("application/zip"), false),
            Some(Kind::Other)
        );
        assert_eq!(
            kind_of("page", Some("text/html"), false),
            Some(Kind::Text(Syntax::Markup))
        );
        // Ni nom ni type connus : au contenu de décider.
        assert_eq!(kind_of("LISEZMOI", None, false), None);
        assert_eq!(kind_of(".bashrc", None, false), None);
    }

    #[test]
    fn contenu_inconnu_lu_au_debut() {
        assert_eq!(sniff(b"Bonjour\nle monde\n"), Kind::Text(Syntax::Plain));
        assert_eq!(sniff(b"\x7fELF\x02\x01\x00\x00"), Kind::Other);
        assert_eq!(sniff(b""), Kind::Other);
        // UTF-8 coupé en fin de tampon : encore du texte.
        assert_eq!(
            sniff("œil".as_bytes()[..2].as_ref()),
            Kind::Text(Syntax::Plain)
        );
    }

    #[test]
    fn lignes_bornees_et_suite_signalee() {
        let txt: String = (1..=5).map(|i| format!("ligne {i}\n")).collect();
        let (l, more) = text_lines(txt.as_bytes(), 3).unwrap();
        assert_eq!(l, vec!["ligne 1", "ligne 2", "ligne 3"]);
        assert!(more);
        let (l, more) = text_lines(b"a\tb\n\nc", 10).unwrap();
        assert_eq!(l, vec!["a    b", "", "c"]);
        assert!(!more);
        let long = "x".repeat(LINE_CHARS + 10);
        let (l, _) = text_lines(long.as_bytes(), 1).unwrap();
        assert_eq!(l[0].chars().count(), LINE_CHARS);
        assert!(l[0].ends_with('…'));
        assert!(text_lines(b"a\0b", 1).is_none());
    }

    #[test]
    fn lecture_d_un_texte_long() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-ql-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("long.txt");
        let txt: String = (0..500).map(|i| format!("{i}\n")).collect();
        std::fs::write(&f, txt).unwrap();
        let (l, more) = read_text(&f).unwrap();
        assert_eq!(l.len(), TEXT_LINES);
        assert_eq!(l[0], "0");
        assert!(more);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn toks(line: &str, s: Syntax) -> Vec<(Tok, String)> {
        let mut b = false;
        highlight(line, s, &mut b)
    }

    #[test]
    fn coloration_simple() {
        use Tok::*;
        assert_eq!(
            toks("let n = 42; // réponse", Syntax::CLike),
            vec![
                (Keyword, "let".into()),
                (Plain, " n = ".into()),
                (Number, "42".into()),
                (Plain, "; ".into()),
                (Comment, "// réponse".into()),
            ]
        );
        assert_eq!(
            toks(r#"print("a \"b\"") # fin"#, Syntax::Hash),
            vec![
                (Plain, "print(".into()),
                (Str, r#""a \"b\"""#.into()),
                (Plain, ") ".into()),
                (Comment, "# fin".into()),
            ]
        );
        // `$#` et `a#b` ne sont pas des commentaires.
        assert!(
            toks("echo $# a#b", Syntax::Hash)
                .iter()
                .all(|(t, _)| *t != Comment)
        );
        // Apostrophe dans un mot : pas de chaîne.
        assert!(
            toks("fn f<'a>(x: &'a str)", Syntax::CLike)
                .iter()
                .all(|(t, _)| *t != Str)
        );
        // Un caractère, lui, en est une.
        assert!(toks("let c = 'x';", Syntax::CLike).contains(&(Str, "'x'".into())));
        assert!(toks(r"let c = '\n';", Syntax::CLike).contains(&(Str, r"'\n'".into())));
        // Un identifiant qui contient des chiffres n'est pas un nombre.
        assert_eq!(toks("x1", Syntax::CLike), vec![(Plain, "x1".into())]);
        // Texte brut : un seul morceau.
        assert_eq!(toks("if 1", Syntax::Plain), vec![(Plain, "if 1".into())]);
        // Texte non ASCII conservé tel quel.
        let joined: String = toks("« œil » = 'é'", Syntax::Dash)
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        assert_eq!(joined, "« œil » = 'é'");
    }

    #[test]
    fn commentaire_de_bloc_sur_plusieurs_lignes() {
        let mut b = false;
        let l1 = highlight("a /* début", Syntax::CLike, &mut b);
        assert!(b);
        assert_eq!(l1.last().unwrap().0, Tok::Comment);
        let l2 = highlight("milieu", Syntax::CLike, &mut b);
        assert_eq!(l2, vec![(Tok::Comment, "milieu".into())]);
        let l3 = highlight("fin */ return", Syntax::CLike, &mut b);
        assert!(!b);
        assert_eq!(l3[0], (Tok::Comment, "fin */".into()));
        assert_eq!(l3.last().unwrap(), &(Tok::Keyword, "return".into()));
        let mut b = false;
        let m = highlight("<p><!-- x --></p>", Syntax::Markup, &mut b);
        assert!(!b);
        assert!(m.contains(&(Tok::Comment, "<!-- x -->".into())));
    }

    #[test]
    fn dossier_compte_et_borne() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-ql-dir-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join("a"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("sous/b"), [0u8; 5]).unwrap();
        let far = Instant::now() + Duration::from_secs(10);
        let st = dir_stats(&dir, 1000, far);
        assert_eq!(
            st,
            DirStats {
                items: 2,
                size: 15,
                complete: true
            }
        );
        // Budget épuisé : la taille est un minimum.
        for i in 0..5 {
            std::fs::write(dir.join(format!("sous/c{i}")), [0u8; 1]).unwrap();
        }
        assert!(!dir_stats(&dir, 3, far).complete);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!dir_stats(&dir, 10, far).complete);
    }

    #[test]
    fn sortie_de_ffprobe() {
        let json = r#"{
          "streams": [
            {"codec_type": "audio", "tags": {"TITLE": "Titre du flux"}},
            {"codec_type": "video", "width": 600, "height": 600,
             "disposition": {"attached_pic": 1}}
          ],
          "format": {"duration": "187.4", "tags": {"title": "Clair de lune",
                     "ARTIST": "Debussy", "album": " Suite "}}
        }"#;
        let i = parse_ffprobe(json).unwrap();
        assert_eq!(i.title.as_deref(), Some("Clair de lune"));
        assert_eq!(i.artist.as_deref(), Some("Debussy"));
        assert_eq!(i.album.as_deref(), Some("Suite"));
        assert!(i.cover);
        assert_eq!(i.size, None);
        assert_eq!(format_duration(i.duration.unwrap()), "3:07");
        let v = r#"{"streams":[{"codec_type":"video","width":1920,"height":1080,
                    "disposition":{"attached_pic":0}}],"format":{"duration":"N/A"}}"#;
        let i = parse_ffprobe(v).unwrap();
        assert_eq!(i.size, Some((1920, 1080)));
        assert_eq!(i.duration, None);
        assert!(!i.cover);
        assert!(parse_ffprobe("pas du json").is_none());
    }

    /// MLG-437 : forme d'onde d'un son sans pochette.
    #[test]
    fn forme_d_onde() {
        let a = onde_args(Path::new("/s.flac"), Path::new("/c/x.pcm"));
        let a: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert_eq!(a[..5], ["-y", "-v", "error", "-i", "/s.flac"]);
        assert!(a.windows(2).any(|w| w == ["-ac", "1"]));
        assert!(a.windows(2).any(|w| w == ["-f", "u8"]));
        assert!(a.windows(2).any(|w| w == ["-t", "1800"]));
        assert_eq!(a.last().map(String::as_str), Some("/c/x.pcm"));
        // Crêtes par tranche, rapportées à la plus haute.
        let mut é = vec![128u8; 400];
        é[10] = 128 + 64; // tranche 0 : moitié de la plus haute
        é[150] = 0; // tranche 1 : la plus haute (128)
        é[399] = 128 - 32; // tranche 3 : un quart
        let c = crêtes(&é, 4);
        assert_eq!(c, [0.5, 1.0, 0.0, 0.25]);
        // Silence, vide, moins d'échantillons que de barres.
        assert_eq!(crêtes(&[128; 50], 4), [0.0; 4]);
        assert!(crêtes(&[], 4).is_empty());
        assert_eq!(crêtes(&[128, 255], 10).len(), 2);
        // Le cache relit ce qu'il garde, à 1/255 près.
        let relu = crêtes_des_octets(&crêtes_en_octets(&c));
        assert!(relu.iter().zip(&c).all(|(a, b)| (a - b).abs() < 0.01));
        let f = onde_cache_file(Path::new("/c"), Path::new("/s.flac"), 1, 2);
        assert_eq!(f.extension().and_then(|e| e.to_str()), Some("onde"));
        assert_ne!(f, cache_file(Path::new("/c"), Path::new("/s.flac"), 1, 2));
        // Barres jouées selon la position.
        assert_eq!(barres_jouées(120, 30.0, Some(60.0)), 60);
        assert_eq!(barres_jouées(120, 90.0, Some(60.0)), 120);
        assert_eq!(barres_jouées(120, 5.0, None), 0);
        assert_eq!(barres_jouées(120, f64::NAN, Some(60.0)), 0);
    }

    /// MLG-437 : un son montre sa pochette, sinon celle du lecteur, sinon
    /// sa forme d'onde, sinon l'icône.
    #[test]
    fn illustration_d_un_son() {
        assert_eq!(art_du_son(true, true, true), ArtSon::Pochette);
        assert_eq!(art_du_son(false, true, true), ArtSon::PochetteDuLecteur);
        assert_eq!(art_du_son(false, false, true), ArtSon::Onde);
        assert_eq!(art_du_son(false, false, false), ArtSon::Icône);
    }

    #[test]
    fn durees_lisibles() {
        assert_eq!(format_duration(Duration::from_secs(7)), "0:07");
        assert_eq!(format_duration(Duration::from_secs(3723)), "1:02:03");
        // Temps de lecture (MLG-437) : arrondi à la seconde inférieure, jamais
        // négatif ni illisible.
        assert_eq!(temps_de_lecture(4.97), "0:04");
        assert_eq!(temps_de_lecture(3723.2), "1:02:03");
        assert_eq!(temps_de_lecture(-1.0), "0:00");
        assert_eq!(temps_de_lecture(f64::NAN), "0:00");
    }

    #[test]
    fn outil_choisi_et_absence_annoncee() {
        let none = |_: &str| false;
        let all = |_: &str| true;
        let only_ffmpeg = |p: &str| p == "ffmpeg" || p == "ffprobe";
        assert_eq!(thumb_tool(Kind::Pdf, all), Some(Tool::Pdftoppm));
        assert_eq!(thumb_tool(Kind::Pdf, none), None);
        assert_eq!(thumb_tool(Kind::Video, all), Some(Tool::Ffmpegthumbnailer));
        assert_eq!(thumb_tool(Kind::Video, only_ffmpeg), Some(Tool::Ffmpeg));
        assert_eq!(thumb_tool(Kind::Audio, all), Some(Tool::Ffmpeg));
        assert_eq!(thumb_tool(Kind::Dir, all), None);
        assert!(missing_note(Kind::Pdf, none).unwrap().contains("pdftoppm"));
        assert!(missing_note(Kind::Pdf, all).is_none());
        assert!(missing_note(Kind::Video, only_ffmpeg).is_none());
        assert!(missing_note(Kind::Video, none).unwrap().contains("ffmpeg"));
        assert!(missing_note(Kind::Audio, none).unwrap().contains("ffprobe"));
        assert!(missing_note(Kind::Text(Syntax::Plain), none).is_none());
    }

    /// Un film commence au noir : sa vignette est prise au dixième de sa
    /// durée, bornée ; une vidéo courte ou de durée inconnue, au début.
    #[test]
    fn instant_de_la_vignette() {
        let s = Duration::from_secs;
        assert_eq!(video_seek(None), None);
        assert_eq!(video_seek(Some(s(6))), None);
        assert_eq!(video_seek(Some(s(60))), Some(s(6)));
        assert_eq!(video_seek(Some(s(5868))), Some(s(300)));
    }

    #[test]
    fn commandes_des_outils() {
        let src = Path::new("/d/a b.pdf");
        let out = Path::new("/c/1234.png");
        let (p, a) = thumb_command(Tool::Pdftoppm, src, out, None);
        assert_eq!(p, "pdftoppm");
        // pdftoppm ajoute « .png » au préfixe.
        assert_eq!(a.last().unwrap(), "/c/1234");
        assert!(a.iter().any(|x| x == "/d/a b.pdf"));
        let (p, a) = thumb_command(Tool::Ffmpegthumbnailer, src, out, None);
        assert_eq!(p, "ffmpegthumbnailer");
        assert!(a.windows(2).any(|w| w[0] == "-o" && w[1] == "/c/1234.png"));
        let (_, a) = thumb_command(Tool::Ffmpeg, src, out, None);
        assert_eq!(a.last().unwrap(), "/c/1234.png");
        assert!(a.iter().any(|x| x == "-y"));
        assert!(!a.iter().any(|x| x == "-ss"));
        // Une vidéo : l'instant passe avant l'entrée (recherche rapide).
        let (_, a) = thumb_command(Tool::Ffmpeg, src, out, Some(Duration::from_millis(586_800)));
        let ss = a.iter().position(|x| x == "-ss").unwrap();
        assert_eq!(a[ss + 1], "586.800");
        assert!(ss < a.iter().position(|x| x == "-i").unwrap());
        let (p, a) = thumb_command(Tool::Ffprobe, src, out, None);
        assert_eq!(p, "ffprobe");
        assert_eq!(a.last().unwrap(), "/d/a b.pdf");
    }

    #[test]
    fn outil_borne_dans_le_temps() {
        assert_eq!(
            run_tool(
                "sh",
                &["-c".into(), "printf ok".into()],
                Duration::from_secs(5)
            )
            .as_deref(),
            Some("ok")
        );
        assert!(
            run_tool(
                "sh",
                &["-c".into(), "exit 3".into()],
                Duration::from_secs(5)
            )
            .is_none()
        );
        let t = Instant::now();
        assert!(run_tool("sleep", &["5".into()], Duration::from_millis(200)).is_none());
        assert!(t.elapsed() < Duration::from_secs(3));
        assert!(run_tool("hyprdesk-outil-absent", &[], Duration::from_secs(1)).is_none());
    }

    #[test]
    fn cache_suit_la_date_et_la_taille() {
        let d = Path::new("/c");
        let a = cache_file(d, Path::new("/x.pdf"), 10, 5);
        assert_eq!(a, cache_file(d, Path::new("/x.pdf"), 10, 5));
        assert_ne!(a, cache_file(d, Path::new("/x.pdf"), 11, 5));
        assert_ne!(a, cache_file(d, Path::new("/x.pdf"), 10, 6));
        assert_ne!(a, cache_file(d, Path::new("/y.pdf"), 10, 5));
        assert_eq!(a.parent(), Some(d));
        assert_eq!(a.extension().unwrap(), "png");
    }

    #[test]
    fn espace_inseree() {
        assert!(one_space_inserted(":f note", ":f note "));
        assert!(one_space_inserted(":f note", ":f no te"));
        assert!(one_space_inserted(":f  a", ":f   a"));
        assert!(!one_space_inserted(":f note", ":f notes"));
        assert!(!one_space_inserted(":f note", ":f note  "));
        assert!(!one_space_inserted(":f note", ":f not"));
        assert!(!one_space_inserted(":f é", ":f é"));
        assert!(one_space_inserted(":f é", ":f é "));
    }

    #[test]
    fn cache_garde_les_plus_recentes() {
        let t = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let e = vec![
            (PathBuf::from("/c/a.png"), t(10)),
            (PathBuf::from("/c/b.png"), t(30)),
            (PathBuf::from("/c/c.png"), t(20)),
        ];
        assert_eq!(stale_entries(e.clone(), 2), vec![PathBuf::from("/c/a.png")]);
        assert!(stale_entries(e.clone(), 3).is_empty());
        assert_eq!(stale_entries(e, 0).len(), 3);
    }

    fn app(id: &str, name: &str, mimes: &[&str], available: bool) -> crate::launch::AppInfo {
        crate::launch::AppInfo {
            generic_name: None,
            keywords: Vec::new(),
            program: None,
            id: id.into(),
            name: name.into(),
            icon: None,
            wm_class: None,
            mime_types: mimes.iter().map(|s| s.to_string()).collect(),
            categories: vec![],
            available,
        }
    }

    #[test]
    fn applications_du_type() {
        let apps = vec![
            app(
                "org.gnome.Loupe",
                "Loupe",
                &["image/png", "image/jpeg"],
                true,
            ),
            app("gimp", "GIMP", &["image/*"], true),
            app("absente", "Absente", &["image/png"], false),
            app("gedit", "Éditeur", &["text/plain"], true),
            app("vlc", "VLC", &["video/mp4"], true),
        ];
        let ids =
            |v: Vec<&crate::launch::AppInfo>| v.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(apps_for("image/png", &apps, None)),
            vec!["gimp", "org.gnome.Loupe"]
        );
        assert_eq!(
            ids(apps_for(
                "image/png",
                &apps,
                Some("org.gnome.Loupe.desktop")
            )),
            vec!["org.gnome.Loupe", "gimp"]
        );
        // Un autre texte s'ouvre aussi avec les éditeurs de texte brut.
        assert_eq!(ids(apps_for("text/x-rust", &apps, None)), vec!["gedit"]);
        assert_eq!(
            ids(apps_for("application/json", &apps, None)),
            vec!["gedit"]
        );
        assert!(apps_for("application/zip", &apps, None).is_empty());
    }

    #[test]
    fn ligne_exec_avec_le_fichier() {
        let p = Path::new("/home/a/l'été.png");
        assert_eq!(
            exec_with("loupe %U", p),
            "loupe 'file:///home/a/l'\\''été.png'"
        );
        assert_eq!(
            exec_with("gimp-2.10 %f --new", p),
            "gimp-2.10 '/home/a/l'\\''été.png' --new"
        );
        assert_eq!(
            exec_with("vlc --started-from-file %i", Path::new("/a")),
            "vlc --started-from-file '/a'"
        );
        assert_eq!(exec_with("echo 100%%", Path::new("/a")), "echo 100% '/a'");
        // Un seul code de fichier est rempli.
        assert_eq!(exec_with("x %f %F", Path::new("/a")), "x '/a'");
        // Un chemin à espaces doubles reste entier.
        assert_eq!(exec_with("x  %f", Path::new("/a  b")), "x '/a  b'");
    }

    #[test]
    fn voisin_borne() {
        assert_eq!(neighbor(3, 0, -1), 0);
        assert_eq!(neighbor(3, 0, 1), 1);
        assert_eq!(neighbor(3, 2, 1), 2);
        assert_eq!(neighbor(0, 0, 1), 0);
    }

    #[test]
    fn page_html_d_apres_le_nom_ou_le_type() {
        assert!(is_html("index.html", None));
        assert!(is_html("Page.HTM", None));
        assert!(is_html("a.xhtml", None));
        assert!(is_html("page", Some("text/html")));
        assert!(is_html("page", Some("application/xhtml+xml")));
        assert!(!is_html("a.xml", Some("application/xml")));
        assert!(!is_html("html", None));
        assert!(!is_html("notes.md", Some("text/markdown")));
        // Le type d'aperçu reste le texte coloré : la source.
        assert_eq!(
            kind_of("index.html", None, false),
            Some(Kind::Text(Syntax::Markup))
        );
        // Firefox passe par une conversion.
        assert_eq!(Étape::de("index.html"), Étape::Conversion);
        assert_eq!(Étape::de("index.xml"), Étape::Chargement);
    }

    #[test]
    fn commande_de_la_page_entiere_puis_bornee() {
        let (prog, args) = page_command(
            Path::new("/d/a b.html"),
            Path::new("/c/o.png"),
            Path::new("/c/p"),
            None,
        );
        assert_eq!(prog, "firefox");
        let args: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "--headless",
                "--no-remote",
                "--profile",
                "/c/p",
                "--window-size",
                "1024",
                "--screenshot",
                "/c/o.png",
                "file:///d/a%20b.html",
            ]
        );
        assert_eq!(
            file_url(Path::new("/t/Coup d'œil.html")),
            "file:///t/Coup%20d%27%C5%93il.html"
        );
        let (_, args) = page_command(
            Path::new("/d/a.html"),
            Path::new("/c/o.png"),
            Path::new("/c/p"),
            Some(PAGE_MAX_H),
        );
        assert_eq!(args[5], "1024,12000");
        assert!(page_truncated(PAGE_MAX_H));
        assert!(!page_truncated(PAGE_MAX_H - 1));
    }

    #[test]
    fn profil_sans_javascript_ni_reseau() {
        let p = page_prefs();
        for pref in [
            "\"javascript.enabled\", false",
            "\"network.proxy.type\", 1",
            "\"network.proxy.socks\", \"127.0.0.1\"",
            "\"network.proxy.socks_port\", 9",
            "\"network.proxy.socks_remote_dns\", true",
            "\"network.proxy.allow_hijacking_localhost\", true",
            "\"network.proxy.no_proxies_on\", \"\"",
            "\"network.proxy.failover_direct\", false",
            "\"network.trr.mode\", 5",
            "\"media.peerconnection.enabled\", false",
            "\"network.captive-portal-service.enabled\", false",
        ] {
            assert!(p.contains(&format!("user_pref({pref});")), "{pref}");
        }
        // Chaque ligne est un réglage ou un commentaire.
        assert!(
            p.lines()
                .all(|l| l.starts_with("user_pref(") || l.starts_with("//"))
        );
    }

    #[test]
    fn capture_de_page_dans_le_cache_borne() {
        let dir = Path::new("/c");
        let page = page_cache_file(dir, Path::new("/d/a.html"), 10, 20);
        let thumb = cache_file(dir, Path::new("/d/a.html"), 10, 20);
        assert_eq!(page.parent(), Some(dir));
        assert_ne!(page, thumb);
        let name = page.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("page-") && name.ends_with(".png"));
        assert_ne!(page, page_cache_file(dir, Path::new("/d/a.html"), 11, 20));
        // Le profil n'est pas dans le cache des vignettes (que l'on vide).
        assert_ne!(page_profile_dir().parent(), Some(cache_dir().as_path()));
    }

    #[test]
    fn firefox_absent_annonce() {
        assert!(page_missing_note(|_| false).is_some());
        assert!(page_missing_note(|p| p == "firefox").is_none());
    }

    /// MLG-416 : les documents de bureautique, d'après le nom ou le type ;
    /// les homonymes de texte (Graphviz, gettext, clés) restent du texte ou
    /// à décider au contenu.
    #[test]
    fn document_de_bureautique_d_apres_le_nom_ou_le_type() {
        for n in [
            "a.docx", "a.ODT", "a.doc", "a.rtf", "a.xlsx", "a.ods", "a.xls", "a.pptx", "a.odp",
            "a.ppt", "a.fodt", "a.odg",
        ] {
            assert_eq!(kind_of(n, None, false), Some(Kind::Office), "{n}");
        }
        for m in [
            "application/vnd.oasis.opendocument.text",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "application/vnd.ms-excel",
            "application/vnd.ms-powerpoint",
            "application/msword",
            "text/rtf",
        ] {
            assert_eq!(
                kind_of("sans-nom", Some(m), false),
                Some(Kind::Office),
                "{m}"
            );
        }
        assert_eq!(kind_of("g.dot", None, false), None);
        assert_eq!(kind_of("fr.pot", None, false), None);
        assert_eq!(kind_of("id.key", None, false), None);
        assert_eq!(
            kind_of("t.csv", None, false),
            Some(Kind::Text(Syntax::Plain))
        );
        // Conversion plus lente : son étape, et son délai plus long.
        assert_eq!(Étape::de("rapport.docx"), Étape::Bureautique);
        assert_eq!(Étape::Bureautique.délai(), RENDU_DÉLAI_OFFICE);
        assert_eq!(Étape::Conversion.délai(), RENDU_DÉLAI);
        assert!(RENDU_DÉLAI_OFFICE > OFFICE_LIMIT + Duration::from_secs(8));
        let t0 = Instant::now();
        let mut r = Rendus::default();
        let n = r.commence(Étape::de("budget.xlsx"), t0);
        assert_eq!(r.abandonne_si_dépassé(t0 + RENDU_DÉLAI), None);
        let gone = r.abandonne_si_dépassé(t0 + RENDU_DÉLAI_OFFICE);
        assert_eq!(
            gone.map(|x| (x.numéro, x.étape.délai())),
            Some((n, RENDU_DÉLAI_OFFICE))
        );
    }

    /// Profil LibreOffice à part, PDF écrit dans le dossier de travail.
    #[test]
    fn commande_de_libreoffice() {
        let src = Path::new("/d/Mon budget.xlsx");
        let (p, a) = office_command(src, Path::new("/w"), Path::new("/c/profil é"));
        assert_eq!(p, "soffice");
        assert_eq!(a[0], "-env:UserInstallation=file:///c/profil%20%C3%A9");
        assert!(a.iter().any(|x| x == "--headless"));
        assert!(
            a.windows(2)
                .any(|w| w[0] == "--convert-to" && w[1] == "pdf")
        );
        assert!(a.windows(2).any(|w| w[0] == "--outdir" && w[1] == "/w"));
        assert_eq!(a.last().unwrap(), "/d/Mon budget.xlsx");
        assert_eq!(
            office_output(Path::new("/w"), src),
            Path::new("/w/Mon budget.pdf")
        );
        assert_eq!(
            office_output(Path::new("/w"), Path::new("/d/x.tar.docx")),
            Path::new("/w/x.tar.pdf")
        );
        // Profil et travail hors du cache des vignettes (que l'on vide).
        assert_ne!(office_profile_dir().parent(), Some(cache_dir().as_path()));
        assert_ne!(office_work_dir(), office_profile_dir());
    }

    /// PDF converti et pages en cache par chemin, date et taille.
    #[test]
    fn cache_du_document_et_de_ses_pages() {
        let d = Path::new("/c");
        let src = Path::new("/d/a.docx");
        let pdf = office_cache_file(d, src, 10, 20);
        assert_eq!(pdf.parent(), Some(d));
        let name = pdf.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("office-") && name.ends_with(".pdf"));
        assert_ne!(pdf, office_cache_file(d, src, 11, 20));
        assert_ne!(pdf, office_cache_file(d, src, 10, 21));
        assert_ne!(pdf, office_cache_file(d, Path::new("/d/b.docx"), 10, 20));
        let p1 = pages_cache_file(d, src, 10, 20, 1);
        let p2 = pages_cache_file(d, src, 10, 20, 2);
        assert_ne!(p1, p2);
        assert!(p1.to_string_lossy().ends_with("-01.png"));
        assert_ne!(p1, pages_cache_file(d, src, 11, 20, 1));
        assert_ne!(p1, cache_file(d, src, 10, 20));
    }

    /// Pages de pdftoppm dans l'ordre, nombre de pages de pdfinfo.
    #[test]
    fn pages_d_un_pdf() {
        let (p, a) = pages_command(Path::new("/c/x.pdf"), Path::new("/w/p"));
        assert_eq!(p, "pdftoppm");
        assert!(a.windows(2).any(|w| w[0] == "-l" && w[1] == "10"));
        assert_eq!(a.last().unwrap(), "/w/p");
        let names: Vec<String> = [
            "p-10.png", "p-2.png", "p-1.png", "q-3.png", "p-x.png", "p-3.ppm",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(page_order(&names, "p"), ["p-1.png", "p-2.png", "p-10.png"]);
        let z: Vec<String> = ["p-02.png", "p-01.png"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(page_order(&z, "p"), ["p-01.png", "p-02.png"]);
        let info = "Creator:         Writer\nPages:           3\nEncrypted:       no\n";
        assert_eq!(parse_pdfinfo_pages(info), Some(3));
        assert_eq!(parse_pdfinfo_pages("Encrypted: no"), None);
        assert!(pages_more_note(Some(3), 3).is_none());
        assert!(pages_more_note(None, 10).is_none());
        let n = pages_more_note(Some(42), 10).unwrap();
        assert!(n.contains("42") && n.contains("10"));
    }

    /// Sans LibreOffice, ou sans pdftoppm : l'outil qui manque est dit.
    #[test]
    fn libreoffice_absent_annonce() {
        assert!(
            office_missing_note(|_| false)
                .unwrap()
                .contains("LibreOffice")
        );
        assert!(
            office_missing_note(|p| p == "soffice")
                .unwrap()
                .contains("pdftoppm")
        );
        assert!(office_missing_note(|_| true).is_none());
    }

    /// Un outil abandonné (aperçu quitté) est tué tout de suite, avec ses
    /// descendants : LibreOffice est un script qui en lance un autre.
    #[test]
    fn outil_abandonne_tue_avec_son_groupe() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-ql-groupe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pidf = dir.join("pid");
        let script = format!("sleep 30 & echo $! > '{}'; wait", pidf.display());
        let t = Instant::now();
        let stop = move || t.elapsed() < Duration::from_millis(300);
        assert!(
            run_tool_tant_que(
                "sh",
                &["-c".into(), script.into()],
                Duration::from_secs(20),
                &stop
            )
            .is_none()
        );
        assert!(t.elapsed() < Duration::from_secs(5));
        let pid: i32 = std::fs::read_to_string(&pidf)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        // Le petit-enfant est mort (ou zombie en attente de son nouveau parent).
        let gone = (0..50).any(|_| {
            let st = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let dead = st.is_empty() || st.split_whitespace().nth(2) == Some("Z");
            if !dead {
                std::thread::sleep(Duration::from_millis(20));
            }
            dead
        });
        assert!(gone);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
