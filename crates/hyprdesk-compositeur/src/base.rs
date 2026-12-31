//! `kinesis.db`, la base où Kinesis et son bureau rangent leurs réglages.
//!
//! Pendant une session, Kinesis seul ouvre la base. On lui parle par la socket
//! que nomme [`VARIABLE`] : une demande par ligne, en JSON, et une réponse par
//! connexion (`docs/KINESIS-DB.md` de Kinesis). Hors session, le programme
//! `kinesis` lit et écrit la base lui-même (`kinesis domain`).
//!
//! Ici, le transport seul : des lignes de texte, aucun domaine imposé. Les
//! applications autonomes prennent cette crate, qui reste sans dépendance ; les
//! demandes typées sont dans `src/kinesis_db.rs`.

use std::io;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::Duration;

use crate::bureau::{Bureau, bureau};

/// Variable de la session qui nomme la socket de Kinesis.
pub const VARIABLE: &str = "KINESIS_SOCKET";

/// Le domaine du bureau dans la base.
pub const DOMAINE: &str = "desktop";

/// Une réponse se fait attendre : Kinesis est figé ou s'arrête.
#[cfg(unix)]
const PATIENCE: Duration = Duration::from_secs(5);
/// Après une demande sans réponse, les suivantes n'attendent plus autant : une
/// commande en fait une dizaine. Une seule réponse rend la patience entière.
#[cfg(unix)]
const PATIENCE_COURTE: Duration = Duration::from_millis(500);
#[cfg(unix)]
static MUET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Par où passer pour atteindre la base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acces {
    /// La socket de la session en cours.
    Prise(PathBuf),
    /// Hors session : le programme `kinesis`.
    Programme(PathBuf),
}

/// L'accès à la base ; `None` sur hyprdesk, ou sans Kinesis installé.
pub fn acces() -> Option<Acces> {
    if bureau() != Bureau::Kinesis {
        return None;
    }
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    let prise = trouver_prise(
        var(VARIABLE).map(Into::into),
        var("XDG_RUNTIME_DIR").map(Into::into),
        var("WAYLAND_DISPLAY").map(Into::into),
    );
    prise
        .map(Acces::Prise)
        .or_else(|| crate::programme_kinesis("kinesis").map(Acces::Programme))
}

/// Un service lancé par D-Bus ou systemd peut ne pas avoir la variable :
/// Kinesis range sa socket au nom de son affichage Wayland.
fn trouver_prise(
    nommee: Option<PathBuf>,
    runtime: Option<PathBuf>,
    affichage: Option<PathBuf>,
) -> Option<PathBuf> {
    nommee.or_else(|| {
        let nom = format!("kinesis-{}.sock", affichage?.file_name()?.to_str()?);
        Some(runtime?.join(nom)).filter(|p| p.exists())
    })
}

/// Envoie une demande et rend sa réponse, sans la fin de ligne.
#[cfg(unix)]
pub fn demander(prise: &Path, demande: &str) -> io::Result<String> {
    use std::sync::atomic::Ordering::Relaxed;
    let patience = match MUET.load(Relaxed) {
        true => PATIENCE_COURTE,
        false => PATIENCE,
    };
    let r = demander_en(prise, demande, patience);
    MUET.store(r.as_ref().is_err_and(sans_reponse), Relaxed);
    r
}

/// Le délai est passé : rien à voir avec un refus ou une absence.
#[cfg(unix)]
fn sans_reponse(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

#[cfg(unix)]
fn demander_en(prise: &Path, demande: &str, patience: Duration) -> io::Result<String> {
    use std::io::{BufRead, BufReader, Write};
    let mut flux = std::os::unix::net::UnixStream::connect(prise)?;
    flux.set_read_timeout(Some(patience))?;
    flux.set_write_timeout(Some(patience))?;
    flux.write_all(format!("{demande}\n").as_bytes())?;
    let mut reponse = String::new();
    BufReader::new(flux).read_line(&mut reponse)?;
    if !reponse.ends_with('\n') {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Kinesis a fermé la connexion sans répondre",
        ));
    }
    reponse.pop();
    Ok(reponse)
}

/// Garde la connexion et rend chaque ligne qui vient (`watch`). Bloquant : la
/// fin du parcours dit que Kinesis n'est plus là, ou qu'on lit trop lentement.
#[cfg(unix)]
pub fn suivre(
    prise: &Path,
    demande: &str,
) -> io::Result<impl Iterator<Item = io::Result<String>> + use<>> {
    use std::io::{BufRead, BufReader, Write};
    let mut flux = std::os::unix::net::UnixStream::connect(prise)?;
    flux.write_all(format!("{demande}\n").as_bytes())?;
    Ok(BufReader::new(flux).lines())
}

/// HyprTerm se compile aussi pour Windows, où il n'y a pas de Kinesis.
#[cfg(not(unix))]
pub fn demander(_: &Path, _: &str) -> io::Result<String> {
    Err(io::ErrorKind::Unsupported.into())
}

/// `kinesis domain …` hors session : sa sortie, ou ce qu'il dit de l'échec.
pub fn commande(programme: &Path, arguments: &[&str]) -> io::Result<String> {
    let sortie = std::process::Command::new(programme)
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .output()?;
    if sortie.status.success() {
        return Ok(String::from_utf8_lossy(&sortie.stdout).into_owned());
    }
    let dit = String::from_utf8_lossy(&sortie.stderr);
    let dit = dit.trim().trim_start_matches("Error: ");
    Err(io::Error::other(dit.to_string()))
}

/// Un nom de domaine en texte JSON. Kinesis n'y admet que `a-z`, `0-9`, `-`,
/// `_` et `.` : rien à protéger.
pub fn demande_de_lecture(domaine: &str) -> String {
    format!("{{\"read-domain\":{{\"domain\":\"{domaine}\"}}}}")
}

/// Les valeurs d'un domaine, en JSON tel que Kinesis l'écrit.
pub fn lire_domaine(acces: &Acces, domaine: &str) -> io::Result<String> {
    match acces {
        Acces::Prise(p) => demander(p, &demande_de_lecture(domaine)),
        Acces::Programme(p) => commande(p, &["domain", "read", domaine]),
    }
}

/// Un réglage simple du bureau (texte ou nombre), lu avant tout le reste :
/// langue, moteur de rendu. `None` sur hyprdesk, qui le lit dans ses fichiers.
pub fn reglage(nom: &str) -> Option<String> {
    chercher(&lire_domaine(&acces()?, DOMAINE).ok()?, nom)
}

/// Le Lua personnel du bureau et ses modules, bout à bout : de quoi y chercher
/// une ligne avant tout le reste, pas de quoi l'exécuter.
pub fn lua_du_bureau() -> Option<String> {
    let json = match &acces()? {
        Acces::Prise(p) => demander(p, &format!("{{\"read-lua\":{{\"domain\":\"{DOMAINE}\"}}}}")),
        Acces::Programme(p) => commande(p, &["domain", "lua", DOMAINE]),
    };
    Some(lignes(&json.ok()?))
}

/// Un texte JSON dont les fins de ligne et les guillemets sont rendus.
fn lignes(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let mut suite = json.chars();
    while let Some(c) = suite.next() {
        match c {
            '\\' => match suite.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => {}
            },
            // Chaque texte commence et finit une ligne.
            '"' => out.push('\n'),
            c => out.push(c),
        }
    }
    out
}

/// La valeur de `nom`, ou de `groupe.nom`, dans un texte JSON : une chaîne ou
/// un nombre. Dans une chaîne JSON un guillemet est échappé : `nom":` n'y est
/// jamais une clé.
fn chercher(json: &str, nom: &str) -> Option<String> {
    let cle = format!("{nom}\"");
    json.match_indices(&cle).find_map(|(i, _)| {
        if !json[..i].ends_with(['"', '.']) {
            return None;
        }
        let suite = json[i + cle.len()..].trim_start().strip_prefix(':')?;
        let suite = suite.trim_start();
        match suite.strip_prefix('"') {
            Some(texte) => Some(texte[..texte.find('"')?].to_string()),
            None => {
                let fin = suite
                    .find(|c: char| !c.is_ascii_digit() && c != '.')
                    .unwrap_or(suite.len());
                (fin > 0).then(|| suite[..fin].to_string())
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_prise_nommee_puis_celle_de_l_affichage() {
        let d = std::env::temp_dir().join(format!("hyprdesk-prise-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let prise = d.join("kinesis-wayland-7.sock");
        std::fs::write(&prise, "").unwrap();
        let chercher = |nommee: Option<&str>, affichage: &str| {
            trouver_prise(
                nommee.map(Into::into),
                Some(d.clone()),
                Some(affichage.into()),
            )
        };
        assert_eq!(
            chercher(Some("/a.sock"), "wayland-7"),
            Some("/a.sock".into())
        );
        assert_eq!(chercher(None, "wayland-7"), Some(prise.clone()));
        // Un affichage donné par son chemin.
        assert_eq!(chercher(None, "/run/user/1/wayland-7"), Some(prise));
        assert_eq!(chercher(None, "wayland-8"), None);
        assert_eq!(trouver_prise(None, None, None), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn une_prise_muette_rend_une_erreur_jamais_une_absence() {
        let d = std::env::temp_dir().join(format!("hyprdesk-muet-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let prise = d.join("k.sock");
        // Il accepte la connexion et ne répond pas, comme un Kinesis figé.
        let _ecoute = std::os::unix::net::UnixListener::bind(&prise).unwrap();
        let e = demander_en(&prise, "\"state\"", Duration::from_millis(50)).unwrap_err();
        assert!(sans_reponse(&e), "{e:?}");
        let absente = demander_en(&d.join("x"), "\"state\"", PATIENCE).unwrap_err();
        assert!(!sans_reponse(&absente));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn un_reglage_se_lit_sans_analyseur() {
        let json = r#"{"domain":{"version":1,"batch":3,"values":{"icon":[{"label":"mon language\":\"de"}],"language":"fr","panorama.languages":"x","performance.worker_threads":4,"render.renderer":"gl"}}}"#;
        assert_eq!(chercher(json, "language").as_deref(), Some("fr"));
        assert_eq!(chercher(json, "worker_threads").as_deref(), Some("4"));
        assert_eq!(chercher(json, "renderer").as_deref(), Some("gl"));
        assert_eq!(chercher(json, "absent"), None);
        // La forme de `kinesis domain read`.
        let json = "{\n  \"values\": {\n    \"language\": \"en\"\n  }\n}";
        assert_eq!(chercher(json, "language").as_deref(), Some("en"));
    }

    #[test]
    fn les_lignes_d_un_lua_en_json() {
        let json = r#"{"lua":{"entry":"a.lua","sources":{"a.lua":"-- c:\\x\nhd.config({ language = \"fr\" })"}}}"#;
        let lu = lignes(json);
        assert!(lu.lines().any(|l| l == "-- c:\\x"), "{lu}");
        assert!(lu.lines().any(|l| l == "hd.config({ language = \"fr\" })"));
    }

    #[cfg(unix)]
    #[test]
    fn une_ligne_demandee_une_ligne_rendue() {
        use std::io::{BufRead, BufReader, Write};
        let d = std::env::temp_dir().join(format!("hyprdesk-ligne-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let prise = d.join("k.sock");
        let serveur = std::os::unix::net::UnixListener::bind(&prise).unwrap();
        let fil = std::thread::spawn(move || {
            let mut recues = Vec::new();
            for reponse in ["\"done\"\n", "", "\"done\"\n{\"changed\":1}\n"] {
                let (mut flux, _) = serveur.accept().unwrap();
                let mut ligne = String::new();
                BufReader::new(flux.try_clone().unwrap())
                    .read_line(&mut ligne)
                    .unwrap();
                recues.push(ligne);
                flux.write_all(reponse.as_bytes()).unwrap();
            }
            recues
        });
        assert_eq!(demander(&prise, "\"a\"").unwrap(), "\"done\"");
        let muet = demander(&prise, "\"b\"").unwrap_err();
        assert_eq!(muet.kind(), io::ErrorKind::UnexpectedEof);
        let suite: Vec<String> = suivre(&prise, "\"c\"")
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(suite, ["\"done\"", "{\"changed\":1}"]);
        assert_eq!(fil.join().unwrap(), ["\"a\"\n", "\"b\"\n", "\"c\"\n"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
