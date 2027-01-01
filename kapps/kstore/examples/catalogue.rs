//! Indexe le catalogue de la machine dans une base jetable et y cherche :
//! `cargo run --release -p hyprdesk-store --example catalogue -- <base.sqlite>
//!  [--collections <dossier swcatalog>] [mots…]`.

use hyprdesk_store::catalogue::{self, Racines, Requete};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let base = args.remove(0);
    let mut racines = Racines::systeme();
    if let Some(i) = args.iter().position(|a| a == "--collections") {
        let d = std::path::PathBuf::from(args.remove(i + 1));
        args.remove(i);
        racines.collections = vec![d.join("xml")];
        racines.icones = vec![d.join("icons")];
    }
    hyprdesk_store::langue::choisir();
    let c = hyprdesk_store::stockage::Catalogue::ouvrir(base.as_ref()).expect("base");
    let r = hyprdesk_store::Registre::systeme();
    let rapport = catalogue::indexer(&c, &r, &racines).expect("indexation");
    println!(
        "index {} : {} applications en {} ms",
        if rapport.refait {
            "refait"
        } else {
            "inchangé"
        },
        rapport.applications,
        rapport.millisecondes
    );
    for (f, n) in &rapport.collections {
        println!("  {} : {n:?}", f.display());
    }
    let tout = c.applications().unwrap();
    let apps = tout.iter().filter(|a| a.est_application()).count();
    let multi = tout
        .iter()
        .filter(|a| a.identite.appstream_ids.len() > 1)
        .count();
    let desktop = tout
        .iter()
        .filter(|a| a.identite.id.starts_with("desktop:"))
        .count();
    let icones = tout.iter().filter(|a| a.metadata.icon.is_some()).count();
    println!(
        "{apps} applications ({} au total), {desktop} depuis une Desktop Entry seule, {multi} rapprochements d'identifiants, {icones} avec icône",
        tout.len()
    );
    for m in &args {
        let t = std::time::Instant::now();
        let v = c
            .chercher(&Requete {
                texte: m.clone(),
                ..Default::default()
            })
            .unwrap();
        println!("« {m} » : {} en {:?}", v.len(), t.elapsed());
        for a in v.iter().take(5) {
            let vs: Vec<String> = a
                .identite
                .variants
                .iter()
                .map(|(p, _)| format!("{}:{}/{}", p.backend.as_str(), p.source_id, p.native_id))
                .collect();
            println!(
                "    {} — {} — {} {:?} icône={:?}",
                a.identite.id, a.metadata.name, a.metadata.summary, vs, a.metadata.icon
            );
        }
    }
}
