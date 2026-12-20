//! Module YouTube (MLG-619) : le suivi d'une chaîne — abonnés, vues,
//! rythme de chaque vidéo, engagement, cadence, prochain palier.
//!
//! Deux sources, lues par `curl` comme les autres modules :
//! - sans clé, le flux public de la chaîne : ses 15 dernières vidéos, leurs
//!   vues et leurs mentions J'aime ;
//! - avec une clé de l'API YouTube Data v3 (gratuite), en plus : les
//!   abonnés, les vues de la chaîne, les commentaires, les durées, et les 50
//!   dernières vidéos. Trois unités de quota par relevé, sur 10 000 par jour.
//!
//! YouTube ne donne que des totaux : les gains viennent des relevés gardés
//! ici (`$XDG_STATE_HOME/hyprdesk/youtube-history.json`). La clé est à part
//! (`youtube-key`, droits 0600), hors de la configuration partagée.
//!
//! Option : `youtube.channel` (`@nom`, adresse de la chaîne ou identifiant).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::news;

/// Identifiant du module (widget, options `youtube.*`).
pub const ID: &str = "youtube";
/// Clé de l'option de la chaîne.
pub const CHANNEL: &str = "channel";
/// Page où créer la clé de l'API.
pub const CONSOLE: &str = "https://console.cloud.google.com/apis/library/youtube.googleapis.com";
const API: &str = "https://www.googleapis.com/youtube/v3";
const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// Relevés gardés : un par heure sur ce délai, puis un par jour.
const FINE: i64 = 2 * DAY;
/// Vues par vidéo gardées sur ce délai (les totaux de la chaîne : `KEEP`).
const KEEP_VIDEOS: i64 = 31 * DAY;
const KEEP: i64 = 400 * DAY;
/// Âge à partir duquel une vidéo compte dans la médiane.
const SETTLED: i64 = 7 * DAY;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub link: String,
    pub when: Option<DateTime<Utc>>,
    pub views: u64,
    /// `None` : masqué par la chaîne, ou absent de la source.
    pub likes: Option<u64>,
    pub comments: Option<u64>,
    pub short: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Channel {
    pub id: String,
    pub title: String,
    /// `None` : masqués par la chaîne, ou lecture sans clé.
    pub subs: Option<u64>,
    pub views: Option<u64>,
    pub count: Option<u64>,
    /// De la plus récente à la plus ancienne.
    pub videos: Vec<Video>,
}

/// Un relevé gardé : instant (secondes Unix) et totaux d'alors.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub t: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub views: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub videos: BTreeMap<String, u64>,
}

/// Ce que montre la tuile : la chaîne, ses relevés, et pourquoi la clé n'a
/// pas servi (clé refusée, quota) quand le flux public a pris le relais.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub channel: Channel,
    pub samples: Vec<Sample>,
    pub warning: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Store {
    /// Identifiant `UC…` d'une chaîne saisie par son nom.
    #[serde(default)]
    ids: BTreeMap<String, String>,
    #[serde(default)]
    channels: BTreeMap<String, Vec<Sample>>,
}

// -- Chaîne saisie ---------------------------------------------------------

/// Chaîne réglée (vide : aucune).
pub fn channel(cfg: &crate::config::Config) -> String {
    super::option(cfg, ID, CHANNEL).trim().to_string()
}

fn is_id(s: &str) -> bool {
    s.len() == 24
        && s.starts_with("UC")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Chaîne saisie, ramenée à `UC…`, `@nom`, `c/nom` ou `user/nom` ; `None` :
/// ce n'est pas une chaîne (adresse d'une vidéo, d'un autre site…).
pub fn normalize(v: &str) -> Option<String> {
    let v = v.trim();
    let bare = v
        .strip_prefix("https://")
        .or_else(|| v.strip_prefix("http://"))
        .unwrap_or(v);
    let path = ["www.youtube.com/", "m.youtube.com/", "youtube.com/"]
        .iter()
        .find_map(|h| bare.strip_prefix(h));
    if path.is_none() && bare != v {
        return None;
    }
    let path = path.unwrap_or(bare);
    let path = path.split(['?', '#']).next().unwrap_or("");
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let first = parts.next()?;
    let name_ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '%' | '·'))
    };
    match first {
        "channel" => parts.next().filter(|i| is_id(i)).map(str::to_string),
        "c" | "user" => parts
            .next()
            .filter(|n| name_ok(n))
            .map(|n| format!("{first}/{n}")),
        _ if is_id(first) => Some(first.to_string()),
        _ if first.starts_with('@') => name_ok(&first[1..]).then(|| first.to_string()),
        // Un nom seul : celui d'une chaîne, pas une page de YouTube.
        _ if bare == path && parts.next().is_none() && !first.contains('.') => {
            name_ok(first).then(|| format!("@{first}"))
        }
        _ => None,
    }
}

// -- Fichiers --------------------------------------------------------------

fn state(name: &str) -> PathBuf {
    super::hue::state_path().with_file_name(name)
}

/// Écrit par un fichier temporaire, lisible par la personne seule.
fn write(name: &str, body: &str) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let p = state(name);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_file_name(format!("{name}.tmp"));
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Clé de l'API enregistrée.
pub fn key() -> Option<String> {
    std::fs::read_to_string(state("youtube-key"))
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

pub fn forget_key() {
    let _ = std::fs::remove_file(state("youtube-key"));
}

/// Essaie la clé, puis l'enregistre. Bloquant.
pub fn save_key(k: &str) -> Result<(), String> {
    let k = k.trim();
    if k.is_empty() || !k.chars().all(|c| c.is_ascii_graphic()) {
        return Err(crate::i18n::tr("Clé invalide.").to_string());
    }
    api("i18nLanguages?part=id", k)?;
    write("youtube-key", k)
}

// -- Réseau ----------------------------------------------------------------

/// Lit `url` : (code HTTP, corps). La clé passe par l'entrée standard, pas
/// par les arguments, que les autres programmes peuvent lire.
fn curl(url: &str, key: Option<&str>) -> Result<(String, String), String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("curl");
    cmd.args([
        "-sSL",
        "--compressed",
        "--max-time",
        "15",
        "--max-filesize",
        "8000000",
        "-A",
        concat!("hyprdesk/", env!("CARGO_PKG_VERSION")),
        "-w",
        "\n%{http_code}",
    ]);
    if key.is_some() {
        cmd.args(["-H", "@-"]);
    } else {
        // Sans ce témoin, YouTube montre sa page de consentement en Europe.
        cmd.args(["-H", "Cookie: SOCS=CAI"]);
    }
    let mut child = cmd
        .arg(url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl : {e}"))?;
    if let (Some(mut i), Some(k)) = (child.stdin.take(), key) {
        let _ = writeln!(i, "X-goog-api-key: {k}");
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if e.is_empty() {
            crate::i18n::tr("YouTube injoignable").to_string()
        } else {
            e
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", ""));
    Ok((code.trim().to_string(), body.to_string()))
}

fn api(path: &str, key: &str) -> Result<serde_json::Value, String> {
    let (code, body) = curl(&format!("{API}/{path}"), Some(key))?;
    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    if code == "200" {
        return Ok(v);
    }
    Err(match v["error"]["message"].as_str() {
        // Le message de Google peut porter du HTML et tenir sur des lignes.
        Some(m) => {
            let m = news::clean(m);
            let short: String = m.chars().take(200).collect();
            crate::tr!("API YouTube : {e}", e = short)
        }
        None => crate::tr!("HTTP {code}", code = code),
    })
}

fn not_found() -> String {
    crate::i18n::tr("chaîne introuvable").to_string()
}

/// Identifiant `UC…` de la chaîne : lu dans sa page publique.
fn resolve(r: &str) -> Result<String, String> {
    if is_id(r) {
        return Ok(r.to_string());
    }
    let (code, html) = curl(&format!("https://www.youtube.com/{r}"), None)?;
    match code.as_str() {
        "200" => canonical(&html).ok_or_else(not_found),
        "404" => Err(not_found()),
        _ => Err(crate::tr!("HTTP {code}", code = code)),
    }
}

fn canonical(html: &str) -> Option<String> {
    let mark = "<link rel=\"canonical\" href=\"https://www.youtube.com/channel/";
    let i = html.find(mark)? + mark.len();
    html.get(i..i + 24).filter(|s| is_id(s)).map(str::to_string)
}

/// Lit le flux public d'une chaîne.
fn parse_feed(xml: &str, id: &str) -> Result<Channel, String> {
    let feed = news::parse(xml, "https://www.youtube.com")?;
    let num = |e: &str, tag: &str, key: &str| {
        news::blocks(e, tag)
            .first()
            .and_then(|(h, _)| news::attr(h, key))
            .and_then(|v| v.parse::<u64>().ok())
    };
    let mut videos: Vec<Video> = news::blocks(xml, "entry")
        .into_iter()
        .filter_map(|(_, e)| {
            let link = news::blocks(e, "link")
                .first()
                .and_then(|(h, _)| news::attr(h, "href"))
                .unwrap_or_default();
            Some(Video {
                id: news::first(e, "videoId")?,
                title: news::first(e, "title")?,
                short: link.contains("/shorts/"),
                link,
                when: news::first(e, "published").and_then(|d| news::date(&d)),
                views: num(e, "statistics", "views").unwrap_or(0),
                // Zéro : des mentions masquées ne se distinguent pas.
                likes: num(e, "starRating", "count").filter(|n| *n > 0),
                comments: None,
            })
        })
        .collect();
    videos.sort_by_key(|v| std::cmp::Reverse(v.when));
    Ok(Channel {
        id: id.to_string(),
        title: feed.title,
        videos,
        ..Default::default()
    })
}

fn public(id: &str) -> Result<Channel, String> {
    let (code, xml) = curl(
        &format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"),
        None,
    )?;
    match code.as_str() {
        "200" => parse_feed(&xml, id),
        "404" => Err(not_found()),
        _ => Err(crate::tr!("HTTP {code}", code = code)),
    }
}

/// Nombre de l'API (écrit en texte).
fn count(v: &serde_json::Value) -> Option<u64> {
    v.as_str().and_then(|s| s.parse().ok()).or(v.as_u64())
}

/// Durée ISO 8601 de l'API (`PT1H2M3S`), en secondes.
fn seconds(s: &str) -> u64 {
    let (mut total, mut n) = (0, 0);
    for c in s.chars() {
        match c {
            '0'..='9' => n = n * 10 + (c as u64 - '0' as u64),
            _ => {
                total += n * match c {
                    'D' => 86400,
                    'H' => 3600,
                    'M' => 60,
                    'S' => 1,
                    _ => 0,
                };
                n = 0;
            }
        }
    }
    total
}

/// Vidéos d'une réponse `videos.list` ; `feed` (le flux public) dit
/// lesquelles sont des Shorts, l'API ne le dit pas.
fn parse_videos(v: &serde_json::Value, feed: &[Video]) -> Vec<Video> {
    let mut out: Vec<Video> = v["items"]
        .as_array()
        .into_iter()
        .flatten()
        // Première ou direct annoncé : pas encore de vues à comparer.
        .filter(|i| i["snippet"]["liveBroadcastContent"] != "upcoming")
        .filter_map(|i| {
            let id = i["id"].as_str()?.to_string();
            let st = &i["statistics"];
            let short = match feed.iter().find(|f| f.id == id) {
                Some(f) => f.short,
                None => {
                    let d = seconds(i["contentDetails"]["duration"].as_str().unwrap_or(""));
                    (1..=60).contains(&d)
                }
            };
            Some(Video {
                title: i["snippet"]["title"].as_str().unwrap_or("").to_string(),
                link: format!("https://www.youtube.com/watch?v={id}"),
                when: i["snippet"]["publishedAt"].as_str().and_then(news::date),
                views: count(&st["viewCount"]).unwrap_or(0),
                likes: count(&st["likeCount"]),
                comments: count(&st["commentCount"]),
                short,
                id,
            })
        })
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(v.when));
    out
}

fn with_key(id: &str, key: &str, feed: &[Video]) -> Result<Channel, String> {
    let c = api(
        &format!("channels?part=snippet,statistics,contentDetails&id={id}"),
        key,
    )?;
    let c = c["items"].get(0).ok_or_else(not_found)?;
    let st = &c["statistics"];
    let mut out = Channel {
        id: id.to_string(),
        title: c["snippet"]["title"].as_str().unwrap_or("").to_string(),
        subs: (st["hiddenSubscriberCount"] != true)
            .then(|| count(&st["subscriberCount"]))
            .flatten(),
        views: count(&st["viewCount"]),
        count: count(&st["videoCount"]),
        videos: Vec::new(),
    };
    // Une chaîne sans vidéo n'a pas de liste de mises en ligne lisible.
    if out.count == Some(0) {
        return Ok(out);
    }
    let uploads = c["contentDetails"]["relatedPlaylists"]["uploads"]
        .as_str()
        .unwrap_or("");
    let l = api(
        &format!("playlistItems?part=contentDetails&maxResults=50&playlistId={uploads}"),
        key,
    )?;
    let ids: Vec<&str> = l["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i["contentDetails"]["videoId"].as_str())
        .collect();
    if !ids.is_empty() {
        let v = api(
            &format!(
                "videos?part=snippet,statistics,contentDetails&maxResults=50&id={}",
                ids.join(",")
            ),
            key,
        )?;
        out.videos = parse_videos(&v, feed);
    }
    Ok(out)
}

/// Relève la chaîne `r` (forme de `normalize`) et garde le relevé. Bloquant.
pub fn fetch(r: &str) -> Result<Report, String> {
    // Un relevé à la fois : deux écritures de l'historique se perdraient.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let r = normalize(r).ok_or_else(not_found)?;
    let mut store: Store = std::fs::read_to_string(state("youtube-history.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let id = match store.ids.get(&r) {
        Some(id) => id.clone(),
        None => resolve(&r)?,
    };
    let feed = public(&id);
    let mut warning = None;
    let channel = match key() {
        None => feed?,
        Some(k) => {
            let seen = feed.as_ref().map(|c| c.videos.as_slice()).unwrap_or(&[]);
            match with_key(&id, &k, seen) {
                Ok(c) => c,
                Err(e) => {
                    let c = feed.map_err(|_| e.clone())?;
                    warning = Some(e);
                    c
                }
            }
        }
    };
    store.ids.insert(r, id.clone());
    let samples = store.channels.entry(id).or_default();
    record(samples, &channel, Utc::now().timestamp());
    let samples = samples.clone();
    match serde_json::to_string(&store) {
        Ok(s) => {
            if let Err(e) = write("youtube-history.json", &s) {
                tracing::warn!("Panorama : YouTube : {e}");
            }
        }
        Err(e) => tracing::warn!("Panorama : YouTube : {e}"),
    }
    Ok(Report {
        channel,
        samples,
        warning,
    })
}

/// Vérification du réglage sur le Panorama. Bloquante.
pub fn check(v: &str) -> Result<String, String> {
    if v.trim().is_empty() {
        return Ok(crate::i18n::tr("Aucune chaîne suivie.").to_string());
    }
    fetch(v).map(|r| summary(&r))
}

/// « Ma chaîne : 12 k abonnés, 50 vidéos lues ».
pub fn summary(r: &Report) -> String {
    let n = r.channel.videos.len();
    match r.channel.subs {
        Some(s) => crate::tr!(
            "{title} : {subs} abonnés, {n} vidéos lues",
            title = r.channel.title,
            subs = short(s),
            n = n
        ),
        None => crate::tr!("{title} : {n} vidéos lues", title = r.channel.title, n = n),
    }
}

// -- Historique ------------------------------------------------------------

/// Ajoute un relevé, puis éclaircit : le dernier de chaque heure sur
/// `FINE`, le dernier de chaque jour au-delà.
pub fn record(samples: &mut Vec<Sample>, c: &Channel, now: i64) {
    samples.retain(|s| s.t < now && now - s.t <= KEEP);
    samples.push(Sample {
        t: now,
        subs: c.subs,
        views: c.views,
        videos: c.videos.iter().map(|v| (v.id.clone(), v.views)).collect(),
    });
    let bucket = |t: i64| {
        if now - t <= FINE {
            (1, t / HOUR)
        } else {
            (0, t / DAY)
        }
    };
    let mut kept: Vec<Sample> = Vec::with_capacity(samples.len());
    for mut s in samples.drain(..) {
        if now - s.t > KEEP_VIDEOS {
            s.videos.clear();
        }
        if kept.last().is_some_and(|k| bucket(k.t) == bucket(s.t)) {
            kept.pop();
        }
        kept.push(s);
    }
    *samples = kept;
}

/// Écart mesuré entre deux relevés, et le temps qui les sépare (secondes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gain {
    pub delta: i64,
    pub span: i64,
}

/// Relevé de référence pour une période : le dernier d'avant son début ; à
/// défaut (historique plus jeune) le plus ancien, s'il a au moins une heure.
fn reference(samples: &[Sample], period: i64, has: impl Fn(&Sample) -> bool) -> Option<&Sample> {
    let now = samples.last()?.t;
    let mut ok = samples.iter().filter(|s| has(s) && now - s.t >= HOUR);
    let first = ok.next()?;
    Some(
        ok.take_while(|s| now - s.t >= period)
            .last()
            .unwrap_or(first),
    )
}

fn gain(samples: &[Sample], period: i64, f: impl Fn(&Sample) -> Option<u64>) -> Option<Gain> {
    let last = samples.last()?;
    let old = reference(samples, period, |s| f(s).is_some())?;
    Some(Gain {
        delta: f(last)? as i64 - f(old)? as i64,
        span: last.t - old.t,
    })
}

/// Vues gagnées par les vidéos relevées entre `old` et `new`. Une vidéo
/// absente de `old` ne compte que si elle a été publiée depuis.
fn video_gain(old: &Sample, new: &Sample, videos: &[Video]) -> i64 {
    new.videos
        .iter()
        .map(|(id, n)| match old.videos.get(id) {
            Some(o) => *n as i64 - *o as i64,
            None => videos
                .iter()
                .find(|v| &v.id == id)
                .and_then(|v| v.when)
                .filter(|w| w.timestamp() >= old.t)
                .map_or(0, |_| *n as i64),
        })
        .sum()
}

/// Vitesse d'une vidéo, en vues par heure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    pub per_hour: f64,
    /// Mesurée entre deux relevés ; sinon, la moyenne depuis la publication.
    pub measured: bool,
}

impl Report {
    pub fn subs_gain(&self, days: i64) -> Option<Gain> {
        gain(&self.samples, days * DAY, |s| s.subs)
    }

    pub fn total_gain(&self, days: i64) -> Option<Gain> {
        gain(&self.samples, days * DAY, |s| s.views)
    }

    /// Vues gagnées sur 24 h par les vidéos relevées.
    pub fn day_views(&self) -> Option<Gain> {
        let last = self.samples.last()?;
        let old = reference(&self.samples, DAY, |s| !s.videos.is_empty())?;
        Some(Gain {
            delta: video_gain(old, last, &self.channel.videos),
            span: last.t - old.t,
        })
    }

    /// Vues par jour des vidéos relevées, jour après jour : (date, vues).
    pub fn daily(&self) -> Vec<(DateTime<Utc>, u64)> {
        // Dernier relevé de chaque jour.
        let mut days: Vec<&Sample> = Vec::new();
        for s in self.samples.iter().filter(|s| !s.videos.is_empty()) {
            if days.last().is_some_and(|d| d.t / DAY == s.t / DAY) {
                days.pop();
            }
            days.push(s);
        }
        days.windows(2)
            .filter_map(|w| {
                let span = (w[1].t - w[0].t).max(HOUR);
                let d = video_gain(w[0], w[1], &self.channel.videos).max(0);
                Some((
                    DateTime::from_timestamp(w[1].t, 0)?,
                    (d as f64 * DAY as f64 / span as f64).round() as u64,
                ))
            })
            .collect()
    }

    pub fn pace(&self, v: &Video, now: DateTime<Utc>) -> Option<Pace> {
        if let Some(g) = gain(&self.samples, DAY, |s| s.videos.get(&v.id).copied()) {
            return Some(Pace {
                per_hour: g.delta.max(0) as f64 / (g.span as f64 / HOUR as f64),
                measured: true,
            });
        }
        // Moyenne depuis la publication : parlante tant que la vidéo est jeune.
        let age = now - v.when?;
        (age <= Duration::seconds(SETTLED)).then(|| Pace {
            per_hour: v.views as f64 / (age.num_minutes() as f64 / 60.0).max(1.0),
            measured: false,
        })
    }

    /// Vues médianes des vidéos du même format publiées depuis plus d'une
    /// semaine ; `None` : moins de trois.
    pub fn median(&self, short: bool, now: DateTime<Utc>) -> Option<u64> {
        let mut l: Vec<u64> = self
            .channel
            .videos
            .iter()
            .filter(|v| v.short == short)
            .filter(|v| v.when.is_some_and(|w| (now - w).num_seconds() >= SETTLED))
            .map(|v| v.views)
            .collect();
        if l.len() < 3 {
            return None;
        }
        l.sort_unstable();
        let m = l.len() / 2;
        Some(if l.len() % 2 == 1 {
            l[m]
        } else {
            (l[m - 1] + l[m]) / 2
        })
    }

    /// Vues d'une vidéo rapportées à la médiane de son format. Une vidéo de
    /// moins d'une semaine n'est comparée qu'une fois la médiane dépassée :
    /// avant, elle n'a pas eu le temps de faire ses vues.
    pub fn ratio(&self, v: &Video, now: DateTime<Utc>) -> Option<f64> {
        let m = self.median(v.short, now).filter(|m| *m > 0)?;
        let r = v.views as f64 / m as f64;
        let settled = (now - v.when?).num_seconds() >= SETTLED;
        (settled || r >= 1.0).then_some(r)
    }

    /// Engagement de l'ensemble des vidéos relevées.
    pub fn engagement(&self) -> Option<f64> {
        let (mut acts, mut views) = (0, 0);
        for v in &self.channel.videos {
            if let Some(l) = v.likes {
                acts += l + v.comments.unwrap_or(0);
                views += v.views;
            }
        }
        (views > 0).then(|| acts as f64 / views as f64)
    }

    /// Jours entre deux publications, sur les dix dernières.
    pub fn cadence(&self) -> Option<f64> {
        let l: Vec<_> = self
            .channel
            .videos
            .iter()
            .filter_map(|v| v.when)
            .take(10)
            .collect();
        let span = *l.first()? - *l.last()?;
        (l.len() >= 3).then(|| span.num_minutes() as f64 / 1440.0 / (l.len() - 1) as f64)
    }

    /// Prochain palier d'abonnés, et les jours qu'il demande au rythme des 28
    /// derniers (il faut une semaine de relevés et un gain).
    pub fn milestone(&self) -> Option<(u64, Option<u64>)> {
        let subs = self.channel.subs?;
        let next = milestone(subs);
        let days = self
            .subs_gain(28)
            .filter(|g| g.delta > 0 && g.span >= 7 * DAY)
            .map(|g| {
                let per_day = g.delta as f64 / (g.span as f64 / DAY as f64);
                ((next - subs) as f64 / per_day).ceil() as u64
            });
        Some((next, days))
    }
}

/// Mentions J'aime et commentaires rapportés aux vues.
pub fn engagement(v: &Video) -> Option<f64> {
    (v.views > 0)
        .then(|| Some((v.likes? + v.comments.unwrap_or(0)) as f64 / v.views as f64))
        .flatten()
}

/// Premier palier au-dessus de `n` : 100, 250, 500, 1 000, 2 500…
pub fn milestone(n: u64) -> u64 {
    let mut unit = 100u64;
    loop {
        for s in [unit, unit * 5 / 2, unit * 5] {
            if s > n {
                return s;
            }
        }
        unit = unit.saturating_mul(10);
        if unit >= u64::MAX / 10 {
            return u64::MAX;
        }
    }
}

// -- Tri -------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Recent,
    Views,
    Pace,
    Engagement,
}

impl Sort {
    pub const ALL: [(Sort, &'static str); 4] = [
        (Sort::Recent, "Récentes"),
        (Sort::Views, "Vues"),
        (Sort::Pace, "Rythme"),
        (Sort::Engagement, "Engagement"),
    ];
}

/// Vidéos dans l'ordre demandé (sans mesure : à la fin).
pub fn sorted(r: &Report, by: Sort, now: DateTime<Utc>) -> Vec<&Video> {
    let mut l: Vec<&Video> = r.channel.videos.iter().collect();
    let desc = |a: f64, b: f64| b.total_cmp(&a);
    match by {
        Sort::Recent => {}
        Sort::Views => l.sort_by_key(|v| std::cmp::Reverse(v.views)),
        Sort::Pace => l.sort_by(|a, b| {
            let f = |v: &Video| r.pace(v, now).map_or(-1.0, |p| p.per_hour);
            desc(f(a), f(b))
        }),
        Sort::Engagement => l.sort_by(|a, b| {
            let f = |v: &Video| engagement(v).unwrap_or(-1.0);
            desc(f(a), f(b))
        }),
    }
    l
}

// -- Écriture des nombres --------------------------------------------------

/// Décimales dans la langue de l'interface.
fn decimal(v: f64, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    match crate::i18n::current() {
        crate::i18n::Lang::Fr => s.replace('.', ","),
        crate::i18n::Lang::En => s,
    }
}

/// Nombre court, à trois chiffres comme YouTube : 950, 1,2 k, 34,2 k, 5 M.
pub fn short(n: u64) -> String {
    let (v, unit) = match n {
        0..=999 => return n.to_string(),
        1_000..=999_499 => (n as f64 / 1e3, "k"),
        999_500..=999_499_999 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "Md"),
    };
    let unit = match (unit, crate::i18n::current()) {
        ("Md", crate::i18n::Lang::En) => "B",
        (u, _) => u,
    };
    let tenths = (v * 10.0).round();
    let whole = v >= 99.95 || tenths % 10.0 == 0.0;
    let s = decimal(v, if whole { 0 } else { 1 });
    format!("{s}\u{a0}{unit}")
}

/// Écart signé : +120, −5, 0.
pub fn signed(n: i64) -> String {
    match n {
        0 => "0".into(),
        1.. => format!("+{}", short(n as u64)),
        _ => format!("−{}", short(n.unsigned_abs())),
    }
}

pub fn percent(v: f64) -> String {
    format!("{}\u{a0}%", decimal(v * 100.0, 1))
}

/// « ×2,3 ».
pub fn times(v: f64) -> String {
    format!("×{}", decimal(v, if v < 9.95 { 1 } else { 0 }))
}

/// Vitesse : « 34/h », ou « 5/j » quand elle est lente.
pub fn pace_label(p: Pace) -> String {
    let s = if p.per_hour >= 1.0 {
        crate::tr!("{n}/h", n = short(p.per_hour.round() as u64))
    } else {
        crate::tr!("{n}/j", n = short((p.per_hour * 24.0).round() as u64))
    };
    if p.measured { s } else { format!("≈ {s}") }
}

/// Nombre de jours : « 2,5 j ».
pub fn days_label(d: f64) -> String {
    crate::tr!("{n} j", n = decimal(d, if d < 9.95 { 1 } else { 0 }))
}

/// Durée couverte par un gain : « 5 h », « 12 j ».
pub fn span_label(secs: i64) -> String {
    if secs < 2 * DAY {
        crate::tr!("{n} h", n = (secs + HOUR / 2) / HOUR)
    } else {
        crate::tr!("{n} j", n = (secs + DAY / 2) / DAY)
    }
}

/// Chaîne d'exemple (aperçu et tests), relevée depuis 28 jours.
pub fn sample(now: DateTime<Utc>) -> Report {
    let titles = [
        ("Hyprland : mon bureau de A à Z", 1, 8_400, false),
        ("Trois réglages à changer tout de suite", 3, 21_500, true),
        ("Un Panorama sur un second écran tactile", 6, 41_200, false),
        (
            "Rust et iced : une interface en 20 minutes",
            10,
            12_800,
            false,
        ),
        ("Le raccourci que tout le monde oublie", 13, 64_000, true),
        ("Régler ses cgroups sans se tromper", 17, 9_600, false),
        ("Arch Linux : bien démarrer", 24, 38_700, false),
        ("Wayland expliqué simplement", 31, 27_300, false),
        ("Ma barre en une minute", 35, 18_900, true),
        ("Dix applications pour Hyprland", 41, 15_100, false),
        ("Un terminal maison", 48, 11_400, false),
        ("Les thèmes, dans le détail", 55, 7_900, true),
    ];
    let videos: Vec<Video> = titles
        .iter()
        .enumerate()
        .map(|(i, (title, age, views, short))| Video {
            id: format!("exemple-{i:02}"),
            title: title.to_string(),
            link: String::new(),
            when: Some(now - Duration::days(*age)),
            views: *views,
            likes: Some(views * (30 + (i as u64 * 7) % 40) / 1000),
            comments: Some(views * (3 + i as u64 % 5) / 1000),
            short: *short,
        })
        .collect();
    let channel = Channel {
        id: "UCexemple".into(),
        title: "L'Atelier Hyprland".into(),
        subs: Some(18_400),
        views: Some(2_340_000),
        count: Some(126),
        videos,
    };
    let mut samples = Vec::new();
    for d in (0..=28i64).rev() {
        let t = now - Duration::days(d);
        samples.push(Sample {
            t: t.timestamp(),
            subs: Some((18_400 - d * 43) as u64),
            views: Some((2_340_000 - d * 8_200) as u64),
            videos: channel
                .videos
                .iter()
                .filter_map(|v| {
                    let age = (now - v.when?).num_days() as f64;
                    let then = age - d as f64;
                    // Montée rapide, puis un plateau.
                    let part = |a: f64| 1.0 - (-a / 6.0).exp();
                    (then > 0.0).then(|| {
                        (
                            v.id.clone(),
                            (v.views as f64 * part(then) / part(age)) as u64,
                        )
                    })
                })
                .collect(),
        });
    }
    Report {
        channel,
        samples,
        warning: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UC: &str = "UC_x5XG1OV2P6uZZ5FSM9Ttw";

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns:media="http://search.yahoo.com/mrss/" xmlns="http://www.w3.org/2005/Atom">
 <link rel="self" href="http://www.youtube.com/feeds/videos.xml?channel_id=UC_x5XG1OV2P6uZZ5FSM9Ttw"/>
 <title>Ma chaîne</title>
 <published>2007-08-23T00:34:43+00:00</published>
 <entry>
  <yt:videoId>E02Hngge0zI</yt:videoId>
  <title>Une vidéo &amp; demie</title>
  <link rel="alternate" href="https://www.youtube.com/watch?v=E02Hngge0zI"/>
  <published>2026-12-11T20:00:05+00:00</published>
  <media:group>
   <media:title>Une vidéo</media:title>
   <media:community>
    <media:starRating count="0" average="5.00" min="1" max="5"/>
    <media:statistics views="900"/>
   </media:community>
  </media:group>
 </entry>
 <entry>
  <yt:videoId>-TdPrW_yVek</yt:videoId>
  <title>Un Short</title>
  <link rel="alternate" href="https://www.youtube.com/shorts/-TdPrW_yVek"/>
  <published>2026-12-14T17:00:35+00:00</published>
  <media:group><media:community>
    <media:starRating count="60" average="5.00" min="1" max="5"/>
    <media:statistics views="1302"/>
  </media:community></media:group>
 </entry>
</feed>"#;

    fn at(s: &str) -> DateTime<Utc> {
        news::date(s).unwrap()
    }

    #[test]
    fn chaine_saisie() {
        for (v, want) in [
            (UC, Some(UC)),
            (" @LeLab ", Some("@LeLab")),
            ("LeLab", Some("@LeLab")),
            ("https://www.youtube.com/@LeLab/videos?x=1", Some("@LeLab")),
            ("youtube.com/@Éric", Some("@Éric")),
            ("https://youtube.com/c/LeLab", Some("c/LeLab")),
            ("https://m.youtube.com/user/LeLab", Some("user/LeLab")),
            ("https://www.youtube.com/watch?v=E02Hngge0zI", None),
            ("https://example.org/@LeLab", None),
            ("example.org", None),
            ("deux mots", None),
            ("@a&b", None),
            ("", None),
        ] {
            assert_eq!(normalize(v).as_deref(), want, "{v}");
        }
        assert_eq!(
            normalize(&format!("https://www.youtube.com/channel/{UC}/featured")).as_deref(),
            Some(UC)
        );
        let page = format!(
            "<head><link rel=\"canonical\" href=\"https://www.youtube.com/channel/{UC}\"></head>"
        );
        assert_eq!(canonical(&page).as_deref(), Some(UC));
        assert!(canonical("<head></head>").is_none());
    }

    #[test]
    fn flux_public() {
        let c = parse_feed(FEED, UC).unwrap();
        assert_eq!(c.title, "Ma chaîne");
        assert!(c.subs.is_none());
        let [a, b] = &c.videos[..] else { panic!() };
        assert_eq!(a.id, "-TdPrW_yVek", "la plus récente d'abord");
        assert!(a.short && !b.short);
        assert_eq!((a.views, a.likes), (1302, Some(60)));
        assert_eq!(b.title, "Une vidéo & demie");
        assert_eq!((b.views, b.likes), (900, None));
    }

    #[test]
    fn reponse_de_l_api() {
        let v = serde_json::json!({ "items": [
            { "id": "E02Hngge0zI",
              "snippet": { "title": "A", "publishedAt": "2026-12-11T20:00:05Z", "liveBroadcastContent": "none" },
              "statistics": { "viewCount": "1000", "likeCount": "40", "commentCount": "10" },
              "contentDetails": { "duration": "PT45S" } },
            { "id": "autre",
              "snippet": { "title": "B", "publishedAt": "2026-12-12T20:00:05Z" },
              "statistics": { "viewCount": "5" },
              "contentDetails": { "duration": "PT59S" } },
            { "id": "bientot",
              "snippet": { "title": "C", "liveBroadcastContent": "upcoming" } },
        ]});
        let feed = parse_feed(FEED, UC).unwrap().videos;
        let l = parse_videos(&v, &feed);
        assert_eq!(l.len(), 2, "à venir : écartée");
        assert!(l[0].short, "inconnue du flux : la durée décide");
        assert_eq!(l[0].likes, None);
        assert!(!l[1].short, "45 s, mais le flux la dit vidéo");
        assert_eq!(engagement(&l[1]), Some(0.05));
        assert_eq!(seconds("PT1H2M3S"), 3723);
        assert_eq!(seconds("P1DT1S"), 86401);
    }

    #[test]
    fn releves_eclaircis() {
        let now = 400 * DAY;
        let mut l = Vec::new();
        let mut c = Channel {
            subs: Some(1),
            videos: vec![Video {
                id: "v".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        // Un relevé par quart d'heure pendant quarante jours.
        for i in (0..40 * 96).rev() {
            c.videos[0].views += 1;
            record(&mut l, &c, now - i * 900);
        }
        assert_eq!(l.last().unwrap().t, now);
        assert!((80..=95).contains(&l.len()), "{}", l.len());
        assert!(l.windows(2).all(|w| w[0].t < w[1].t));
        assert!(l[0].videos.is_empty(), "vidéos oubliées au-delà d'un mois");
        // Horloge reculée : pas de relevé du futur.
        record(&mut l, &c, now - DAY);
        assert_eq!(l.last().unwrap().t, now - DAY);
    }

    #[test]
    fn gains_et_rythme() {
        let now = at("2026-12-15T12:00:00Z");
        let t = now.timestamp();
        let video = |id: &str, views, when| Video {
            id: id.into(),
            views,
            when: Some(when),
            ..Default::default()
        };
        let mut r = Report::default();
        r.channel.videos = vec![
            video("neuve", 300, now - Duration::hours(10)),
            video("a", 1240, now - Duration::days(30)),
            video("remontee", 5000, now - Duration::days(90)),
        ];
        let s = |t, subs, v: &[(&str, u64)]| Sample {
            t,
            subs: Some(subs),
            views: None,
            videos: v.iter().map(|(k, n)| (k.to_string(), *n)).collect(),
        };
        r.samples = vec![s(
            t,
            1000,
            &[("neuve", 300), ("a", 1240), ("remontee", 5000)],
        )];
        assert!(r.subs_gain(28).is_none(), "un seul relevé");
        let p = r.pace(&r.channel.videos[0], now).unwrap();
        assert_eq!((p.per_hour, p.measured), (30.0, false));
        assert!(r.pace(&r.channel.videos[1], now).is_none());

        r.samples.insert(0, s(t - DAY, 980, &[("a", 1000)]));
        r.samples.insert(0, s(t - 10 * DAY, 800, &[("a", 100)]));
        assert_eq!(
            r.subs_gain(28),
            Some(Gain {
                delta: 200,
                span: 10 * DAY
            }),
            "historique plus court : sa durée réelle"
        );
        assert_eq!(r.subs_gain(1).unwrap().delta, 20);
        assert_eq!(
            r.day_views().unwrap().delta,
            540,
            "la neuve compte, l'ancienne réapparue non"
        );
        let p = r.pace(&r.channel.videos[1], now).unwrap();
        assert_eq!((p.per_hour, p.measured), (10.0, true));
        assert_eq!(r.daily().len(), 2);
        assert_eq!(r.daily()[0].1, 100, "900 vues sur neuf jours");
        r.channel.subs = Some(1000);
        assert_eq!(r.milestone(), Some((2500, Some(75))));
    }

    #[test]
    fn comparaisons() {
        let now = at("2026-12-15T12:00:00Z");
        let mut r = Report::default();
        for (i, (age, views)) in [(1, 50), (2, 900), (10, 100), (20, 300), (30, 200)]
            .iter()
            .enumerate()
        {
            r.channel.videos.push(Video {
                id: i.to_string(),
                when: Some(now - Duration::days(*age)),
                views: *views,
                likes: (i > 0).then_some(*views / 10),
                ..Default::default()
            });
        }
        let v = &r.channel.videos;
        assert_eq!(r.median(false, now), Some(200));
        assert_eq!(r.median(true, now), None);
        assert_eq!(r.ratio(&v[0], now), None, "trop jeune pour être jugée");
        assert_eq!(r.ratio(&v[1], now), Some(4.5));
        assert_eq!(r.ratio(&v[2], now), Some(0.5));
        assert_eq!(r.cadence(), Some(7.25));
        assert_eq!(r.engagement(), Some(0.1));
        let ids = |s| {
            sorted(&r, s, now)
                .iter()
                .map(|v| v.id.as_str())
                .collect::<String>()
        };
        assert_eq!(ids(Sort::Recent), "01234");
        assert_eq!(ids(Sort::Views), "13420");
        assert!(ids(Sort::Engagement).ends_with('0'), "sans mesure : fin");
    }

    #[test]
    #[ignore = "appelle YouTube (réseau)"]
    fn chaine_reelle() {
        let id = resolve("@GoogleDevelopers").unwrap();
        assert_eq!(id, UC);
        let c = public(&id).unwrap();
        assert!(!c.title.is_empty() && !c.videos.is_empty());
        assert!(c.videos.iter().any(|v| v.views > 0 && v.likes.is_some()));
        assert!(resolve("@cette-chaine-n-existe-pas-hyprdesk").is_err());
        // Clé fausse : refusée par Google, avec sa raison.
        let e = api("i18nLanguages?part=id", "fausse").unwrap_err();
        assert!(e.contains("API"), "{e}");
        eprintln!("{} : {} vidéos ; {e}", c.title, c.videos.len());
    }

    #[test]
    fn nombres() {
        assert_eq!(short(950), "950");
        assert_eq!(short(34_200), decimal(34.2, 1) + "\u{a0}k");
        assert_eq!(short(20_000), "20\u{a0}k");
        assert_eq!(short(342_400), "342\u{a0}k");
        assert_eq!(short(999_600), "1\u{a0}M");
        assert_eq!(signed(-5), "−5");
        assert_eq!(signed(0), "0");
        assert_eq!(milestone(0), 100);
        assert_eq!(milestone(999), 1000);
        assert_eq!(milestone(1000), 2500);
        assert_eq!(milestone(61_000), 100_000);
    }

    #[test]
    fn libelles_traduits() {
        let missing = crate::i18n::untranslated("youtube", Sort::ALL.iter().map(|(_, l)| *l));
        assert!(missing.is_empty(), "sans traduction : {missing:?}");
    }
}
