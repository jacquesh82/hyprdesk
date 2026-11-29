//! Portail Print servi par le socle `hyprdesk-portal` (FDO.28, MLG-425) :
//! `PreparePrint` et `Print`, envoyés à CUPS ([`crate::cups`]). La logique
//! pure est dans [`crate::portal_impression`].
//!
//! `PreparePrint` lit CUPS, ouvre la boîte d'impression sur le choix de
//! départ (les réglages reçus de l'application, adaptés à la file), et rend
//! les réglages au format de GTK avec un jeton. `Print` lit d'abord le
//! fichier reçu (copié dans `$XDG_RUNTIME_DIR/hyprdesk/impression/`) ; avec
//! un jeton valide, il l'envoie sans boîte, sinon il ouvre la boîte ; puis
//! `lp`, le fichier effacé, réponse 0 dès que CUPS a pris le travail. L'état
//! du travail est suivi ensuite et dit par une bulle (imprimé, arrêté et
//! pourquoi, annulé). Sans CUPS, la boîte le dit et ne permet qu'Annuler
//! (réponse 1).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zbus::Connection;
use zbus::object_server::ObjectServer;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use crate::cups::{self, Cups, Imprimante};
use crate::portal_impression::{self as pi, Choix, Jetons, Options};

/// La réponse de la boîte sans la montrer (les tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SansBoîte {
    /// « Imprimer » avec le choix de départ.
    Imprimer,
    /// « Imprimer » avec la plage de pages `a` à `b` (à partir de 1) saisie.
    ImprimerPages(u32, u32),
    /// « Annuler ».
    Annuler,
}

/// Un envoi à CUPS simulé (les tests) : la file, le titre, les copies, les
/// options et le contenu du fichier envoyé.
pub type Envoi = (String, String, u32, Vec<(String, String)>, Vec<u8>);

/// CUPS simulé (les tests) : ce qu'il dit, et les envois qu'il a reçus.
#[derive(Debug, Clone)]
pub struct Essai {
    pub cups: Cups,
    pub envois: Arc<Mutex<Vec<Envoi>>>,
}

/// Ce que la boîte reçoit : la demande, l'état de CUPS, le choix de départ.
pub struct Entrée {
    /// Le titre de la demande (le nom du document).
    pub titre: String,
    pub cups: Cups,
    /// `None` sans file (CUPS absent, arrêté, sans imprimante).
    pub départ: Option<Choix>,
    pub options: Options,
    /// Le fichier reçu, pour l'aperçu (`Print` sans jeton).
    pub fichier: Option<PathBuf>,
    pub qui: crate::portal_fenetre::Demandeur,
}

/// L'implémentation du portail Print servie par le socle.
pub struct Impression {
    /// `None` : la boîte d'impression, en vraie fenêtre (le socle).
    pub sans_boîte: Option<SansBoîte>,
    /// `None` : le vrai CUPS.
    pub essai: Option<Essai>,
    /// Le dossier où le fichier reçu est copié avant l'envoi.
    pub dossier: PathBuf,
    jetons: Mutex<Jetons>,
    n: AtomicU64,
}

impl Default for Impression {
    fn default() -> Self {
        Impression {
            sans_boîte: None,
            essai: None,
            dossier: dossier_d_envoi(),
            jetons: Mutex::new(Jetons::default()),
            n: AtomicU64::new(0),
        }
    }
}

/// `$XDG_RUNTIME_DIR/hyprdesk/impression` (le dossier temporaire sans lui).
pub fn dossier_d_envoi() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("hyprdesk")
        .join("impression")
}

/// Copie le contenu du descripteur reçu dans `chemin` (dossier créé, droits
/// de l'utilisateur seul). Bloquant.
fn copier(fd: std::os::fd::OwnedFd, chemin: &Path) -> std::io::Result<u64> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(d) = chemin.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(d)?;
    }
    let mut source = std::fs::File::from(fd);
    let mut cible = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(chemin)?;
    let n = std::io::copy(&mut source, &mut cible)?;
    cible.flush()?;
    Ok(n)
}

/// Le suivi d'un travail : son état toutes les 2 s, 10 min au plus ; une
/// bulle quand il s'arrête (une fois), et à sa fin.
async fn suivre(file: String, n: u32, titre: String) {
    let fin = Instant::now() + Duration::from_secs(600);
    let mut arrêt_dit = false;
    while Instant::now() < fin {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let (f, t) = (file.clone(), n);
        let r = tokio::task::spawn_blocking(move || cups::état_du_travail(&f, t))
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
        let (état, raisons, message) = match r {
            Ok(x) => x,
            Err(e) => {
                tracing::warn!("portail print : travail {file}-{n} : {e}");
                return;
            }
        };
        let pourquoi = if !raisons.is_empty() {
            raisons.join(", ")
        } else {
            message.clone()
        };
        match état {
            cups::ÉtatTravail::Terminé => {
                tracing::info!("portail print : travail {file}-{n} imprimé");
                crate::portal_socle::signaler(
                    crate::i18n::tr("Imprimé"),
                    &crate::tr!("{titre} sur {file}", titre = titre, file = file),
                );
                return;
            }
            cups::ÉtatTravail::Annulé | cups::ÉtatTravail::Abandonné => {
                tracing::info!("portail print : travail {file}-{n} : {état:?} ({pourquoi})");
                crate::portal_socle::signaler(
                    crate::i18n::tr("Impression interrompue"),
                    &if pourquoi.is_empty() {
                        crate::tr!("{titre} sur {file}", titre = titre, file = file)
                    } else {
                        crate::tr!(
                            "{titre} sur {file} : {pourquoi}",
                            titre = titre,
                            file = file,
                            pourquoi = pourquoi
                        )
                    },
                );
                return;
            }
            cups::ÉtatTravail::Arrêté if !arrêt_dit => {
                arrêt_dit = true;
                crate::portal_socle::signaler(
                    crate::i18n::tr("Impression arrêtée"),
                    &crate::tr!(
                        "{titre} attend sur {file} : {pourquoi}",
                        titre = titre,
                        file = file,
                        pourquoi = if pourquoi.is_empty() {
                            crate::i18n::tr("l'imprimante est arrêtée").to_string()
                        } else {
                            pourquoi
                        }
                    ),
                );
            }
            _ => {}
        }
    }
}

/// Ce que la boîte a décidé.
enum Issue {
    Imprimer(Choix),
    Annulé,
    Abandonné,
}

impl Impression {
    /// Ce que dit CUPS (bloquant hors du fil du bus).
    async fn cups(&self) -> Cups {
        match &self.essai {
            Some(e) => e.cups.clone(),
            None => tokio::task::spawn_blocking(cups::lire)
                .await
                .unwrap_or(Cups {
                    état: cups::État::Arrêté,
                    imprimantes: Vec::new(),
                    défaut: None,
                }),
        }
    }

    /// La boîte d'impression : ouverte en vraie fenêtre, rattachée à
    /// l'application ; sa réponse, sans fenêtre, pour les tests.
    #[allow(clippy::too_many_arguments)]
    async fn boîte(
        &self,
        conn: &Connection,
        server: &ObjectServer,
        handle: &ObjectPath<'_>,
        app_id: &str,
        parent_window: &str,
        titre: &str,
        cups: Cups,
        départ: Option<Choix>,
        options: Options,
        fichier: Option<PathBuf>,
    ) -> Issue {
        match (self.sans_boîte, départ.as_ref()) {
            (Some(SansBoîte::Annuler), _) | (Some(_), None) => return Issue::Annulé,
            (Some(SansBoîte::Imprimer), Some(c)) => return Issue::Imprimer(c.clone()),
            (Some(SansBoîte::ImprimerPages(a, b)), Some(c)) => {
                return Issue::Imprimer(Choix {
                    pages: pi::Pages::Plages(vec![(a, b)]),
                    ..c.clone()
                });
            }
            (None, _) => {}
        }
        let fermer = match crate::portal_socle::publier_request(server, handle).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail print : objet Request {handle} : {e}");
                return Issue::Abandonné;
            }
        };
        let fini =
            crate::portal_socle::fermeture(crate::portal_socle::abandon(conn, handle, fermer));
        let qui =
            crate::portal_socle::demandeur(conn, handle.as_str(), app_id, parent_window).await;
        let entrée = Entrée {
            titre: titre.to_string(),
            cups,
            départ,
            options,
            fichier,
            qui,
        };
        let r = crate::portal_impression_carte::montrer(entrée, fini).await;
        crate::portal_socle::retirer_request(server, handle).await;
        match r {
            Some(Some(c)) => Issue::Imprimer(c),
            Some(None) => Issue::Annulé,
            None => Issue::Abandonné,
        }
    }

    /// Envoie le fichier à CUPS : `Ok` quand CUPS a pris le travail.
    async fn envoyer(
        &self,
        n: u64,
        c: &Choix,
        p: &Imprimante,
        avec_jeton: bool,
        titre: &str,
        fichier: &Path,
    ) -> Result<(String, u32), String> {
        let options = pi::options_lp(c, p, avec_jeton);
        if let Some(e) = &self.essai {
            let contenu = std::fs::read(fichier).map_err(|e| e.to_string())?;
            let mut envois = e.envois.lock().unwrap_or_else(|e| e.into_inner());
            envois.push((
                c.imprimante.clone(),
                titre.to_string(),
                c.copies,
                options,
                contenu,
            ));
            return Ok((c.imprimante.clone(), envois.len() as u32));
        }
        let (file, titre, copies, f) = (
            c.imprimante.clone(),
            titre.to_string(),
            c.copies,
            fichier.to_path_buf(),
        );
        tracing::info!("portail print : demande {n} : {file}, {copies} exemplaire(s), {options:?}");
        tokio::task::spawn_blocking(move || cups::envoyer(&file, &titre, copies, &options, &f))
            .await
            .map_err(|e| e.to_string())?
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Print")]
impl Impression {
    /// La boîte d'impression, puis les réglages choisis au format de GTK et
    /// un jeton pour `Print` : réponse 0, 1 (Annuler, ou rien à imprimer
    /// faute de CUPS) ou 2 (abandonnée).
    #[allow(clippy::too_many_arguments)]
    async fn prepare_print(
        &self,
        #[zbus(connection)] conn: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        settings: HashMap<String, OwnedValue>,
        page_setup: HashMap<String, OwnedValue>,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let options = pi::options_de(&options);
        let cups = self.cups().await;
        let départ = pi::choix_de_départ(
            &settings,
            &page_setup,
            &cups.imprimantes,
            cups.défaut.as_deref(),
            &options,
        );
        tracing::info!(
            "portail print : PreparePrint {n} de {app_id:?} : {:?}, départ {:?}",
            cups.état,
            départ.as_ref().map(|c| c.imprimante.as_str())
        );
        let imprimantes = cups.imprimantes.clone();
        let issue = self
            .boîte(
                conn,
                server,
                &handle.as_ref(),
                &app_id,
                &parent_window,
                &title,
                cups,
                départ,
                options,
                None,
            )
            .await;
        match issue {
            Issue::Imprimer(c) => {
                let marges = imprimantes
                    .iter()
                    .find(|p| p.nom == c.imprimante)
                    .map(|p| p.marges)
                    .unwrap_or_default();
                let jeton = self
                    .jetons
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .donner(c.clone(), Instant::now());
                tracing::info!(
                    "portail print : PreparePrint {n} : {} (jeton {jeton})",
                    c.imprimante
                );
                (pi::OK, pi::résultats(&c, marges, jeton))
            }
            Issue::Annulé => (pi::ANNULÉ, HashMap::new()),
            Issue::Abandonné => (pi::AUTRE, HashMap::new()),
        }
    }

    /// Imprime le fichier reçu : sans boîte avec le jeton d'un
    /// `PreparePrint`, avec elle sinon ; réponse 0 dès que CUPS a pris le
    /// travail, 1 (Annuler, sans CUPS), 2 (abandonnée, fichier illisible,
    /// envoi refusé — dit par une bulle).
    #[allow(clippy::too_many_arguments)]
    async fn print(
        &self,
        #[zbus(connection)] conn: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        fd: zbus::zvariant::OwnedFd,
        options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let options = pi::options_de(&options);
        let fichier = self.dossier.join(format!("{}-{n}", std::process::id()));
        let (f, source) = (fichier.clone(), std::os::fd::OwnedFd::from(fd));
        let copié = tokio::task::spawn_blocking(move || copier(source, &f))
            .await
            .map_err(|e| std::io::Error::other(e.to_string()))
            .and_then(|r| r);
        match copié {
            Ok(octets) => {
                tracing::info!("portail print : Print {n} de {app_id:?} : {octets} octets")
            }
            Err(e) => {
                tracing::warn!("portail print : Print {n} : fichier reçu : {e}");
                let _ = std::fs::remove_file(&fichier);
                return (pi::AUTRE, HashMap::new());
            }
        }
        let réponse = self
            .imprimer(
                conn,
                server,
                &handle,
                &app_id,
                &parent_window,
                &title,
                &options,
                &fichier,
                n,
            )
            .await;
        let _ = std::fs::remove_file(&fichier);
        (réponse, HashMap::new())
    }

    /// La version de l'interface, sous le nom de la spec.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        crate::portal_socle::version_de(pi::PRINT)
    }
}

impl Impression {
    /// La suite de `Print`, le fichier reçu copié : jeton ou boîte, puis
    /// l'envoi. Rend la réponse.
    #[allow(clippy::too_many_arguments)]
    async fn imprimer(
        &self,
        conn: &Connection,
        server: &ObjectServer,
        handle: &OwnedObjectPath,
        app_id: &str,
        parent_window: &str,
        titre: &str,
        options: &Options,
        fichier: &Path,
        n: u64,
    ) -> u32 {
        let du_jeton = options.jeton.and_then(|t| {
            self.jetons
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .prendre(t, Instant::now())
        });
        let cups = self.cups().await;
        let (choix, avec_jeton) = match du_jeton {
            Some(c) => (c, true),
            None => {
                if options.jeton.is_some() {
                    tracing::info!(
                        "portail print : Print {n} : jeton inconnu ou expiré : la boîte"
                    );
                }
                let départ = pi::choix_de_départ(
                    &HashMap::new(),
                    &HashMap::new(),
                    &cups.imprimantes,
                    cups.défaut.as_deref(),
                    options,
                );
                match self
                    .boîte(
                        conn,
                        server,
                        &handle.as_ref(),
                        app_id,
                        parent_window,
                        titre,
                        cups.clone(),
                        départ,
                        options.clone(),
                        Some(fichier.to_path_buf()),
                    )
                    .await
                {
                    Issue::Imprimer(c) => (c, false),
                    Issue::Annulé => return pi::ANNULÉ,
                    Issue::Abandonné => return pi::AUTRE,
                }
            }
        };
        let Some(p) = cups.imprimantes.iter().find(|p| p.nom == choix.imprimante) else {
            tracing::warn!(
                "portail print : Print {n} : {} n'est plus dans CUPS ({:?})",
                choix.imprimante,
                cups.état
            );
            crate::portal_socle::signaler(
                crate::i18n::tr("Impression impossible"),
                &if cups.état == cups::État::Prêt {
                    crate::tr!(
                        "L'imprimante {file} n'est plus configurée.",
                        file = choix.imprimante
                    )
                } else {
                    cups.état.texte()
                },
            );
            return pi::AUTRE;
        };
        let choix = pi::adapter(choix, p);
        match self.envoyer(n, &choix, p, avec_jeton, titre, fichier).await {
            Ok((file, travail)) => {
                tracing::info!("portail print : Print {n} : travail {file}-{travail}");
                crate::portal_socle::signaler(
                    crate::i18n::tr("Envoyé à l'imprimante"),
                    &crate::tr!("{titre} sur {file}", titre = titre, file = p.description),
                );
                if self.essai.is_none() {
                    tokio::spawn(suivre(file, travail, titre.to_string()));
                }
                pi::OK
            }
            Err(e) => {
                tracing::warn!("portail print : Print {n} : {e}");
                crate::portal_socle::signaler(crate::i18n::tr("Impression impossible"), &e);
                pi::AUTRE
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portal_socle::OBJECT_PATH;
    use zbus::zvariant::Value;

    fn texte(m: &HashMap<String, OwnedValue>, k: &str) -> String {
        match m.get(k).map(|v| &**v) {
            Some(Value::Str(s)) => s.as_str().to_string(),
            v => panic!("{k} : {v:?}"),
        }
    }

    fn salon() -> Imprimante {
        let mut a = HashMap::new();
        for (k, g, v) in [
            ("printer-info", "textWithoutLanguage", "Salon"),
            (
                "media-supported",
                "1setOf keyword",
                "iso_a4_210x297mm,iso_a5_148x210mm,na_letter_8.5x11in",
            ),
            ("media-default", "keyword", "iso_a4_210x297mm"),
            (
                "sides-supported",
                "1setOf keyword",
                "one-sided,two-sided-long-edge,two-sided-short-edge",
            ),
            (
                "print-color-mode-supported",
                "1setOf keyword",
                "monochrome,color",
            ),
            ("copies-supported", "rangeOfInteger", "1-99"),
            ("number-up-supported", "1setOf integer", "1,2,4"),
        ] {
            a.insert(k.to_string(), (g.to_string(), v.to_string()));
        }
        cups::lire_imprimante("Salon", &a)
    }

    fn essai(état: cups::État, imprimantes: Vec<Imprimante>) -> Essai {
        Essai {
            cups: Cups {
                état,
                défaut: imprimantes.first().map(|p| p.nom.clone()),
                imprimantes,
            },
            envois: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// PreparePrint puis Print, sur le bus (CUPS simulé, boîte répondue sans
    /// fenêtre) : réglages au format de GTK et jeton ; Print avec ce jeton →
    /// envoyé tel quel, sans `page-ranges` ; le jeton ne resert pas ; Print
    /// sans jeton → la boîte, et `page-ranges` passé à CUPS ; Annuler → 1,
    /// rien envoyé ; sans CUPS → 1 ; version 1.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn impression_sur_le_bus() {
        use std::os::fd::AsFd;
        let base = std::env::temp_dir().join(format!("hyprdesk-print-bus-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let e = essai(cups::État::Prêt, vec![salon()]);
        let envois = e.envois.clone();
        let conn = zbus::Connection::session().await.unwrap();
        let socle = Impression {
            sans_boîte: Some(SansBoîte::Imprimer),
            essai: Some(e),
            dossier: base.join("envoi"),
            ..Impression::default()
        };
        conn.object_server().at(OBJECT_PATH, socle).await.unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let moi = dest.trim_start_matches(':').replace('.', "_");
        let req = |n: &str| {
            OwnedObjectPath::try_from(format!("/org/freedesktop/portal/desktop/request/{moi}/{n}"))
                .unwrap()
        };
        let proxy = zbus::Proxy::new(&conn, dest.clone(), OBJECT_PATH, pi::PRINT)
            .await
            .unwrap();
        let v: u32 = proxy.get_property("version").await.unwrap();
        assert_eq!(v, 1);
        let chaînes = |v: &[(&str, &str)]| -> HashMap<String, OwnedValue> {
            v.iter()
                .map(|(k, x)| {
                    (
                        k.to_string(),
                        OwnedValue::try_from(Value::from(x.to_string())).unwrap(),
                    )
                })
                .collect()
        };
        // PreparePrint : la dernière impression de l'application (deux
        // exemplaires, pages 1 à 2, bord court).
        let réglages = chaînes(&[
            ("printer", "Salon"),
            ("n-copies", "2"),
            ("duplex", "horizontal"),
            ("print-pages", "ranges"),
            ("page-ranges", "0-1"),
        ]);
        let (code, r): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "PreparePrint",
                &(
                    req("a"),
                    "org.exemple.Lecteur",
                    "",
                    "Facture",
                    réglages,
                    HashMap::<String, OwnedValue>::new(),
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::OK);
        let s: HashMap<String, OwnedValue> =
            HashMap::try_from(r["settings"].try_clone().unwrap()).unwrap();
        assert_eq!(texte(&s, "printer"), "Salon");
        assert_eq!(texte(&s, "n-copies"), "2");
        assert_eq!(texte(&s, "duplex"), "horizontal");
        assert_eq!(texte(&s, "page-ranges"), "0-1");
        assert_eq!(texte(&s, "paper-format"), "iso_a4");
        let ps: HashMap<String, OwnedValue> =
            HashMap::try_from(r["page-setup"].try_clone().unwrap()).unwrap();
        assert_eq!(texte(&ps, "Name"), "iso_a4");
        let jeton = u32::try_from(r["token"].try_clone().unwrap()).unwrap();
        // Print avec le jeton : envoyé sans boîte, sans page-ranges (déjà
        // rendues par l'application), le contenu tel quel.
        let fichier = base.join("doc.pdf");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&fichier, b"%PDF-1.4 essai").unwrap();
        let avec_jeton = |j: u32| {
            let mut o = HashMap::new();
            o.insert("token".to_string(), OwnedValue::from(j));
            o
        };
        let f = std::fs::File::open(&fichier).unwrap();
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "Print",
                &(
                    req("b"),
                    "org.exemple.Lecteur",
                    "",
                    "Facture",
                    zbus::zvariant::Fd::from(f.as_fd()),
                    avec_jeton(jeton),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::OK);
        {
            let v = envois.lock().unwrap();
            assert_eq!(v.len(), 1);
            let (file, titre, copies, options, contenu) = &v[0];
            assert_eq!(
                (file.as_str(), titre.as_str(), *copies),
                ("Salon", "Facture", 2)
            );
            assert_eq!(contenu, b"%PDF-1.4 essai");
            let o: Vec<String> = options.iter().map(|(k, v)| format!("{k}={v}")).collect();
            assert!(
                o.contains(&"sides=two-sided-short-edge".to_string()),
                "{o:?}"
            );
            assert!(o.contains(&"media=iso_a4_210x297mm".to_string()), "{o:?}");
            assert!(!o.iter().any(|x| x.starts_with("page-ranges")), "{o:?}");
        }
        // La copie reçue est effacée après l'envoi.
        assert_eq!(std::fs::read_dir(base.join("envoi")).unwrap().count(), 0);
        // Le même jeton ne resert pas : la boîte (ici « Imprimer » avec le
        // choix de départ, sans réglages reçus : un exemplaire).
        let f = std::fs::File::open(&fichier).unwrap();
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "Print",
                &(
                    req("c"),
                    "org.exemple.Lecteur",
                    "",
                    "Facture",
                    zbus::zvariant::Fd::from(f.as_fd()),
                    avec_jeton(jeton),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::OK);
        assert_eq!(envois.lock().unwrap()[1].2, 1);
        let _ = conn
            .object_server()
            .remove::<Impression, _>(OBJECT_PATH)
            .await;
        // Print sans jeton, la plage 2-3 choisie dans la boîte : le fichier
        // est entier, CUPS applique la plage (étape 4).
        let e = essai(cups::État::Prêt, vec![salon()]);
        let envois = e.envois.clone();
        conn.object_server()
            .at(
                OBJECT_PATH,
                Impression {
                    sans_boîte: Some(SansBoîte::ImprimerPages(2, 3)),
                    essai: Some(e),
                    dossier: base.join("envoi"),
                    ..Impression::default()
                },
            )
            .await
            .unwrap();
        let f = std::fs::File::open(&fichier).unwrap();
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "Print",
                &(
                    req("p"),
                    "org.exemple.Lecteur",
                    "",
                    "Facture",
                    zbus::zvariant::Fd::from(f.as_fd()),
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::OK);
        {
            let v = envois.lock().unwrap();
            assert_eq!(v.len(), 1);
            let o: Vec<String> = v[0].3.iter().map(|(k, v)| format!("{k}={v}")).collect();
            assert!(o.contains(&"page-ranges=2-3".to_string()), "{o:?}");
            assert_eq!(v[0].4, b"%PDF-1.4 essai");
        }
        assert_eq!(std::fs::read_dir(base.join("envoi")).unwrap().count(), 0);
        let _ = conn
            .object_server()
            .remove::<Impression, _>(OBJECT_PATH)
            .await;
        // Annuler : 1, rien envoyé.
        let e = essai(cups::État::Prêt, vec![salon()]);
        let envois = e.envois.clone();
        conn.object_server()
            .at(
                OBJECT_PATH,
                Impression {
                    sans_boîte: Some(SansBoîte::Annuler),
                    essai: Some(e),
                    dossier: base.join("envoi"),
                    ..Impression::default()
                },
            )
            .await
            .unwrap();
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "PreparePrint",
                &(
                    req("d"),
                    "org.exemple.Lecteur",
                    "",
                    "Facture",
                    HashMap::<String, OwnedValue>::new(),
                    HashMap::<String, OwnedValue>::new(),
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::ANNULÉ);
        let f = std::fs::File::open(&fichier).unwrap();
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "Print",
                &(
                    req("e"),
                    "org.exemple.Lecteur",
                    "",
                    "Facture",
                    zbus::zvariant::Fd::from(f.as_fd()),
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::ANNULÉ);
        assert!(envois.lock().unwrap().is_empty());
        let _ = conn
            .object_server()
            .remove::<Impression, _>(OBJECT_PATH)
            .await;
        // Sans CUPS : la boîte ne permet qu'Annuler → 1, même si
        // l'utilisateur aurait imprimé.
        conn.object_server()
            .at(
                OBJECT_PATH,
                Impression {
                    sans_boîte: Some(SansBoîte::Imprimer),
                    essai: Some(essai(cups::État::Absent(cups::LP), Vec::new())),
                    dossier: base.join("envoi"),
                    ..Impression::default()
                },
            )
            .await
            .unwrap();
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "PreparePrint",
                &(
                    req("f"),
                    "org.exemple.Lecteur",
                    "",
                    "Facture",
                    HashMap::<String, OwnedValue>::new(),
                    HashMap::<String, OwnedValue>::new(),
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::ANNULÉ);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Print sans jeton, la boîte acceptée : `page-ranges` et l'orientation
    /// passent à CUPS (le fichier est entier).
    #[test]
    fn sans_jeton_cups_applique_la_plage() {
        let p = salon();
        let mut c = pi::choix_de_départ(
            &HashMap::new(),
            &HashMap::new(),
            std::slice::from_ref(&p),
            None,
            &Options::default(),
        )
        .unwrap();
        c.pages = pi::Pages::Plages(vec![(2, 3)]);
        c.orientation = pi::Orientation::Paysage;
        let o = pi::options_lp(&c, &p, false);
        assert!(o.contains(&("page-ranges".to_string(), "2-3".to_string())));
        assert!(o.contains(&("orientation-requested".to_string(), "4".to_string())));
    }

    /// Relais de l'essai sur une file d'essai : `lpstat`, `ipptool` et `lp`
    /// qui ne parlent qu'à `ippeveprinter` sur `localhost:<port>`. CUPS n'a
    /// pas de file pour lui (en créer une demande `lpadmin`) : `ipptool`
    /// change `/printers/<file>` en `/ipp/print`, et `lp` envoie le travail
    /// par `ipptool` (Print-Job), ses arguments gardés dans `lp.log`.
    fn relais_d_essai(dossier: &Path, port: &str, file: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dossier).unwrap();
        let ipp = format!("ipp://localhost:{port}");
        let scripts = [
            (
                "lpstat",
                format!(
                    "#!/bin/sh\ncase \"$1\" in\n-r) echo 'scheduler is running' ;;\n-e) echo '{file}' ;;\n-d) echo 'system default destination: {file}' ;;\n*) exit 1 ;;\nesac\n"
                ),
            ),
            (
                "ipptool",
                format!(
                    "#!/bin/bash\na=()\nfor x in \"$@\"; do\n  case \"$x\" in\n    {ipp}/printers/{file}) a+=(\"{ipp}/ipp/print\") ;;\n    ipp://*|ipps://*|http://*|https://*) echo \"relais : $x refusé\" >&2; exit 3 ;;\n    *) a+=(\"$x\") ;;\n  esac\ndone\nexec /usr/bin/ipptool \"${{a[@]}}\"\n"
                ),
            ),
            (
                "lp",
                format!(
                    r#"#!/bin/bash
d=$(dirname "$0")
echo "$*" >> "$d/lp.log"
t=essai; n=1; attrs=()
while [ $# -gt 0 ]; do
  case "$1" in
    -d) [ "$2" = "{file}" ] || {{ echo "relais : file $2 refusée" >&2; exit 3; }}; shift 2 ;;
    -t) t="$2"; shift 2 ;;
    -n) n="$2"; shift 2 ;;
    -o) k="${{2%%=*}}"; v="${{2#*=}}"
        case "$k" in
          media|sides|print-color-mode) attrs+=("ATTR keyword $k $v") ;;
          number-up) attrs+=("ATTR integer $k $v") ;;
          orientation-requested) attrs+=("ATTR enum $k $v") ;;
          page-ranges) attrs+=("ATTR rangeOfInteger $k $v") ;;
        esac
        shift 2 ;;
    --) f="$2"; shift 2 ;;
    *) f="$1"; shift ;;
  esac
done
{{
  echo '{{'
  echo ' NAME "relais lp"'
  echo ' OPERATION Print-Job'
  echo ' GROUP operation-attributes-tag'
  echo ' ATTR charset attributes-charset utf-8'
  echo ' ATTR naturalLanguage attributes-natural-language en'
  echo ' ATTR uri printer-uri $uri'
  echo ' ATTR name requesting-user-name essai'
  echo " ATTR name job-name \"$t\""
  echo ' ATTR mimeMediaType document-format application/pdf'
  echo ' GROUP job-attributes-tag'
  echo " ATTR integer copies $n"
  for a in "${{attrs[@]}}"; do echo " $a"; done
  echo ' FILE $filename'
  echo ' STATUS successful-ok'
  echo ' STATUS successful-ok-ignored-or-substituted-attributes'
  echo ' EXPECT job-id OF-TYPE integer'
  echo '}}'
}} > "$d/print-job.test"
r=$(LC_ALL=C /usr/bin/ipptool -T 10 -tv -f "$f" "{ipp}/ipp/print" "$d/print-job.test") || {{ echo "$r" >&2; exit 1; }}
echo "$r" >> "$d/lp.log"
id=$(echo "$r" | sed -n 's/^ *job-id (integer) = \([0-9]*\).*/\1/p' | head -1)
[ -n "$id" ] || exit 1
echo "request id is {file}-$id (1 file(s))"
"#
                ),
            ),
        ];
        for (nom, texte) in scripts {
            let c = dossier.join(nom);
            std::fs::write(&c, texte).unwrap();
            std::fs::set_permissions(&c, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    /// Print sans jeton vers une file d'ESSAI, jamais une vraie imprimante :
    /// `ippeveprinter -r off -k -n localhost -p <port> -f application/pdf
    /// hyprdesk-essai`, puis `HYPRDESK_ESSAI_IPP=<port> dbus-run-session --
    /// cargo test --lib portal_impression_bus::tests::impression_vers_une_file_d_essai
    /// -- --ignored --exact`. Le test pose `CUPS_SERVER=localhost:<port>` (les
    /// outils de CUPS ne joignent alors plus l'ordonnanceur du poste) et met
    /// ses relais en tête du `PATH`. Vérifie : la file lue par IPP chez
    /// ippeveprinter, `page-ranges` passé à CUPS, le travail reçu et fini.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "essai manuel : ippeveprinter sur un port local et dbus-run-session"]
    async fn impression_vers_une_file_d_essai() {
        use std::os::fd::AsFd;
        let Ok(port) = std::env::var("HYPRDESK_ESSAI_IPP") else {
            panic!("HYPRDESK_ESSAI_IPP=<port d'ippeveprinter> manque");
        };
        assert!(port.parse::<u16>().is_ok_and(|p| p != 631), "{port}");
        let file = "hyprdesk-essai";
        let base =
            std::env::temp_dir().join(format!("hyprdesk-print-essai-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let relais = base.join("relais");
        relais_d_essai(&relais, &port, file);
        // SAFETY : test lancé seul (`--exact`), avant tout autre fil.
        unsafe {
            std::env::set_var("CUPS_SERVER", format!("localhost:{port}"));
            std::env::set_var(
                "PATH",
                format!(
                    "{}:{}",
                    relais.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            );
        }
        // Garde : seule la file d'essai est vue, lue chez ippeveprinter.
        let lu = tokio::task::spawn_blocking(cups::lire).await.unwrap();
        assert_eq!(lu.état, cups::État::Prêt);
        let noms: Vec<&str> = lu.imprimantes.iter().map(|p| p.nom.as_str()).collect();
        assert_eq!(noms, [file]);
        let p = &lu.imprimantes[0];
        assert!(!p.formats.is_empty(), "attributs non lus : {p:?}");
        let conn = zbus::Connection::session().await.unwrap();
        let socle = Impression {
            sans_boîte: Some(SansBoîte::ImprimerPages(2, 3)),
            essai: None,
            dossier: base.join("envoi"),
            ..Impression::default()
        };
        conn.object_server().at(OBJECT_PATH, socle).await.unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let moi = dest.trim_start_matches(':').replace('.', "_");
        let proxy = zbus::Proxy::new(&conn, dest.clone(), OBJECT_PATH, pi::PRINT)
            .await
            .unwrap();
        let fichier = base.join("doc.pdf");
        std::fs::write(&fichier, b"%PDF-1.4\n% essai hyprdesk\n").unwrap();
        let f = std::fs::File::open(&fichier).unwrap();
        let (code, _): (u32, HashMap<String, OwnedValue>) = proxy
            .call(
                "Print",
                &(
                    OwnedObjectPath::try_from(format!(
                        "/org/freedesktop/portal/desktop/request/{moi}/essai"
                    ))
                    .unwrap(),
                    "org.exemple.Lecteur",
                    "",
                    "Essai hyprdesk",
                    zbus::zvariant::Fd::from(f.as_fd()),
                    HashMap::<String, OwnedValue>::new(),
                ),
            )
            .await
            .unwrap();
        assert_eq!(code, pi::OK);
        let log = std::fs::read_to_string(relais.join("lp.log")).unwrap();
        let args = log.lines().next().unwrap();
        assert!(
            args.starts_with(&format!("-d {file} -t Essai hyprdesk ")),
            "{args}"
        );
        assert!(args.contains("-o page-ranges=2-3"), "{args}");
        assert!(log.contains("[PASS]"), "{log}");
        // La copie du fichier reçu est effacée.
        assert_eq!(std::fs::read_dir(base.join("envoi")).unwrap().count(), 0);
        // Le travail, lu chez ippeveprinter jusqu'à sa fin.
        let n: u32 = log
            .lines()
            .find_map(|l| l.trim().strip_prefix("job-id (integer) = "))
            .and_then(|v| v.trim().parse().ok())
            .unwrap();
        let fin = Instant::now() + Duration::from_secs(30);
        let état = loop {
            let r = tokio::task::spawn_blocking(move || cups::état_du_travail(file, n))
                .await
                .unwrap()
                .unwrap();
            if r.0.fini() || Instant::now() > fin {
                break r;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        };
        assert_eq!(état.0, cups::ÉtatTravail::Terminé, "{état:?}");
        eprintln!("essai : travail {file}-{n} : {état:?}\n{log}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn fichier_reçu_copié_pour_soi_seul() {
        use std::os::unix::fs::PermissionsExt;
        let base =
            std::env::temp_dir().join(format!("hyprdesk-print-copie-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let source = base.join("source");
        std::fs::write(&source, b"abc").unwrap();
        let cible = base.join("envoi").join("1");
        let fd = std::os::fd::OwnedFd::from(std::fs::File::open(&source).unwrap());
        assert_eq!(copier(fd, &cible).unwrap(), 3);
        assert_eq!(std::fs::read(&cible).unwrap(), b"abc");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&cible), 0o600);
        assert_eq!(mode(&base.join("envoi")), 0o700);
        // Jamais par-dessus un fichier existant.
        let fd = std::os::fd::OwnedFd::from(std::fs::File::open(&source).unwrap());
        assert!(copier(fd, &cible).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
