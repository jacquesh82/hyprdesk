//! Où sont rangés les réglages du bureau.
//!
//! hyprdesk les tient dans deux fichiers : `hyprdesk/settings.lua`, écrit par
//! les Réglages, et `hyprdesk.lua`, écrit à la main. kinesis_desktop les tient
//! dans `kinesis.db`, au domaine [`DOMAINE`] : les premiers en valeurs
//! ([`super::valeurs`]), le second comme le Lua du domaine. Rien n'est alors
//! écrit dans `~/.config/kinesis`.
//!
//! Tout le code nomme ces réglages par leur chemin, le même sur les deux
//! bureaux ; seules les fonctions d'ici savent où ils sont. Une configuration
//! désignée ailleurs (`$HYPRDESK_CONFIG`, archive importée, essai) reste un
//! fichier.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::valeurs;
use crate::compositeur::base::{self, Acces, DOMAINE};
use crate::compositeur::bureau;
use crate::kinesis_db::{Base, Depot as Valeurs, Domaine, Lot, Programme};

/// La version des noms rangés dans la base. Elle change si un nom change de
/// sens, avec la reprise des anciens.
const VERSION: u32 = 1;

const PERSO: &str = "hyprdesk.lua";
const REGLAGES: &str = "hyprdesk/settings.lua";
/// Entre deux connexions pour suivre la base.
const REPRISE: std::time::Duration = std::time::Duration::from_secs(2);
/// Un fichier repris dans la base garde son contenu sous ce nom.
const REPRIS: &str = "avant-kinesis-db";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    Reglages,
    Perso,
}

/// Les réglages de kinesis_desktop dans la base ; `dossier` est celui où ils
/// seraient en fichiers.
struct Depot {
    base: Base,
    dossier: PathBuf,
}

/// Le dépôt qui tient `chemin`, s'il n'est pas un fichier.
fn depot(chemin: &Path) -> Option<(Depot, Piece)> {
    if bureau::bureau() != bureau::Bureau::Kinesis {
        return None;
    }
    let dossier = bureau::dossier_config();
    let piece = piece(&dossier, chemin)?;
    let base = Base::ouvrir()?;
    Some((Depot { base, dossier }, piece))
}

fn piece(dossier: &Path, chemin: &Path) -> Option<Piece> {
    match chemin.strip_prefix(dossier).ok()?.to_str()? {
        PERSO => Some(Piece::Perso),
        REGLAGES => Some(Piece::Reglages),
        _ => None,
    }
}

/// Vrai si `chemin` est tenu dans la base.
pub fn dans_la_base(chemin: &Path) -> bool {
    depot(chemin).is_some()
}

/// Le contenu de `chemin`, fichier ou base. `NotFound` : il n'y a rien ; toute
/// autre erreur : on ne sait pas, et rien ne doit être écrit à la place.
pub fn lire(chemin: &Path) -> io::Result<String> {
    match depot(chemin) {
        Some((d, p)) => d.lire(p),
        None => std::fs::read_to_string(chemin),
    }
}

/// [`lire`], ce qui est absent en `None`.
pub fn lire_si_present(chemin: &Path) -> io::Result<Option<String>> {
    match lire(chemin) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Vrai si `chemin` existe, ou si on ne peut pas le savoir.
pub fn existe(chemin: &Path) -> bool {
    match depot(chemin) {
        Some((d, p)) => !matches!(d.lire(p), Err(e) if e.kind() == io::ErrorKind::NotFound),
        None => chemin.is_file(),
    }
}

/// Range `contenu` dans la base. `false` : `chemin` est un fichier, rien n'est
/// fait.
pub fn ecrire(chemin: &Path, contenu: &[u8], motif: &str) -> io::Result<bool> {
    let Some((d, p)) = depot(chemin) else {
        return Ok(false);
    };
    let texte = std::str::from_utf8(contenu).map_err(io::Error::other)?;
    d.ecrire(p, texte, motif).map(|()| true)
}

/// Oublie `chemin`, dans la base ou sur le disque.
pub fn supprimer(chemin: &Path, motif: &str) -> io::Result<()> {
    match depot(chemin) {
        Some((d, p)) => d.ecrire(p, "", motif),
        None => std::fs::remove_file(chemin),
    }
}

/// Les modules que le Lua personnel charge par `require`, rangés avec lui.
pub fn modules(config_path: &Path) -> BTreeMap<String, String> {
    depot(config_path)
        .and_then(|(d, _)| d.programme().ok().flatten())
        .map(|p| {
            p.sources
                .into_iter()
                .filter(|(n, _)| *n != p.entry)
                .collect()
        })
        .unwrap_or_default()
}

/// Écrit dans `dossier` le Lua personnel et ses modules, pour les modifier.
/// Rend les fichiers écrits ; aucun n'est remplacé.
pub fn exporter(config_path: &Path, dossier: &Path) -> io::Result<Vec<PathBuf>> {
    let (d, _) = depot(config_path).ok_or_else(|| en_fichiers(config_path))?;
    let programme = d.programme()?.ok_or_else(absent)?;
    // Une clé vient de la base : elle ne sort pas du dossier.
    let cibles = programme.sources.iter().map(|(nom, source)| {
        let sain = Path::new(nom)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        sain.then(|| (dossier.join(nom), source))
            .ok_or_else(|| io::Error::other(nom.clone()))
    });
    let mut faits = Vec::new();
    for (cible, source) in cibles.collect::<io::Result<Vec<_>>>()? {
        std::fs::create_dir_all(cible.parent().unwrap_or(dossier))?;
        let mut f = std::fs::File::create_new(&cible)?;
        io::Write::write_all(&mut f, source.as_bytes())?;
        faits.push(cible);
    }
    Ok(faits)
}

/// Range le Lua personnel : un fichier, ou un dossier rendu par [`exporter`]
/// (`hyprdesk.lua` et ses modules). Rend le nombre de textes rangés.
pub fn importer(config_path: &Path, de: &Path, motif: &str) -> io::Result<usize> {
    let (d, _) = depot(config_path).ok_or_else(|| en_fichiers(config_path))?;
    d.importer(de, motif)
}

fn en_fichiers(config_path: &Path) -> io::Error {
    io::Error::other(crate::tr!(
        "cette configuration est un fichier, à modifier directement : {p}",
        p = config_path.display()
    ))
}

/// Où dire à l'utilisateur que sont ses réglages.
pub fn ou(chemin: &Path) -> String {
    if dans_la_base(chemin) {
        let base = bureau::dossier_config().join("kinesis.db");
        crate::tr!("{p} (domaine {d})", p = base.display(), d = DOMAINE)
    } else {
        chemin.display().to_string()
    }
}

/// Reprend dans la base les fichiers d'avant, s'il y en a, et les renomme. Ce
/// que la base tient déjà n'est pas touché. Rend les fichiers repris.
pub fn reprendre(config_path: &Path) -> io::Result<Vec<PathBuf>> {
    match depot(config_path) {
        Some((d, _)) => d.reprendre(),
        None => Ok(Vec::new()),
    }
}

/// Appelle `reveil` à chaque changement des réglages dans la base, quel qu'en
/// soit l'auteur (Réglages, bureau, `kinesis domain`), et à chaque connexion :
/// ce qui a changé avant elle n'est annoncé à personne. S'arrête quand `reveil`
/// rend `false`. Sans effet si la configuration est en fichiers, que veille
/// l'appelant, ou hors session.
pub fn suivre(config_path: &Path, reveil: impl Fn() -> bool + Send + 'static) {
    let Some((d, _)) = depot(config_path) else {
        return;
    };
    let Acces::Prise(prise) = d.base.acces().clone() else {
        return;
    };
    let fil = std::thread::Builder::new().name("kinesis-db".into());
    let _ = fil.spawn(move || veiller(&prise, reveil));
}

fn veiller(prise: &Path, reveil: impl Fn() -> bool) {
    let demande = serde_json::json!({ "watch": { "domains": [DOMAINE] } }).to_string();
    loop {
        match base::suivre(prise, &demande) {
            Ok(lignes) => {
                for ligne in lignes {
                    match ligne {
                        Ok(l) if l.starts_with("{\"error\"") => {
                            tracing::warn!("kinesis.db : {l}");
                            return;
                        }
                        Ok(_) if reveil() => {}
                        Ok(_) => return,
                        Err(_) => break,
                    }
                }
            }
            Err(e) => tracing::debug!("kinesis.db : {e}"),
        }
        // Kinesis se sépare d'un programme trop lent, ou s'arrête.
        std::thread::sleep(REPRISE);
    }
}

fn absent() -> io::Error {
    io::ErrorKind::NotFound.into()
}

/// Renomme un fichier que la base tient désormais. Un échec (dossier en lecture
/// seule) n'empêche rien : la base passe avant lui.
pub(crate) fn mettre_de_cote(p: &Path) {
    if p.is_file()
        && let Err(e) = std::fs::rename(p, repris(p))
    {
        tracing::warn!("{} : {e}", p.display());
    }
}

fn repris(p: &Path) -> PathBuf {
    let mut nom = p.as_os_str().to_owned();
    nom.push(format!(".{REPRIS}"));
    nom.into()
}

impl Depot {
    fn fichier(&self, p: Piece) -> PathBuf {
        self.dossier.join(match p {
            Piece::Reglages => REGLAGES,
            Piece::Perso => PERSO,
        })
    }

    fn domaine(&self) -> io::Result<Domaine> {
        let d = self.base.lire(DOMAINE)?;
        if d.version > VERSION {
            return Err(io::Error::other(crate::tr!(
                "réglages écrits par un bureau plus récent (version {v}) : mettre celui-ci à jour",
                v = d.version
            )));
        }
        Ok(d)
    }

    fn programme(&self) -> io::Result<Option<Programme>> {
        Ok(self.base.lire_lua(DOMAINE)?)
    }

    /// Tant que la base ne tient rien, un fichier d'avant vaut encore.
    fn lire(&self, p: Piece) -> io::Result<String> {
        match p {
            Piece::Reglages => {
                let d = self.domaine()?;
                if d.version == 0 {
                    return std::fs::read_to_string(self.fichier(p));
                }
                if d.values.is_empty() {
                    return Err(absent());
                }
                valeurs::en_lua(&d.values).map_err(io::Error::other)
            }
            Piece::Perso => match self.programme()? {
                Some(l) => l
                    .sources
                    .get(&l.entry)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .ok_or_else(absent),
                None => std::fs::read_to_string(self.fichier(p)),
            },
        }
    }

    fn ecrire(&self, p: Piece, texte: &str, motif: &str) -> io::Result<()> {
        match p {
            Piece::Reglages => {
                let voulues = valeurs::du_lua(texte).map_err(io::Error::other)?;
                let d = self.domaine()?;
                let values = valeurs::ecart(&d.values, voulues);
                if values.is_empty() && d.version == VERSION {
                    return Ok(());
                }
                let depot = Valeurs {
                    version: VERSION,
                    from: (d.version < VERSION).then_some(d.version),
                    values,
                };
                self.base.configurer(&Lot {
                    reason: motif.to_string(),
                    domains: [(DOMAINE.to_string(), depot)].into(),
                    ..Default::default()
                })?;
                // La première écriture part du fichier d'avant : il a servi.
                if d.version == 0 {
                    mettre_de_cote(&self.fichier(p));
                }
            }
            Piece::Perso => {
                let mut sources = self.programme()?.map(|l| l.sources).unwrap_or_default();
                sources.insert(PERSO.into(), texte.into());
                self.injecter(motif, sources)?;
            }
        }
        Ok(())
    }

    fn injecter(&self, motif: &str, sources: BTreeMap<String, String>) -> io::Result<()> {
        let programme = Programme {
            folder: self.dossier.display().to_string(),
            entry: PERSO.into(),
            sources,
        };
        Ok(self.base.injecter_lua(DOMAINE, motif, &programme)?)
    }

    fn importer(&self, de: &Path, motif: &str) -> io::Result<usize> {
        let mut sources;
        if de.is_dir() {
            sources = modules_du_disque(de);
            sources.insert(PERSO.into(), std::fs::read_to_string(de.join(PERSO))?);
        } else {
            sources = self.programme()?.map(|l| l.sources).unwrap_or_default();
            sources.insert(PERSO.into(), std::fs::read_to_string(de)?);
        }
        for (nom, source) in &sources {
            super::lua::syntax_check(source, nom).map_err(io::Error::other)?;
        }
        let n = sources.len();
        self.injecter(motif, sources).map(|()| n)
    }

    fn reprendre(&self) -> io::Result<Vec<PathBuf>> {
        let motif = crate::i18n::tr("Reprise des fichiers d'avant");
        let mut faits = Vec::new();
        let reglages = self.fichier(Piece::Reglages);
        if self.domaine()?.version == 0 && reglages.is_file() {
            let texte = std::fs::read_to_string(&reglages)?;
            self.ecrire(Piece::Reglages, &texte, motif)?;
            faits.push(reglages);
        }
        let perso = self.fichier(Piece::Perso);
        if perso.is_file() && self.programme()?.is_none() {
            let texte = std::fs::read_to_string(&perso)?;
            // L'exemple d'une première installation n'est que commentaires.
            if texte.lines().any(|l| {
                let l = l.trim();
                !l.is_empty() && !l.starts_with("--")
            }) {
                let mut sources = modules_du_disque(&self.dossier);
                let modules: Vec<PathBuf> = sources.keys().map(|n| self.dossier.join(n)).collect();
                sources.insert(PERSO.into(), texte);
                self.injecter(motif, sources)?;
                faits.extend(modules);
            }
            faits.push(perso);
        }
        faits.iter().for_each(|p| mettre_de_cote(p));
        self.deplacer_annexes(&super::dossier_annexe(&self.dossier));
        Ok(faits)
    }

    /// Widgets, thèmes et raccourcis des applications d'avant : ils rejoignent
    /// `vers`. Les calibrations restent où les réglages les nomment.
    fn deplacer_annexes(&self, vers: &Path) {
        for nom in [
            "widgets",
            "themes",
            crate::portal_raccourcis::FICHIER,
            super::KEYS_ANSWERS,
        ] {
            let de = self.dossier.join("hyprdesk").join(nom);
            let vers = vers.join(nom);
            // Créé vide au démarrage : il laisse la place.
            let _ = std::fs::remove_dir(&vers);
            if de == vers || !de.exists() || vers.exists() {
                continue;
            }
            let fait = std::fs::create_dir_all(vers.parent().unwrap_or(Path::new("/")))
                .and_then(|()| std::fs::rename(&de, &vers));
            if let Err(e) = fait {
                tracing::warn!("{} : {e}", de.display());
            }
        }
    }
}

/// Les modules que `require` trouve à côté des réglages. Les widgets
/// installés sont des programmes, et les sauvegardes des copies.
fn modules_du_disque(racine: &Path) -> BTreeMap<String, String> {
    const AUTRES: [&str; 4] = ["widgets", "themes", "calibration", "sauvegardes"];
    let mut out = BTreeMap::new();
    let mut a_voir = vec![racine.join("hyprdesk")];
    while let Some(dossier) = a_voir.pop() {
        for e in std::fs::read_dir(&dossier).into_iter().flatten().flatten() {
            let (p, nom) = (e.path(), e.file_name());
            // Un lien peut boucler : les dossiers seulement.
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if !AUTRES.iter().any(|a| nom == *a) {
                    a_voir.push(p);
                }
                continue;
            }
            let relatif = p.strip_prefix(racine).ok().and_then(Path::to_str);
            if let Some(relatif) = relatif.filter(|r| r.ends_with(".lua") && *r != REGLAGES)
                && let Ok(source) = std::fs::read_to_string(&p)
            {
                out.insert(relatif.to_string(), source);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinesis_db::papier::Papier;
    use serde_json::json;

    fn essai(nom: &str) -> (Papier, Depot) {
        let k = Papier::lancer(nom);
        let dossier = k.dossier().join("kinesis");
        std::fs::create_dir_all(dossier.join("hyprdesk")).unwrap();
        let d = Depot {
            base: k.base(),
            dossier,
        };
        (k, d)
    }

    fn est_absent(r: io::Result<String>) -> bool {
        matches!(r, Err(e) if e.kind() == io::ErrorKind::NotFound)
    }

    #[test]
    fn seuls_les_deux_fichiers_du_bureau_y_vont() {
        let d = Path::new("/home/x/.config/kinesis");
        let p = |s: &str| piece(d, &d.join(s));
        assert_eq!(p("hyprdesk.lua"), Some(Piece::Perso));
        assert_eq!(p("hyprdesk/settings.lua"), Some(Piece::Reglages));
        for autre in ["kinesis.lua", "monitors.lua", "hyprdesk/x.lua"] {
            assert_eq!(p(autre), None, "{autre}");
        }
        assert_eq!(piece(d, Path::new("/tmp/hyprdesk.lua")), None);
        // Le chemin que donne le chargeur est bien celui-là.
        let r = super::super::lua::settings_path(&d.join(PERSO));
        assert_eq!(piece(d, &r), Some(Piece::Reglages));
        // Ici, le bureau est hyprdesk : tout est fichier.
        assert!(!dans_la_base(&bureau::dossier_config().join(PERSO)));
    }

    #[test]
    fn les_reglages_vont_et_reviennent_sans_fichier() {
        let (k, d) = essai("reglages");
        assert!(est_absent(d.lire(Piece::Reglages)));
        d.ecrire(
            Piece::Reglages,
            "hd.config({ workspaces = 5, theme = { accent = \"#fff\" } })",
            "Réglages",
        )
        .unwrap();
        d.ecrire(
            Piece::Reglages,
            "hd.config({ workspaces = 6 })\nhd.icon({ app = \"kitty\" })",
            "Réglages",
        )
        .unwrap();
        let lots: Vec<_> = {
            let t = k.tenu.lock().unwrap();
            let lots = t.recues.iter().filter_map(|r| r.get("configure"));
            lots.cloned().collect()
        };
        // La première fois déclare le domaine, la suite n'écrit que l'écart.
        assert_eq!(lots[0]["domains"]["desktop"]["from"], json!(0));
        assert_eq!(
            lots[1],
            json!({"reason": "Réglages", "domains": {"desktop": {"version": 1, "values":
                {"workspaces": 6, "theme.accent": null, "icon": [{"app": "kitty"}]}}}})
        );
        let relu = d.lire(Piece::Reglages).unwrap();
        assert!(relu.starts_with("-- Généré par hyprdesk"));
        // Le réécrire tel quel ne change rien, et ne demande aucun lot.
        d.ecrire(Piece::Reglages, &relu, "Réglages").unwrap();
        let t = k.tenu.lock().unwrap();
        let n = t.recues.iter().filter(|r| r.get("configure").is_some());
        assert_eq!(n.count(), 2);
        assert!(!d.fichier(Piece::Reglages).exists());
    }

    #[test]
    fn un_refus_se_dit_et_rien_ne_change() {
        let (k, d) = essai("refus");
        d.ecrire(Piece::Reglages, "hd.config({ a = 1 })", "x")
            .unwrap();
        k.tenu.lock().unwrap().refus = Some("trop haut".into());
        let e = d.ecrire(Piece::Reglages, "hd.config({ a = 2 })", "x");
        assert!(
            e.unwrap_err()
                .to_string()
                .contains("bar.height : trop haut")
        );
        assert!(d.lire(Piece::Reglages).unwrap().contains("a = 1"));
    }

    /// Kinesis muet, ou base d'un bureau plus récent : une erreur, jamais
    /// « pas de réglages », qui ferait repartir de zéro par-dessus.
    #[test]
    fn ne_pas_savoir_n_est_pas_vide() {
        let (k, d) = essai("inconnu");
        k.tenu.lock().unwrap().domaines.insert(
            DOMAINE.into(),
            Domaine {
                version: VERSION + 1,
                batch: 3,
                values: [("a".to_string(), json!(1))].into(),
            },
        );
        assert!(!est_absent(d.lire(Piece::Reglages)));
        assert!(d.lire(Piece::Reglages).is_err());
        assert!(d.ecrire(Piece::Reglages, "hd.config({})", "x").is_err());
        let sourd = Depot {
            base: Base::par(Acces::Prise("/nulle/part".into())),
            dossier: d.dossier.clone(),
        };
        assert!(sourd.lire(Piece::Reglages).is_err());
        assert!(!est_absent(sourd.lire(Piece::Reglages)));
    }

    #[test]
    fn chaque_changement_reveille() {
        let (k, d) = essai("veille");
        let (tx, rx) = std::sync::mpsc::channel();
        let prise = k.prise.clone();
        std::thread::spawn(move || veiller(&prise, move || tx.send(()).is_ok()));
        let attendre = || rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        attendre(); // branché
        d.ecrire(Piece::Reglages, "hd.config({ a = 1 })", "x")
            .unwrap();
        attendre();
        d.ecrire(Piece::Reglages, "hd.config({ a = 2 })", "x")
            .unwrap();
        attendre();
        assert!(rx.try_recv().is_err(), "un réveil par lot");
    }

    #[test]
    fn le_lua_personnel_et_ses_modules() {
        let (_k, d) = essai("perso");
        assert!(est_absent(d.lire(Piece::Perso)));
        d.ecrire(Piece::Perso, "require(\"bureaux\")", "x").unwrap();
        assert_eq!(d.lire(Piece::Perso).unwrap(), "require(\"bureaux\")");
        d.ecrire(Piece::Perso, "", "x").unwrap();
        assert!(est_absent(d.lire(Piece::Perso)), "vidé : absent");
    }

    #[test]
    fn les_fichiers_d_avant_sont_repris_une_fois() {
        let (k, d) = essai("reprise");
        let ecrire = |n: &str, s: &str| std::fs::write(d.dossier.join(n), s).unwrap();
        ecrire(REGLAGES, "hd.config({ workspaces = 7 })");
        ecrire(PERSO, "require(\"bureaux\")\n");
        ecrire("hyprdesk/bureaux.lua", "hd.icon({ app = \"kitty\" })");
        // Avant la reprise, ils valent encore.
        assert!(d.lire(Piece::Reglages).unwrap().contains("= 7"));
        assert_eq!(d.reprendre().unwrap().len(), 3);
        assert!(d.lire(Piece::Reglages).unwrap().contains("workspaces = 7"));
        let p = d.programme().unwrap().unwrap();
        assert_eq!(p.entry, PERSO);
        assert!(p.sources["hyprdesk/bureaux.lua"].contains("kitty"));
        // Plus aucun fichier Lua ; leur contenu reste sous un autre nom.
        for n in [REGLAGES, PERSO, "hyprdesk/bureaux.lua"] {
            assert!(!d.dossier.join(n).exists(), "{n}");
            assert!(repris(&d.dossier.join(n)).is_file(), "{n}");
        }
        // Un fichier revenu ne remplace pas ce que la base tient.
        ecrire(REGLAGES, "hd.config({ workspaces = 1 })");
        assert!(d.reprendre().unwrap().is_empty());
        assert!(d.lire(Piece::Reglages).unwrap().contains("workspaces = 7"));
        drop(k);
    }

    #[test]
    fn le_lua_personnel_se_modifie_hors_de_la_base() {
        let (_k, d) = essai("import");
        let de = d.dossier.join("copie");
        std::fs::create_dir_all(de.join("hyprdesk/outils")).unwrap();
        std::fs::write(de.join(PERSO), "require(\"outils\")").unwrap();
        std::fs::write(de.join("hyprdesk/outils/init.lua"), "return 1").unwrap();
        // Les réglages exportés à côté n'en sont pas.
        std::fs::write(de.join(REGLAGES), "hd.config({})").unwrap();
        assert_eq!(d.importer(&de, "x").unwrap(), 2);
        // Un fichier seul garde les modules.
        std::fs::write(de.join("autre.lua"), "require(\"outils\") -- 2").unwrap();
        assert_eq!(d.importer(&de.join("autre.lua"), "x").unwrap(), 2);
        assert!(d.lire(Piece::Perso).unwrap().ends_with("-- 2"));
        // Une faute de syntaxe ne remplace rien.
        std::fs::write(de.join("autre.lua"), "hd.config({").unwrap();
        assert!(d.importer(&de.join("autre.lua"), "x").is_err());
        assert!(d.lire(Piece::Perso).unwrap().ends_with("-- 2"));
    }

    #[test]
    fn ce_qui_accompagne_quitte_la_configuration() {
        let (_k, d) = essai("annexes");
        let ancien = d.dossier.join("hyprdesk");
        std::fs::create_dir_all(ancien.join("widgets/meteo")).unwrap();
        std::fs::create_dir_all(ancien.join("themes")).unwrap();
        let vers = d.dossier.join("donnees");
        std::fs::create_dir_all(vers.join("themes/mien")).unwrap();
        std::fs::create_dir_all(vers.join("widgets")).unwrap();
        d.deplacer_annexes(&vers);
        assert!(vers.join("widgets/meteo").is_dir() && !ancien.join("widgets").exists());
        // Déjà là : on ne mélange pas.
        assert!(ancien.join("themes").is_dir());
    }

    /// Un réglage peut s'écrire avant la reprise (rendu du texte, au démarrage).
    #[test]
    fn ecrire_avant_la_reprise_vaut_reprise() {
        let (_k, d) = essai("avant");
        std::fs::write(d.dossier.join(REGLAGES), "hd.config({ a = 1 })").unwrap();
        let lu = d.lire(Piece::Reglages).unwrap();
        d.ecrire(
            Piece::Reglages,
            &format!("{lu} hd.config({{ b = 2 }})"),
            "x",
        )
        .unwrap();
        assert!(!d.dossier.join(REGLAGES).exists());
        assert!(d.reprendre().unwrap().is_empty());
        let relu = d.lire(Piece::Reglages).unwrap();
        assert!(relu.contains("a = 1") && relu.contains("b = 2"));
    }

    #[test]
    fn l_exemple_tout_en_commentaires_n_est_pas_repris() {
        let (k, d) = essai("exemple");
        std::fs::write(d.fichier(Piece::Perso), crate::config::EXAMPLE).unwrap();
        assert_eq!(d.reprendre().unwrap(), [d.fichier(Piece::Perso)]);
        assert!(k.tenu.lock().unwrap().lua.is_empty());
    }
}
