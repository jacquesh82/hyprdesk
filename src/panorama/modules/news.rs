//! Module Actualités (MLG-558) : les derniers titres de flux RSS ou Atom,
//! du plus récent au plus ancien, toutes sources mêlées. Les flux passent
//! par `curl`, comme la météo et la webradio : pas de client HTTP embarqué,
//! et pas d'analyseur XML non plus (un flux n'a besoin que de ses titres,
//! liens et dates).
//!
//! Option : `news.feeds`, les adresses des flux séparées par des espaces ;
//! absente : les flux par défaut (`DEFAULT_FEEDS`) ; `none` : aucun flux
//! (la personne les a tous retirés).

use chrono::{DateTime, Utc};

/// Identifiant du module (widget, options `news.*`).
pub const ID: &str = "news";
/// Clé de l'option des flux.
pub const FEEDS: &str = "feeds";
/// Valeur de l'option quand la personne a retiré tous les flux.
const NONE: &str = "none";
/// Flux montrés tant que rien n'est réglé : de quoi voir la page vivre.
pub const DEFAULT_FEEDS: &[&str] = &[
    "https://www.lemonde.fr/rss/une.xml",
    "https://www.francetvinfo.fr/titres.rss",
];
/// Titres gardés au plus, toutes sources mêlées.
pub const MAX_ITEMS: usize = 60;
/// Taille d'un flux au plus (octets).
const MAX_BYTES: &str = "4000000";

/// Un titre d'un flux.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub title: String,
    /// Adresse de l'article (vide : le flux n'en donne pas).
    pub link: String,
    /// Nom du flux (son titre, à défaut son hôte).
    pub source: String,
    pub when: Option<DateTime<Utc>>,
}

/// Un flux lu : son titre et ses articles.
#[derive(Debug, Clone, PartialEq)]
pub struct Feed {
    pub title: String,
    pub items: Vec<Item>,
}

/// Adresses des flux réglés.
pub fn feeds(cfg: &crate::config::Config) -> Vec<String> {
    decode(&super::option(cfg, ID, FEEDS))
}

/// Liste des flux d'une valeur de l'option (vide : ceux par défaut).
pub fn decode(v: &str) -> Vec<String> {
    let v = v.trim();
    if v == NONE {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for u in v.split(|c: char| c.is_whitespace() || c == ',') {
        let u = u.trim();
        if !u.is_empty() && !out.iter().any(|x| x == u) {
            out.push(u.to_string());
        }
    }
    if out.is_empty() && v.is_empty() {
        return DEFAULT_FEEDS.iter().map(|s| s.to_string()).collect();
    }
    out
}

/// Valeur de l'option pour la liste `l` (une liste vide reste vide : `none`).
pub fn encode(l: &[String]) -> String {
    if l.is_empty() {
        NONE.into()
    } else {
        l.join(" ")
    }
}

/// Adresse saisie, complétée (`lemonde.fr/rss/une.xml` → https://…) ;
/// `None` : ce n'est pas une adresse web.
pub fn normalize(url: &str) -> Option<String> {
    let u = url.trim();
    if u.is_empty() || u.contains(char::is_whitespace) {
        return None;
    }
    let u = if u.contains("://") {
        u.to_string()
    } else {
        format!("https://{u}")
    };
    let rest = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))?;
    let host = rest.split('/').next().unwrap_or("");
    (host.contains('.') || host.starts_with("localhost")).then_some(u)
}

/// Hôte d'une adresse, sans `www.` (nom d'un flux sans titre).
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let h = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    h.strip_prefix("www.").unwrap_or(h).to_string()
}

// -- Lecture du XML --------------------------------------------------------

/// Texte d'un élément : sections CDATA gardées telles quelles, entités
/// décodées, balises HTML retirées (certains flux en mettent dans leurs
/// titres), espaces resserrés.
pub(super) fn clean(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find("<![CDATA[") {
        s.push_str(&entities(&rest[..i]));
        let after = &rest[i + 9..];
        let end = after.find("]]>").unwrap_or(after.len());
        s.push_str(&after[..end]);
        rest = after.get(end + 3..).unwrap_or("");
    }
    s.push_str(&entities(rest));
    // Le texte décodé peut encore porter du HTML (`&lt;b&gt;` ou CDATA).
    let s = strip_tags(&s);
    let s = entities(&s);
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = false;
    for c in s.chars() {
        match c {
            '<' => depth = true,
            '>' if depth => {
                depth = false;
                out.push(' ');
            }
            _ if !depth => out.push(c),
            _ => {}
        }
    }
    out
}

/// Entités XML et numériques (et les plus courantes du HTML).
fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(end) = after.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let name = &after[..end];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            "rsquo" => Some('’'),
            "lsquo" => Some('‘'),
            "laquo" => Some('«'),
            "raquo" => Some('»'),
            "hellip" => Some('…'),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                .ok()
                .and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Nom local d'une balise (`dc:date` → `date`, `atom:link` → `link`).
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Blocs `<tag …>…</tag>` de `xml` (nom local, préfixe accepté), dans
/// l'ordre : (attributs de la balise ouvrante, contenu). Une balise
/// auto-fermante donne un contenu vide.
pub(super) fn blocks<'a>(xml: &'a str, tag: &str) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = xml[at..].find('<').map(|i| at + i) {
        let rest = &xml[i + 1..];
        // Commentaires, CDATA, déclarations : sautés en bloc.
        if let Some(r) = rest.strip_prefix("!--") {
            at = i + 4 + r.find("-->").map_or(r.len(), |e| e + 3);
            continue;
        }
        if let Some(r) = rest.strip_prefix("![CDATA[") {
            at = i + 9 + r.find("]]>").map_or(r.len(), |e| e + 3);
            continue;
        }
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        let Some(gt) = rest.find('>') else { break };
        let head = &rest[name_end..gt];
        let open_end = i + 1 + gt + 1;
        if name.is_empty() || name.starts_with(['/', '?', '!']) || local(name) != tag {
            at = open_end;
            continue;
        }
        if head.trim_end().ends_with('/') {
            out.push((head.trim_end().trim_end_matches('/'), ""));
            at = open_end;
            continue;
        }
        let close = format!("</{name}>");
        match find_close(xml, open_end, &close) {
            Some(c) => {
                out.push((head, &xml[open_end..c]));
                at = c + close.len();
            }
            None => break,
        }
    }
    out
}

/// Fermeture `close` après `from`, sans la chercher dans une section CDATA.
fn find_close(xml: &str, from: usize, close: &str) -> Option<usize> {
    let mut at = from;
    loop {
        let c = xml[at..].find(close).map(|i| at + i)?;
        match xml[at..c].rfind("<![CDATA[").map(|i| at + i) {
            // CDATA ouverte avant la fermeture trouvée : est-elle refermée ?
            Some(cd) if !xml[cd..c].contains("]]>") => {
                at = cd + xml[cd..].find("]]>")? + 3;
            }
            _ => return Some(c),
        }
    }
}

/// Valeur de l'attribut `key` d'une balise ouvrante.
pub(super) fn attr(head: &str, key: &str) -> Option<String> {
    let mut rest = head;
    while let Some(i) = rest.find(key) {
        let before_ok = i == 0 || rest[..i].ends_with(char::is_whitespace);
        let after = rest[i + key.len()..].trim_start();
        if before_ok && let Some(v) = after.strip_prefix('=') {
            let v = v.trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' {
                let end = v[1..].find(q)?;
                return Some(entities(&v[1..1 + end]));
            }
        }
        rest = &rest[i + key.len()..];
    }
    None
}

/// Premier élément `tag` d'un bloc, nettoyé.
pub(super) fn first(xml: &str, tag: &str) -> Option<String> {
    blocks(xml, tag)
        .into_iter()
        .map(|(_, body)| clean(body))
        .find(|t| !t.is_empty())
}

/// Date d'un flux : RFC 2822 (RSS) ou RFC 3339 (Atom, Dublin Core).
pub fn date(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    DateTime::parse_from_rfc2822(s)
        .or_else(|_| DateTime::parse_from_rfc3339(s))
        .ok()
        .map(|d| d.with_timezone(&Utc))
        .or_else(|| {
            // Fuseaux nommés que chrono ne lit pas (« GMT+1 », « CEST ») :
            // la date sans eux, en temps universel.
            let cut = s.rsplit_once(' ')?.0;
            DateTime::parse_from_rfc2822(&format!("{cut} +0000"))
                .ok()
                .map(|d| d.with_timezone(&Utc))
        })
}

/// Lit un flux RSS 2.0, RSS 1.0 (RDF) ou Atom ; `url` nomme le flux sans titre.
pub fn parse(xml: &str, url: &str) -> Result<Feed, String> {
    let atom = blocks(xml, "feed").into_iter().next();
    let (head, entries) = match atom {
        Some((_, body)) => (body, blocks(body, "entry")),
        None => (xml, blocks(xml, "item")),
    };
    if entries.is_empty() && !xml.contains("<rss") && !xml.contains("<rdf") && atom.is_none() {
        return Err(crate::i18n::tr("ce n'est pas un flux RSS ou Atom").to_string());
    }
    // Titre du flux : celui de `channel` (RSS) ou du `feed` (Atom), pas
    // celui du premier article.
    let chan = blocks(head, "channel")
        .into_iter()
        .next()
        .map_or(head, |(_, b)| b);
    let before_items = chan
        .find("<item")
        .or_else(|| chan.find("<entry"))
        .map_or(chan, |i| &chan[..i]);
    let title = first(before_items, "title").unwrap_or_else(|| host(url));
    let mut items = Vec::new();
    for (_, e) in entries {
        let Some(t) = first(e, "title") else { continue };
        // Lien : texte de `<link>` (RSS) ou `href` (Atom, l'alternate d'abord).
        let links = blocks(e, "link");
        let link = links
            .iter()
            .find(|(h, _)| {
                attr(h, "href").is_some() && attr(h, "rel").is_none_or(|r| r == "alternate")
            })
            .and_then(|(h, _)| attr(h, "href"))
            .or_else(|| links.iter().map(|(_, b)| clean(b)).find(|l| !l.is_empty()))
            .or_else(|| first(e, "guid").filter(|g| g.starts_with("http")))
            .unwrap_or_default();
        let when = ["pubDate", "published", "updated", "date"]
            .iter()
            .find_map(|t| first(e, t).and_then(|d| date(&d)));
        items.push(Item {
            title: t,
            link,
            source: title.clone(),
            when,
        });
    }
    Ok(Feed { title, items })
}

// -- Réseau ----------------------------------------------------------------

/// Lit le flux `url`. Bloquant.
pub fn fetch(url: &str) -> Result<Feed, String> {
    let out = std::process::Command::new("curl")
        .args([
            "-sSL",
            "--compressed",
            "--max-time",
            "12",
            "--max-filesize",
            MAX_BYTES,
            "-A",
            concat!("hyprdesk/", env!("CARGO_PKG_VERSION")),
            "-w",
            "\n%{http_code}",
        ])
        .arg(url)
        .output()
        .map_err(|e| format!("curl : {e}"))?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if e.is_empty() {
            crate::i18n::tr("flux injoignable").to_string()
        } else {
            e
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, status) = text.trim_end().rsplit_once('\n').unwrap_or(("", ""));
    if status.trim() != "200" {
        return Err(crate::tr!("HTTP {code}", code = status.trim().to_string()));
    }
    parse(body, url)
}

/// Tous les flux réglés, lus ensemble : les titres du plus récent au plus
/// ancien (sans date : à la fin, dans l'ordre des flux), sans doublon ; et
/// les flux en erreur (« hôte : raison »). Bloquant.
pub fn fetch_all(urls: &[String]) -> (Vec<Item>, Vec<String>) {
    let handles: Vec<_> = urls
        .iter()
        .cloned()
        .map(|u| std::thread::spawn(move || (fetch(&u), u)))
        .collect();
    let mut feeds = Vec::new();
    let mut errors = Vec::new();
    for h in handles {
        match h.join() {
            Ok((Ok(f), _)) => feeds.push(f),
            Ok((Err(e), u)) => errors.push(format!("{} : {e}", host(&u))),
            Err(_) => {}
        }
    }
    (merge(feeds), errors)
}

/// Titres de plusieurs flux, mêlés par date, sans doublon, `MAX_ITEMS` au plus.
pub fn merge(feeds: Vec<Feed>) -> Vec<Item> {
    let mut all: Vec<Item> = Vec::new();
    for f in feeds {
        for it in f.items {
            let dup = all.iter().any(|x| {
                (!it.link.is_empty() && x.link == it.link)
                    || x.title.eq_ignore_ascii_case(&it.title)
            });
            if !dup {
                all.push(it);
            }
        }
    }
    // Tri stable : sans date, l'ordre des flux est gardé, après les datés.
    all.sort_by(|a, b| match (a.when, b.when) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    all.truncate(MAX_ITEMS);
    all
}

/// Ce que donnent les flux d'une valeur de l'option : « 2 flux, 40 titres »,
/// ou la raison pour laquelle aucun ne se lit (vérification du réglage).
/// Bloquant.
pub fn check(v: &str) -> Result<String, String> {
    let urls: Vec<String> = decode(v).iter().filter_map(|u| normalize(u)).collect();
    if urls.is_empty() {
        return Ok(crate::i18n::tr("Aucun flux : la page Actualités reste vide.").to_string());
    }
    let (items, errors) = fetch_all(&urls);
    if items.is_empty() && !errors.is_empty() {
        return Err(errors.join(" ; "));
    }
    let mut s = crate::tr!(
        "{feeds} flux, {items} titres",
        feeds = urls.len() - errors.len(),
        items = items.len()
    );
    if !errors.is_empty() {
        s.push_str(" — ");
        s.push_str(&errors.join(" ; "));
    }
    Ok(s)
}

/// Âge d'un titre, court : « 5 min », « 3 h », « 2 j » (vide : sans date).
pub fn age(when: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(w) = when else {
        return String::new();
    };
    let m = (now - w).num_minutes().max(0);
    if m < 1 {
        crate::i18n::tr("à l'instant").to_string()
    } else if m < 60 {
        crate::tr!("{n} min", n = m)
    } else if m < 48 * 60 {
        crate::tr!("{n} h", n = m / 60)
    } else {
        crate::tr!("{n} j", n = m / (24 * 60))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel>
  <title><![CDATA[Le Monde.fr - Actualités et Infos]]></title>
  <link>https://www.lemonde.fr</link>
  <!-- <item><title>commentaire</title></item> -->
  <item>
    <title><![CDATA[Un titre avec <b>gras</b> & « guillemets »]]></title>
    <link>https://www.lemonde.fr/a.html</link>
    <pubDate>Sat, 05 Dec 2026 18:30:00 +0100</pubDate>
  </item>
  <item>
    <title>L&#8217;économie &amp; la &quot;bourse&quot;</title>
    <guid>https://www.lemonde.fr/b.html</guid>
    <dc:date>2026-12-06T08:00:00Z</dc:date>
  </item>
  <item><title></title><link>https://vide</link></item>
</channel>
</rss>"#;

    const ATOM: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title type="text">Blog</title>
  <link href="https://blog.example.org/" rel="alternate"/>
  <entry>
    <title type="html">Premier &lt;em&gt;billet&lt;/em&gt;</title>
    <link rel="self" href="https://blog.example.org/self"/>
    <link rel="alternate" type="text/html" href="https://blog.example.org/1"/>
    <updated>2026-12-06T09:15:00+01:00</updated>
  </entry>
  <entry>
    <title>Second</title>
    <link href='https://blog.example.org/2'/>
  </entry>
</feed>"#;

    #[test]
    fn flux_rss() {
        let f = parse(RSS, "https://www.lemonde.fr/rss/une.xml").unwrap();
        assert_eq!(f.title, "Le Monde.fr - Actualités et Infos");
        assert_eq!(f.items.len(), 2, "titre vide écarté, commentaire ignoré");
        assert_eq!(f.items[0].title, "Un titre avec gras & « guillemets »");
        assert_eq!(f.items[0].link, "https://www.lemonde.fr/a.html");
        assert_eq!(
            f.items[0].when.unwrap().to_rfc3339(),
            "2026-12-05T17:30:00+00:00"
        );
        assert_eq!(f.items[1].title, "L’économie & la \"bourse\"");
        assert_eq!(f.items[1].link, "https://www.lemonde.fr/b.html", "guid");
        assert!(f.items[1].when.is_some(), "dc:date");
        assert_eq!(f.items[1].source, f.title);
    }

    #[test]
    fn flux_atom() {
        let f = parse(ATOM, "https://blog.example.org/feed").unwrap();
        assert_eq!(f.title, "Blog");
        assert_eq!(f.items[0].title, "Premier billet");
        assert_eq!(f.items[0].link, "https://blog.example.org/1", "alternate");
        assert_eq!(
            f.items[0].when.unwrap().to_rfc3339(),
            "2026-12-06T08:15:00+00:00"
        );
        assert_eq!(f.items[1].link, "https://blog.example.org/2");
        assert!(f.items[1].when.is_none());
    }

    #[test]
    fn pas_un_flux() {
        assert!(parse("<html><body>Bonjour</body></html>", "https://x.fr").is_err());
        // Flux sans titre : l'hôte le nomme ; sans article : vide, pas d'erreur.
        let f = parse("<rss><channel></channel></rss>", "https://www.x.fr/f").unwrap();
        assert_eq!(f.title, "x.fr");
        assert!(f.items.is_empty());
    }

    #[test]
    fn titres_meles_par_date() {
        let a = parse(RSS, "https://www.lemonde.fr/rss").unwrap();
        let b = parse(ATOM, "https://blog.example.org/feed").unwrap();
        let all = merge(vec![a.clone(), b, a]);
        let titles: Vec<&str> = all.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Premier billet",
                "L’économie & la \"bourse\"",
                "Un titre avec gras & « guillemets »",
                "Second",
            ],
            "du plus récent au plus ancien, sans date à la fin, doublons retirés"
        );
    }

    #[test]
    fn option_des_flux() {
        assert_eq!(decode(""), DEFAULT_FEEDS);
        assert!(decode("none").is_empty());
        assert_eq!(decode(" a.fr/x  b.fr/y,a.fr/x "), ["a.fr/x", "b.fr/y"]);
        assert_eq!(encode(&[]), "none");
        assert_eq!(encode(&["a".into(), "b".into()]), "a b");
        assert_eq!(
            normalize("lemonde.fr/rss/une.xml").as_deref(),
            Some("https://lemonde.fr/rss/une.xml")
        );
        assert_eq!(
            normalize("http://x.org/f").as_deref(),
            Some("http://x.org/f")
        );
        assert!(normalize("pas une adresse").is_none());
        assert!(normalize("ftp://x.org").is_none());
        assert_eq!(host("https://www.lemonde.fr/rss/une.xml"), "lemonde.fr");
    }

    #[test]
    fn dates_et_ages() {
        assert!(date("Sat, 05 Dec 2026 18:30:00 GMT").is_some());
        assert!(
            date("Sat, 05 Dec 2026 18:30:00 CEST").is_some(),
            "fuseau nommé"
        );
        assert!(date("hier").is_none());
        let now = date("2026-12-06T12:00:00Z").unwrap();
        assert_eq!(age(None, now), "");
        assert_eq!(age(date("2026-12-06T11:59:40Z"), now), "à l'instant");
        assert_eq!(age(date("2026-12-06T11:15:00Z"), now), "45 min");
        assert_eq!(age(date("2026-12-06T02:00:00Z"), now), "10 h");
        assert_eq!(age(date("2026-12-01T12:00:00Z"), now), "5 j");
    }
}
