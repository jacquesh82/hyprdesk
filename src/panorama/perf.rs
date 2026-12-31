//! Page Système du Panorama (widget `perf`) : les indicateurs qu'on peut y
//! montrer, leur choix (`panorama.design.indicators`), leur relevé et la
//! répartition des blocs dans l'écran. Le dessin est dans
//! `ui/plugins/panorama/surface/perf.rs`.
//!
//! Les relevés sont ceux de KPerf (`crates/hyprdesk-perfmon`). Un capteur
//! absent n'est jamais remplacé par un chiffre inventé.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hyprdesk_perfmon::{applications, processus, systeme};

/// Identifiant du widget.
pub const ID: &str = "perf";

/// Un bloc de la page : ses indicateurs se choisissent un par un.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Block {
    Cpu,
    Gpu,
    Net,
    Mem,
    Storage,
    More,
}

/// Un bloc, son nom et ses indicateurs : (identifiant, libellé).
pub type Group = (Block, &'static str, &'static [(&'static str, &'static str)]);

/// Blocs dans l'ordre de la page : (bloc, libellé, indicateurs).
pub const GROUPS: &[Group] = &[
    (
        Block::Cpu,
        "Processeur",
        &[
            ("cpu", "Utilisation"),
            ("cpu_hist", "Courbe"),
            ("cpu_temp", "Température"),
            ("load", "Charge"),
        ],
    ),
    (
        Block::Gpu,
        "Carte graphique",
        &[
            ("gpu", "Utilisation"),
            ("gpu_hist", "Courbe"),
            ("gpu_temp", "Température"),
            ("vram", "Mémoire"),
        ],
    ),
    (
        Block::Net,
        "Réseau",
        &[
            ("net", "Réception"),
            ("net_hist", "Courbe"),
            ("net_up", "Envoi"),
        ],
    ),
    (
        Block::Mem,
        "Mémoire",
        &[
            ("ram", "Utilisée"),
            ("swap", "Swap"),
            ("top", "Les plus gourmands"),
        ],
    ),
    // Les disques s'ajoutent d'après ce qui est monté (`disk_id`).
    (Block::Storage, "Stockage", &[("disk_io", "Activité")]),
    (
        Block::More,
        "Autres",
        &[("uptime", "Allumé depuis"), ("kperf", "Ouvrir KPerf")],
    ),
];

/// Sélection d'origine. Les disques n'y sont pas : ils se montrent tant qu'on
/// ne les retire pas, un disque branché plus tard apparaît donc tout seul.
pub const DEFAULT: &str =
    "cpu,cpu_hist,cpu_temp,load,gpu,gpu_hist,gpu_temp,vram,ram,top,uptime,kperf";

/// Disque retiré de la page.
const HIDDEN: char = '-';
const DISK: &str = "disk:";

/// Identifiant du disque monté sur `point`, écrit sans virgule (elle sépare
/// les indicateurs dans le réglage).
pub fn disk_id(point: &str) -> String {
    format!("{DISK}{}", point.replace('%', "%25").replace(',', "%2C"))
}

/// Point de montage d'un identifiant de disque.
fn disk_point(id: &str) -> Option<String> {
    id.strip_prefix(DISK)
        .map(|p| p.replace("%2C", ",").replace("%25", "%"))
        .filter(|p| p.starts_with('/'))
}

/// Nom court d'un disque : « Système » pour la racine, sinon le dernier
/// dossier de son point de montage.
pub fn disk_name(point: &str) -> String {
    if point == "/" {
        return crate::i18n::tr("Système").to_string();
    }
    point
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(point)
        .replace('_', " ")
}

fn known(id: &str) -> bool {
    GROUPS
        .iter()
        .any(|(_, _, items)| items.iter().any(|(i, _)| *i == id))
}

fn items(list: &str) -> impl Iterator<Item = &str> {
    list.split(',').map(str::trim).filter(|s| !s.is_empty())
}

/// L'indicateur est montré.
pub fn shown(list: &str, id: &str) -> bool {
    if id.starts_with(DISK) {
        !items(list).any(|i| i.strip_prefix(HIDDEN) == Some(id))
    } else {
        items(list).any(|i| i == id)
    }
}

/// La sélection, un indicateur ajouté ou retiré.
pub fn toggle(list: &str, id: &str) -> String {
    // Un disque s'écrit quand il est retiré, les autres quand ils sont montrés.
    let entry = if id.starts_with(DISK) {
        format!("{HIDDEN}{id}")
    } else {
        id.to_string()
    };
    let mut out: Vec<&str> = items(list).collect();
    match out.iter().position(|i| *i == entry) {
        Some(at) => {
            out.remove(at);
        }
        None => out.push(&entry),
    }
    out.join(",")
}

/// Sélection relue d'un réglage ; vide, la page ne montre que les disques.
pub fn parse(value: &str) -> Result<String, String> {
    let mut out: Vec<&str> = Vec::new();
    for id in items(value) {
        let ok = known(id)
            || id
                .strip_prefix(HIDDEN)
                .is_some_and(|d| disk_point(d).is_some());
        if !ok {
            return Err(crate::tr!(
                "Indicateur inconnu : {id}. Connus : {all}, et -disk:<point de montage> pour retirer un disque.",
                id = id.to_string(),
                all = GROUPS
                    .iter()
                    .flat_map(|(_, _, i)| i.iter().map(|(id, _)| *id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out.join(","))
}

/// Disques retirés, pour les proposer encore même débranchés.
pub fn hidden_disks(list: &str) -> Vec<String> {
    items(list)
        .filter_map(|i| disk_point(i.strip_prefix(HIDDEN)?))
        .collect()
}

/// Place occupée d'un disque (octets).
#[derive(Debug, Clone, PartialEq)]
pub struct Disk {
    pub point: String,
    pub used: u64,
    pub total: u64,
}

/// Relevé de la page. Octets, octets par seconde et pourcentages bruts : le
/// texte se compose à l'affichage.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    pub cpu: f32,
    pub cpu_temp: Option<f32>,
    pub load: f32,
    pub threads: usize,
    pub gpu: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub vram: Option<(u64, u64)>,
    pub down: f64,
    pub up: f64,
    pub ram: (u64, u64),
    pub swap: (u64, u64),
    pub disks: Vec<Disk>,
    pub disk_io: f64,
    pub uptime: u64,
    /// Programmes qui prennent le plus de mémoire : (nom, octets).
    pub top: Vec<(String, u64)>,
}

/// Les programmes changent lentement et coûtent plus cher à lire.
const TOP_EVERY: Duration = Duration::from_secs(4);
/// Programmes gardés ; la page en montre autant qu'il en tient.
const TOP_KEPT: usize = 8;

/// Compteurs entre deux relevés.
#[derive(Debug, Default)]
pub struct Sampler {
    system: systeme::Echantillonneur,
    processes: processus::Sampler,
    top: Vec<(String, u64)>,
    top_at: Option<Instant>,
    /// Un premier relevé a eu lieu : les suivants ont de quoi comparer.
    primed: bool,
}

impl Sampler {
    /// Bloquant. `top` : lire aussi les programmes ; `gpu` : la carte
    /// graphique (`nvidia-smi` est un programme à part).
    pub fn read(&mut self, top: bool, gpu: bool) -> Reading {
        // Processeur et débits se mesurent entre deux relevés : le premier dit
        // zéro, et la courbe partait d'un creux qui n'a pas eu lieu.
        if !std::mem::replace(&mut self.primed, true) {
            self.system.relever(gpu);
            std::thread::sleep(Duration::from_millis(250));
        }
        let r = self.system.relever(gpu);
        if top && self.top_at.is_none_or(|t| t.elapsed() >= TOP_EVERY) {
            self.top = heaviest(
                &processus::sample(&mut self.processes, false),
                &applications::fenetres(),
            );
            self.top_at = Some(Instant::now());
        }
        const MIB: f32 = 1024.0 * 1024.0;
        Reading {
            cpu: r.cpu.total,
            cpu_temp: r.temperature_cpu,
            load: r.charge.0,
            threads: r.cpu.coeurs.len(),
            gpu: r.gpu.map(|g| g.charge),
            gpu_temp: r.gpu.and_then(|g| g.temperature),
            vram: r
                .gpu
                .filter(|g| g.vram_totale > 0.0)
                .map(|g| ((g.vram_utilisee * MIB) as u64, (g.vram_totale * MIB) as u64)),
            down: r.interfaces.iter().map(|i| i.recu).sum(),
            up: r.interfaces.iter().map(|i| i.envoye).sum(),
            ram: (r.memoire.utilisee(), r.memoire.totale),
            swap: (r.memoire.swap_utilise(), r.memoire.swap_total),
            disks: disks(r.montages),
            disk_io: r.disques.iter().map(|d| d.lecture + d.ecriture).sum(),
            uptime: r.allume,
            top: if top { self.top.clone() } else { Vec::new() },
        }
    }
}

/// Disques montés, la racine d'abord ; sans les partitions de démarrage.
fn disks(mounts: Vec<systeme::Montage>) -> Vec<Disk> {
    let mut out: Vec<Disk> = mounts
        .into_iter()
        .filter(|m| m.total > 0 && !m.point.starts_with("/boot") && !m.point.starts_with("/efi"))
        .map(|m| Disk {
            used: m.total.saturating_sub(m.libre),
            total: m.total,
            point: m.point,
        })
        .collect();
    out.sort_by_key(|d| d.point != "/");
    out
}

/// Disques montés, sans attendre un relevé (Réglages). Bloquant.
pub fn mounted() -> Vec<Disk> {
    disks(systeme::montages(
        &std::fs::read_to_string("/proc/mounts").unwrap_or_default(),
    ))
}

/// Applications (tous leurs processus réunis) qui occupent le plus de mémoire.
fn heaviest(procs: &[processus::Proc], windows: &[applications::Fenetre]) -> Vec<(String, u64)> {
    let (apps, background) = applications::regrouper(procs, windows);
    let mut all: Vec<(String, u64)> = Vec::new();
    let mut add = |name: String, mem: u64| match all.iter_mut().find(|(n, _)| *n == name) {
        Some((_, m)) => *m += mem,
        None => all.push((name, mem)),
    };
    for a in apps.into_iter().chain(background).filter(|a| a.mem > 0) {
        // « session-30.scope » réunit le bureau et tout ce qu'il a lancé : ses
        // programmes, un par un.
        if a.fenetres.is_empty() && a.unite.starts_with("session-") {
            for p in procs.iter().filter(|p| a.pids.contains(&p.pid)) {
                add(program_name(&p.name), p.mem);
            }
        } else {
            add(program_name(&a.nom), a.mem);
        }
    }
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all.truncate(TOP_KEPT);
    all
}

/// Nom d'un programme sans ce qui le lance : « foo (app-foo.scope) » → « foo ».
/// Un interpréteur ne dit rien de ce qu'il exécute : le service qui le lance,
/// si. Les programmes du bureau comptent ensemble.
fn program_name(name: &str) -> String {
    let (program, unit) = name.split_once(" (").unwrap_or((name, ""));
    let unit = unit.trim_end_matches(')');
    let interpreter = ["python", "node", "bash", "sh", "perl", "ruby", "java"]
        .iter()
        .any(|i| program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') == *i);
    let short = if interpreter && unit.ends_with(".service") {
        unit
    } else {
        program
    };
    let short = [".service", ".scope", ".slice"]
        .iter()
        .find_map(|s| short.strip_suffix(s))
        .unwrap_or(short)
        .trim();
    if short == "kinesis" || short.starts_with("kinesis_") || short.starts_with("hyprdesk") {
        return "Kinesis".into();
    }
    short.to_string()
}

/// Nom lisible d'un identifiant à l'envers (« com.exemple.outil.server.d617da94 »
/// → « Outil »), quand aucune application installée ne le porte. Les autres
/// noms restent tels quels.
pub fn readable(name: &str) -> String {
    let parts: Vec<&str> = name.split('.').collect();
    let reversed = parts.len() >= 3
        && ["com", "org", "net", "io", "dev", "app", "fr", "de", "me"].contains(&parts[0]);
    if !reversed {
        return name.to_string();
    }
    let empty = |p: &str| {
        ["server", "service", "daemon", "desktop", "client", "app"]
            .contains(&p.to_lowercase().as_str())
            || p.is_empty()
            || (p.len() >= 6 && p.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let word = parts[2..]
        .iter()
        .rev()
        .find(|p| !empty(p))
        .unwrap_or(&parts[1]);
    let mut c = word.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// État de la page : dernier relevé et courbes.
#[derive(Debug, Default)]
pub struct State {
    pub sampler: Arc<Mutex<Sampler>>,
    pub reading: Option<Reading>,
    /// Relevés passés de `cpu`, `gpu` (%) et `net` (octets/s).
    pub history: HashMap<&'static str, VecDeque<f32>>,
    pub at: Option<Instant>,
    /// Un relevé est en route.
    pub busy: bool,
    /// Une carte graphique a déjà répondu : son bloc reste, même si un relevé
    /// la manque.
    pub gpu_seen: bool,
    /// Disques montés, pour les Réglages (la page n'y est pas affichée).
    pub mounted: Vec<String>,
    /// Le choix des indicateurs est ouvert.
    pub editing: bool,
}

/// Au-delà, les courbes repartent de zéro : le temps sans relevé (autre page)
/// ne se voit pas sur une courbe continue.
const GAP: Duration = Duration::from_secs(5);

impl State {
    /// Range un relevé ; `limit` : relevés gardés par courbe.
    pub fn push(&mut self, r: Reading, limit: usize) {
        self.busy = false;
        if self.at.is_some_and(|t| t.elapsed() > GAP) {
            self.history.clear();
        }
        self.gpu_seen |= r.gpu.is_some();
        for (id, v) in [
            ("cpu", Some(r.cpu)),
            ("gpu", r.gpu),
            ("net", Some(r.down as f32)),
        ] {
            let Some(v) = v else { continue };
            let h = self.history.entry(id).or_default();
            h.push_back(v);
            // Deux de plus : le plus ancien sort du graphique avant l'oubli.
            while h.len() > limit + 2 {
                h.pop_front();
            }
        }
        self.reading = Some(r);
        self.at = Some(Instant::now());
    }
}

/// Haut d'une courbe en pourcentage : au large, sans l'écraser.
pub fn percent_scale(max: f32) -> f32 {
    [25.0, 50.0]
        .into_iter()
        .find(|s| max <= s * 0.95)
        .unwrap_or(100.0)
}

/// Haut d'une courbe de débit : 1, 2 ou 5 fois une puissance de dix, dans
/// l'unité affichée ; 100 Kio/s au moins, le bruit du réseau reste au ras.
pub fn rate_scale(max: f32) -> f32 {
    const KIB: f32 = 1024.0;
    let max = max.max(95.0 * KIB) / 0.95;
    let unit = if max > 1000.0 * KIB { KIB * KIB } else { KIB };
    let v = max / unit;
    let ten = 10f32.powf(v.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .find(|s| v <= s * ten * 1.0001)
        .unwrap_or(10.0);
    step * ten * unit
}

/// Un bloc à placer : largeur au moins, et part de ce qui reste (0 : fixe).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Want<T> {
    pub block: T,
    pub min: f32,
    pub weight: f32,
}

/// Répartit les blocs en rangées qui remplissent la largeur `w` : autant par
/// rangée que leurs largeurs minimales le permettent, le reste partagé.
pub fn rows<T: Copy>(wants: &[Want<T>], w: f32, gap: f32) -> Vec<Vec<(T, f32)>> {
    let mut lines: Vec<Vec<Want<T>>> = Vec::new();
    let mut used = 0.0;
    for want in wants {
        match lines.last_mut() {
            Some(line) if used + gap + want.min <= w + 0.5 => {
                used += gap + want.min;
                line.push(*want);
            }
            _ => {
                used = want.min;
                lines.push(vec![*want]);
            }
        }
    }
    lines
        .into_iter()
        .map(|line| {
            let gaps = gap * (line.len() - 1) as f32;
            let total: f32 = line.iter().map(|x| x.weight).sum();
            let fixed: f32 = line.iter().filter(|x| x.weight == 0.0).map(|x| x.min).sum();
            let room = (w - gaps - fixed).max(0.0);
            // Partage selon les parts ; un bloc qui y passerait sous son
            // minimum le garde, les autres se partagent le reste.
            let mut size: Vec<Option<f32>> = line
                .iter()
                .map(|x| (x.weight == 0.0).then_some(x.min))
                .collect();
            let (mut room, mut total) = (room, total);
            loop {
                let short = line
                    .iter()
                    .enumerate()
                    .find(|(i, x)| size[*i].is_none() && room * x.weight / total < x.min - 0.01);
                let Some((i, x)) = short else { break };
                size[i] = Some(x.min.min(room));
                room = (room - x.min).max(0.0);
                total -= x.weight;
            }
            line.iter()
                .zip(size)
                .map(|(x, s)| (x.block, s.unwrap_or_else(|| room * x.weight / total)))
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_selection_se_lit_et_se_change() {
        assert_eq!(parse(DEFAULT).unwrap(), DEFAULT);
        assert!(shown(DEFAULT, "cpu") && !shown(DEFAULT, "net") && !shown(DEFAULT, "swap"));
        let l = toggle(DEFAULT, "net");
        assert!(shown(&l, "net"));
        assert_eq!(toggle(&l, "net"), DEFAULT, "un second appui l'ôte");
        // Tous à la fois : plus de limite à huit.
        let all: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, _, i)| i.iter().map(|(id, _)| *id))
            .collect();
        assert!(all.len() > 9);
        assert_eq!(parse(&all.join(",")).unwrap(), all.join(","));
        // Tout éteint se garde aussi.
        assert_eq!(parse("").unwrap(), "");
        assert_eq!(parse(" cpu , cpu ").unwrap(), "cpu");
        assert!(parse("cpu,typo").is_err());
        assert!(parse("disk:/").is_err(), "un disque ne s'écrit que retiré");
    }

    #[test]
    fn les_disques_se_retirent_un_par_un() {
        let id = disk_id("/run/media/a, b %");
        assert!(shown(DEFAULT, &id), "un disque inconnu se montre");
        let l = toggle(DEFAULT, &id);
        assert!(!shown(&l, &id) && shown(&l, &disk_id("/")));
        assert_eq!(parse(&l).unwrap(), l);
        assert_eq!(hidden_disks(&l), ["/run/media/a, b %"]);
        assert_eq!(toggle(&l, &id), DEFAULT);
        assert_eq!(disk_name("/run/media/moi/Mes_Fichiers"), "Mes Fichiers");
        assert_eq!(disk_name("/home/"), "home");
    }

    #[test]
    fn les_blocs_remplissent_la_largeur() {
        let w = |block, min, weight| Want { block, min, weight };
        let page = [
            w(0, 480.0, 1.75),
            w(1, 480.0, 1.75),
            w(2, 300.0, 1.0),
            w(3, 300.0, 1.0),
        ];
        for (width, lines) in [
            (2508.0, 1),
            (1708.0, 1),
            (1228.0, 2),
            (668.0, 3),
            (300.0, 4),
        ] {
            let r = rows(&page, width, 12.0);
            assert_eq!(r.len(), lines, "{width}");
            for line in &r {
                let sum: f32 =
                    line.iter().map(|x| x.1).sum::<f32>() + 12.0 * (line.len() - 1) as f32;
                assert!((sum - width).abs() < 0.5, "{width} : {line:?}");
            }
            assert_eq!(r.iter().map(Vec::len).sum::<usize>(), 4, "aucun perdu");
        }
        // Un bloc fixe garde sa largeur ; au minimum près, personne dessous.
        let r = rows(&[w(0, 480.0, 1.0), w(1, 96.0, 0.0)], 1000.0, 12.0);
        assert_eq!(r[0][1].1, 96.0);
        let r = rows(&[w(0, 480.0, 1.0), w(1, 300.0, 9.0)], 800.0, 12.0);
        assert!(r[0][0].1 >= 480.0 && r[0][1].1 >= 300.0, "{r:?}");
        assert!(rows::<u8>(&[], 800.0, 12.0).is_empty());
    }

    #[test]
    fn echelles_des_courbes() {
        assert_eq!(percent_scale(7.0), 25.0);
        assert_eq!(percent_scale(25.0), 50.0);
        assert_eq!(percent_scale(99.0), 100.0);
        const MIB: f32 = 1024.0 * 1024.0;
        assert_eq!(rate_scale(0.0), 100.0 * 1024.0);
        assert_eq!(rate_scale(16.0 * MIB), 20.0 * MIB);
        assert_eq!(rate_scale(0.0009 * MIB), 100.0 * 1024.0);
        // L'échelle passe toujours au-dessus du relevé.
        for v in [1.0, 5e4, 9.9e5, 1.1e6, 3e7, 4.8e8] {
            assert!(rate_scale(v) > v, "{v}");
        }
    }

    #[test]
    fn les_courbes_oublient_les_vieux_releves() {
        let mut s = State::default();
        for i in 0..20 {
            s.push(
                Reading {
                    cpu: i as f32,
                    ..Default::default()
                },
                10,
            );
        }
        assert_eq!(s.history["cpu"].len(), 12);
        assert_eq!(s.history["cpu"].back(), Some(&19.0));
        assert!(!s.history.contains_key("gpu"), "sans carte, pas de courbe");
        assert!(!s.gpu_seen);
    }

    #[test]
    fn noms_des_programmes() {
        assert_eq!(program_name("foo (app-foo-12.scope)"), "foo");
        assert_eq!(program_name("lyra.service"), "lyra");
        assert_eq!(program_name("com.example.App"), "com.example.App");
        // L'interpréteur s'efface devant son service, pas devant une fenêtre.
        assert_eq!(program_name("python3 (sonde.service)"), "sonde");
        assert_eq!(program_name("python3.13 (app-x-1.scope)"), "python3.13");
        for desk in [
            "kinesis",
            "hyprdesk-index (hyprdesk-index-1-2.scope)",
            "hyprdesk",
        ] {
            assert_eq!(program_name(desk), "Kinesis");
        }
        assert_eq!(readable("com.exemple.outil.server.d617da94"), "Outil");
        assert_eq!(readable("org.gnome.Nautilus"), "Nautilus");
        assert_eq!(readable("com.spotify.Client"), "Spotify");
        assert_eq!(readable("org.kde.desktop"), "Kde");
        for same in ["firefox", "Tableur 2.0.1", "copyq"] {
            assert_eq!(readable(same), same);
        }
    }

    #[test]
    fn releve_reel_sans_planter() {
        let mut s = Sampler::default();
        let r = s.read(false, false);
        assert!(r.ram.1 > 0 && r.threads > 0);
        assert!(r.top.is_empty());
    }
}
