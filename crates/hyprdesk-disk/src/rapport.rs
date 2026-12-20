//! Le résultat dans le terminal (`--print`, `--json`).

use std::path::Path;
use std::process::ExitCode;

use hyprdesk_disk::analyse::{Analyse, CATEGORIES, Mesure, Poids, Suivi};
use hyprdesk_i18n::tr;
use hyprdesk_preview::dirstats::{files_label, percent, short_size};
use serde_json::{Value, json};

/// Dossiers et fichiers écrits au plus.
const LIGNES: usize = 15;

pub fn ecrire(dossier: &Path, m: Mesure, en_json: bool) -> ExitCode {
    let a = match Analyse::parcourir(dossier, &Suivi::default()) {
        Ok(Some(a)) => a,
        Ok(None) => return ExitCode::FAILURE,
        Err(e) => {
            eprintln!("hyprdisk : {} : {e}", dossier.display());
            return ExitCode::FAILURE;
        }
    };
    if en_json {
        println!("{:#}", objet(&a, m));
    } else {
        println!("{}", texte(&a, m).join("\n"));
    }
    ExitCode::SUCCESS
}

/// Le total : « au moins … » si quelque chose manque au compte.
pub fn total(a: &Analyse, i: u32, m: Mesure) -> String {
    let t = a.dossier(i).total;
    let (files, size) = (files_label(t.fichiers), short_size(t.taille(m)));
    if a.complete() {
        tr!("{files} · {size}", files = files, size = size)
    } else {
        tr!("au moins {files} · {size}", files = files, size = size)
    }
}

/// Ce qui manque au compte.
pub fn notes(a: &Analyse) -> Vec<String> {
    let mut v = Vec::new();
    if a.autres_disques > 0 {
        v.push(tr!(
            "{n} dossier(s) d'un autre disque non comptés",
            n = a.autres_disques
        ));
    }
    if a.illisibles > 0 {
        v.push(tr!(
            "{n} élément(s) illisible(s) non comptés",
            n = a.illisibles
        ));
    }
    v
}

fn texte(a: &Analyse, m: Mesure) -> Vec<String> {
    let tout = a.dossier(0).total.taille(m);
    let ligne = |taille: u64, nom: &str| {
        format!(
            "{:>10}  {:>6}  {nom}",
            short_size(taille),
            percent(taille, tout)
        )
    };
    let mut v = vec![format!("{} : {}", a.racine().display(), total(a, 0, m))];
    v.extend([String::new(), tr("Par type de fichiers").to_string()]);
    let types = a.types(0);
    v.extend(
        CATEGORIES
            .iter()
            .zip(types)
            .filter(|(_, p)| p.fichiers > 0)
            .map(|(c, p)| ligne(p.taille(m), tr(c.label()))),
    );
    v.extend([String::new(), tr("Par dossier").to_string()]);
    v.extend(a.enfants(0, m).into_iter().take(LIGNES).map(|e| {
        let d = a.dossier(e);
        ligne(d.total.taille(m), &d.nom.to_string_lossy())
    }));
    v.extend([String::new(), tr("Plus gros fichiers").to_string()]);
    v.extend(a.gros(0, None, m, LIGNES).into_iter().map(|f| {
        let c = a.chemin_fichier(f);
        let c = c.strip_prefix(a.racine()).unwrap_or(&c);
        ligne(f.taille(m), &c.display().to_string())
    }));
    let n = notes(a);
    if !n.is_empty() {
        v.push(String::new());
        v.extend(n);
    }
    v
}

fn objet(a: &Analyse, m: Mesure) -> Value {
    let poids = |nom: String, p: Poids| json!({ "name": nom, "disk": p.disque, "size": p.apparent, "files": p.fichiers });
    let t = a.dossier(0).total;
    json!({
        "root": a.racine().to_string_lossy(),
        "disk": t.disque,
        "size": t.apparent,
        "files": t.fichiers,
        "dirs": a.sous_dossiers(0),
        "complete": a.complete(),
        "unreadable": a.illisibles,
        "other_fs": a.autres_disques,
        "types": CATEGORIES.iter().zip(a.types(0))
            .map(|(c, p)| poids(format!("{c:?}").to_lowercase(), p)).collect::<Vec<_>>(),
        "folders": a.enfants(0, m).into_iter()
            .map(|e| a.dossier(e))
            .map(|d| poids(d.nom.to_string_lossy().into_owned(), d.total)).collect::<Vec<_>>(),
        "largest_files": a.gros(0, None, m, 100).into_iter()
            .map(|f| json!({ "path": a.chemin_fichier(f).to_string_lossy(), "disk": f.disque, "size": f.apparent }))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texte_et_json() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("films")).unwrap();
        std::fs::write(t.path().join("films/a.mkv"), vec![1u8; 2 << 20]).unwrap();
        let a = Analyse::parcourir(t.path(), &Suivi::default())
            .unwrap()
            .unwrap();
        let v = texte(&a, Mesure::Apparente);
        assert!(v[0].ends_with("1 fichier · 2,0 Mo"), "{}", v[0]);
        assert!(v.iter().any(|l| l.ends_with("100 %  Vidéos")), "{v:#?}");
        assert!(v.iter().any(|l| l.ends_with("films/a.mkv")));
        let j = objet(&a, Mesure::Apparente);
        assert_eq!(j["size"], 2 << 20);
        assert_eq!(j["types"][1]["name"], "videos");
        assert_eq!(j["folders"][0]["name"], "films");
        assert_eq!(j["complete"], true);
    }
}
