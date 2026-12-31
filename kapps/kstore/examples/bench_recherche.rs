//! Mesure de la recherche locale (§11.1, STORE.4) : 50 000 applications à
//! deux variantes chacune (100 000 variantes indexées), 1 000 requêtes
//! d'un à trois mots, p50 / p95 / max.
//! `cargo run --release -p hyprdesk-store --example bench_recherche -- <base.sqlite>`

use hyprdesk_store::catalogue::{AppCatalogue, Requete};
use hyprdesk_store::modele::{
    AppIdentity, AppMetadata, BackendId, LienProvenance, PackageRef, Scope,
};

const MOTS: &[&str] = &[
    "audio", "video", "editor", "player", "notes", "image", "photo", "music", "office", "text",
    "code", "terminal", "browser", "mail", "chat", "game", "chess", "paint", "draw", "scan",
    "backup", "sync", "torrent", "map", "weather", "clock", "calendar", "book", "reader", "pdf",
    "lecteur", "éditeur", "musique", "dessin", "jeu", "carte", "météo", "horloge", "courriel",
    "système",
];

/// Générateur pseudo-aléatoire déterministe (xorshift).
struct Hasard(u64);
impl Hasard {
    fn n(&mut self, max: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % max as u64) as usize
    }
    fn mot(&mut self) -> &'static str {
        MOTS[self.n(MOTS.len())]
    }
}

fn main() {
    let base = std::env::args().nth(1).expect("base");
    let _ = std::fs::remove_file(&base);
    let c = hyprdesk_store::stockage::Catalogue::ouvrir(base.as_ref()).expect("base");
    let mut h = Hasard(0x9e3779b97f4a7c15);
    let cats = [
        "AudioVideo",
        "Development",
        "Graphics",
        "Office",
        "Game",
        "Network",
        "Utility",
    ];
    let t = std::time::Instant::now();
    let apps: Vec<AppCatalogue> = (0..50_000)
        .map(|i| {
            let nom = format!("{} {} {i}", h.mot(), h.mot());
            let id = format!("org.exemple{}.App{i}", h.n(500));
            let var = |b: BackendId, src: &str, nat: String| {
                (
                    PackageRef {
                        backend: b,
                        source_id: src.into(),
                        native_id: nat,
                        arch: None,
                        branch: None,
                        scope: Scope::System,
                    },
                    LienProvenance::AppStream {
                        source_id: src.into(),
                    },
                )
            };
            AppCatalogue {
                identite: AppIdentity {
                    id: id.clone(),
                    appstream_ids: vec![id.clone()],
                    aliases: vec![],
                    variants: vec![
                        var(BackendId::Pacman, "extra", format!("paquet-{i}")),
                        var(
                            BackendId::Flatpak,
                            "flathub",
                            format!("app/{id}/x86_64/stable"),
                        ),
                    ],
                },
                kind: "desktop-application".into(),
                metadata: AppMetadata {
                    name: nom,
                    summary: format!("{} {} {} pour {}", h.mot(), h.mot(), h.mot(), h.mot()),
                    categories: vec![cats[h.n(cats.len())].into()],
                    license: Some("GPL-3.0".into()),
                    ..Default::default()
                },
                developpeur: None,
                icone_distante: None,
                mots_cles: vec![h.mot().into()],
                lanceurs: vec![],
            }
        })
        .collect();
    c.ecrire_index(&apps, &[], "bench").unwrap();
    println!(
        "index : 50 000 applications, 100 000 variantes en {:?}",
        t.elapsed()
    );
    let mut durees = Vec::new();
    for i in 0..1000 {
        let n = 1 + h.n(3);
        let mut texte: Vec<String> = (0..n).map(|_| h.mot().to_string()).collect();
        // Une requête sur trois en préfixe (frappe en cours).
        if i % 3 == 0 {
            let m = &mut texte[0];
            let k = m.char_indices().nth(3).map_or(m.len(), |(k, _)| k);
            m.truncate(k);
        }
        let q = Requete {
            texte: texte.join(" "),
            categorie: (i % 5 == 0).then(|| cats[h.n(cats.len())].to_string()),
            limite: 200,
            ..Default::default()
        };
        let t = std::time::Instant::now();
        let r = c.chercher(&q).unwrap();
        durees.push(t.elapsed());
        std::hint::black_box(r);
    }
    durees.sort();
    let p = |q: f64| durees[((durees.len() as f64 * q) as usize).min(durees.len() - 1)];
    println!(
        "1 000 requêtes (≤ 200 résultats) : p50 {:?}, p95 {:?}, max {:?}",
        p(0.5),
        p(0.95),
        durees.last().unwrap()
    );
}
