//! `kinesis.db` par la socket de Kinesis : les demandes et leurs réponses.
//!
//! Rien ici n'est propre à un domaine : le bureau y range ses réglages
//! (`crate::config::depot`), et une page peut y régler le compositeur. Un refus
//! de Kinesis revient entier à l'appelant, avec chaque faute et sa raison. Le
//! protocole est décrit dans `docs/KINESIS-DB.md` de Kinesis ; le transport est
//! dans `hyprdesk_compositeur::base`.

use std::collections::BTreeMap;
use std::io::{self, Write as _};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::compositeur::base::{self, Acces};

/// Ce que tient un domaine. Jamais déclaré, il est en version 0.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Domaine {
    pub version: u32,
    /// Le dernier lot que cette lecture prend en compte.
    pub batch: i64,
    pub values: BTreeMap<String, Value>,
}

/// Ce qu'on range dans un domaine ; une valeur `None` est oubliée.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Depot {
    pub version: u32,
    /// La version d'où l'on vient, quand elle change (0 la première fois).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    pub values: BTreeMap<String, Option<Value>>,
}

/// Une déclaration du compositeur : `setting`, `bind`, `monitor`…
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Declaration {
    pub kind: String,
    pub name: String,
    pub value: Option<Value>,
}

/// Tout ce qui change d'un coup : tout passe, ou rien.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Lot {
    pub reason: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Declaration>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub domains: BTreeMap<String, Depot>,
}

/// Un lot accepté : il est sur le disque.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Range {
    pub batch: i64,
    #[serde(default)]
    pub remarks: Vec<String>,
}

/// Un Lua rangé dans la base : ses textes, et celui qui commence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Programme {
    pub folder: String,
    pub entry: String,
    pub sources: BTreeMap<String, String>,
}

/// Une raison de refuser : dans une sorte du compositeur, ou un domaine.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Faute {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    pub name: String,
    pub message: String,
}

impl std::fmt::Display for Faute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.name.as_str() {
            "" => write!(f, "{}", self.message),
            nom => write!(f, "{nom} : {}", self.message),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Echec {
    /// Kinesis refuse le lot : rien n'a changé.
    Refus(Vec<Faute>),
    /// La demande n'y est pour rien : Kinesis absent, figé, base occupée.
    Impossible(String),
}

impl std::fmt::Display for Echec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Echec::Refus(fautes) => {
                let fautes: Vec<String> = fautes.iter().map(Faute::to_string).collect();
                write!(
                    f,
                    "{}",
                    crate::tr!("refusé par Kinesis : {e}", e = fautes.join(" ; "))
                )
            }
            Echec::Impossible(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for Echec {
    fn from(e: io::Error) -> Self {
        Echec::Impossible(crate::tr!("Kinesis ne répond pas : {e}", e = e))
    }
}

impl From<serde_json::Error> for Echec {
    fn from(e: serde_json::Error) -> Self {
        Echec::Impossible(crate::tr!("réponse de Kinesis illisible : {e}", e = e))
    }
}

impl From<Echec> for io::Error {
    fn from(e: Echec) -> Self {
        io::Error::other(e.to_string())
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Reponse {
    Done,
    Domain(Domaine),
    Configured(Range),
    Refused(Vec<Faute>),
    Lua(Option<Programme>),
    Error(String),
}

/// La base, par la socket de la session ou, hors session, par le programme
/// `kinesis`.
#[derive(Debug, Clone)]
pub struct Base {
    acces: Acces,
}

impl Base {
    /// `None` sur hyprdesk, ou sans Kinesis.
    pub fn ouvrir() -> Option<Base> {
        base::acces().map(Base::par)
    }

    pub fn par(acces: Acces) -> Base {
        Base { acces }
    }

    pub fn acces(&self) -> &Acces {
        &self.acces
    }

    pub fn lire(&self, domaine: &str) -> Result<Domaine, Echec> {
        let texte = base::lire_domaine(&self.acces, domaine)?;
        match &self.acces {
            Acces::Prise(_) => match reponse(&texte)? {
                Reponse::Domain(d) => Ok(d),
                autre => Err(inattendue(&autre)),
            },
            Acces::Programme(_) => Ok(serde_json::from_str(&texte)?),
        }
    }

    /// Range un lot. Hors session, seuls les domaines s'écrivent d'ici.
    pub fn configurer(&self, lot: &Lot) -> Result<Range, Echec> {
        match &self.acces {
            Acces::Prise(p) => {
                let demande = json!({ "configure": lot }).to_string();
                match reponse(&base::demander(p, &demande)?)? {
                    Reponse::Configured(r) => Ok(r),
                    autre => Err(inattendue(&autre)),
                }
            }
            Acces::Programme(p) if lot.changes.is_empty() => {
                let fichier = Passager::nouveau(&serde_json::to_vec(&lot.domains)?)?;
                let chemin = fichier.0.to_string_lossy();
                base::commande(p, &["domain", "apply", &chemin])
                    .map_err(|e| Echec::Impossible(e.to_string()))?;
                Ok(Range::default())
            }
            Acces::Programme(_) => Err(hors_session()),
        }
    }

    /// Le Lua que la base garde pour ce domaine.
    pub fn lire_lua(&self, domaine: &str) -> Result<Option<Programme>, Echec> {
        match &self.acces {
            Acces::Prise(p) => {
                let demande = json!({ "read-lua": { "domain": domaine } }).to_string();
                match reponse(&base::demander(p, &demande)?)? {
                    Reponse::Lua(l) => Ok(l),
                    autre => Err(inattendue(&autre)),
                }
            }
            Acces::Programme(p) => Ok(serde_json::from_str(&base::commande(
                p,
                &["domain", "lua", domaine],
            )?)?),
        }
    }

    /// Range un Lua à la place de celui du domaine, sans l'exécuter.
    pub fn injecter_lua(
        &self,
        domaine: &str,
        motif: &str,
        programme: &Programme,
    ) -> Result<(), Echec> {
        self.faire(json!({ "inject-lua": {
            "domain": domaine,
            "reason": motif,
            "obsolete": [],
            "program": programme,
        } }))
    }

    /// Reprend le Lua d'avant la dernière injection.
    pub fn annuler_lua(&self, domaine: &str) -> Result<(), Echec> {
        self.faire(json!({ "undo-lua": { "domain": domaine } }))
    }

    fn faire(&self, demande: Value) -> Result<(), Echec> {
        let Acces::Prise(p) = &self.acces else {
            return Err(hors_session());
        };
        match reponse(&base::demander(p, &demande.to_string())?)? {
            Reponse::Done => Ok(()),
            autre => Err(inattendue(&autre)),
        }
    }
}

fn reponse(ligne: &str) -> Result<Reponse, Echec> {
    match serde_json::from_str(ligne)? {
        Reponse::Refused(fautes) => Err(Echec::Refus(fautes)),
        // Une demande qu'il ne connaît pas : d'avant les domaines.
        Reponse::Error(e) if e.contains("unknown variant") => Err(Echec::Impossible(
            crate::i18n::tr(
                "ce Kinesis ne sait pas encore ranger les réglages du bureau : le mettre à jour",
            )
            .into(),
        )),
        Reponse::Error(e) => Err(Echec::Impossible(e)),
        r => Ok(r),
    }
}

fn inattendue(r: &Reponse) -> Echec {
    Echec::Impossible(crate::tr!(
        "réponse de Kinesis illisible : {e}",
        e = format!("{r:?}")
    ))
}

fn hors_session() -> Echec {
    Echec::Impossible(crate::i18n::tr("à faire dans une session Kinesis").into())
}

/// Un fichier le temps d'une commande : lisible par nous seuls, puis effacé.
struct Passager(std::path::PathBuf);

impl Passager {
    fn nouveau(contenu: &[u8]) -> io::Result<Passager> {
        use std::os::unix::fs::OpenOptionsExt;
        let dossier = crate::policy::runtime_dir().unwrap_or_else(|_| std::env::temp_dir());
        let chemin = dossier.join(format!(
            ".hyprdesk-depot-{}-{}.json",
            std::process::id(),
            crate::storage::revision()
        ));
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&chemin)?;
        let p = Passager(chemin);
        f.write_all(contenu)?;
        Ok(p)
    }
}

impl Drop for Passager {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Un Kinesis de papier : il tient des domaines et des Lua en mémoire, et
/// répond comme le vrai sur une socket.
#[cfg(test)]
pub mod papier {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    pub struct Tenu {
        pub domaines: BTreeMap<String, Domaine>,
        pub lua: BTreeMap<String, Programme>,
        /// Chaque demande reçue, telle quelle.
        pub recues: Vec<Value>,
        /// Refuse tout lot, avec cette raison.
        pub refus: Option<String>,
        suiveurs: Vec<UnixStream>,
    }

    pub struct Papier {
        pub tenu: Arc<Mutex<Tenu>>,
        pub prise: PathBuf,
        dossier: PathBuf,
    }

    impl Papier {
        pub fn lancer(nom: &str) -> Papier {
            let dossier = std::env::temp_dir().join(format!(
                "hyprdesk-papier-{nom}-{}-{}",
                std::process::id(),
                crate::storage::revision()
            ));
            std::fs::create_dir_all(&dossier).unwrap();
            let prise = dossier.join("k.sock");
            let ecoute = UnixListener::bind(&prise).unwrap();
            let tenu = Arc::new(Mutex::new(Tenu::default()));
            let t = tenu.clone();
            std::thread::spawn(move || {
                for flux in ecoute.incoming() {
                    let Ok(mut flux) = flux else { break };
                    let mut ligne = String::new();
                    let lu = BufReader::new(flux.try_clone().unwrap()).read_line(&mut ligne);
                    if lu.is_err() || ligne.is_empty() {
                        continue;
                    }
                    let r = repondre(&mut t.lock().unwrap(), &ligne, &flux);
                    let _ = flux.write_all(format!("{r}\n").as_bytes());
                }
            });
            Papier {
                tenu,
                prise,
                dossier,
            }
        }

        pub fn base(&self) -> Base {
            Base::par(Acces::Prise(self.prise.clone()))
        }

        pub fn dossier(&self) -> &std::path::Path {
            &self.dossier
        }
    }

    impl Drop for Papier {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dossier);
        }
    }

    fn repondre(t: &mut Tenu, ligne: &str, flux: &UnixStream) -> Value {
        let demande: Value = serde_json::from_str(ligne).unwrap();
        t.recues.push(demande.clone());
        let (nom, corps) = demande.as_object().unwrap().iter().next().unwrap();
        let domaine = corps["domain"].as_str().unwrap_or_default().to_string();
        match nom.as_str() {
            "read-domain" => {
                let d = t.domaines.get(&domaine).cloned().unwrap_or_default();
                json!({"domain": {"version": d.version, "batch": d.batch, "values": d.values}})
            }
            "configure" => configurer(t, corps),
            "read-lua" => json!({ "lua": t.lua.get(&domaine) }),
            "inject-lua" => {
                let p = serde_json::from_value(corps["program"].clone()).unwrap();
                t.lua.insert(domaine, p);
                json!("done")
            }
            "watch" => {
                t.suiveurs.push(flux.try_clone().unwrap());
                json!("done")
            }
            autre => json!({ "error": format!("unknown variant `{autre}`") }),
        }
    }

    fn configurer(t: &mut Tenu, corps: &Value) -> Value {
        if let Some(raison) = &t.refus {
            return json!({"refused": [{"domain": "desktop", "name": "bar.height", "message": raison}]});
        }
        let mut dernier = 0;
        for (nom, depot) in corps["domains"].as_object().into_iter().flatten() {
            let d = t.domaines.entry(nom.clone()).or_default();
            let version = depot["version"].as_u64().unwrap() as u32;
            let attendue = depot["from"].as_u64().map_or(version, |v| v as u32);
            if attendue != d.version {
                let message = format!("la base en est à la version {}", d.version);
                return json!({"refused": [{"domain": nom, "name": "", "message": message}]});
            }
            d.version = version;
            d.batch += 1;
            dernier = d.batch;
            for (cle, valeur) in depot["values"].as_object().unwrap() {
                match valeur {
                    Value::Null => d.values.remove(cle),
                    v => d.values.insert(cle.clone(), v.clone()),
                };
            }
        }
        for s in &mut t.suiveurs {
            let _ = s.write_all(format!("{{\"changed\":{{\"batch\":{dernier}}}}}\n").as_bytes());
        }
        json!({"configured": {"batch": dernier, "remarks": []}})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depot(from: Option<u32>, nom: &str, v: Option<Value>) -> Lot {
        Lot {
            reason: "essai".into(),
            domains: [(
                "autre".to_string(),
                Depot {
                    version: 1,
                    from,
                    values: [(nom.to_string(), v)].into(),
                },
            )]
            .into(),
            ..Default::default()
        }
    }

    #[test]
    fn un_domaine_s_ecrit_et_se_relit() {
        let k = papier::Papier::lancer("domaine");
        let b = k.base();
        assert_eq!(b.lire("autre").unwrap(), Domaine::default());
        let r = b.configurer(&depot(Some(0), "a.b", Some(json!([1, "x"]))));
        assert_eq!(r.unwrap().batch, 1);
        let d = b.lire("autre").unwrap();
        assert_eq!((d.version, &d.values["a.b"]), (1, &json!([1, "x"])));
        b.configurer(&depot(None, "a.b", None)).unwrap();
        assert!(b.lire("autre").unwrap().values.is_empty());
        // La forme exacte : celle de docs/KINESIS-DB.md.
        let t = k.tenu.lock().unwrap();
        assert_eq!(
            t.recues[1],
            json!({"configure": {"reason": "essai", "domains":
                {"autre": {"version": 1, "from": 0, "values": {"a.b": [1, "x"]}}}}})
        );
        assert_eq!(
            t.recues[3]["configure"]["domains"]["autre"],
            json!({"version": 1, "values": {"a.b": null}})
        );
    }

    #[test]
    fn un_refus_garde_chaque_raison() {
        let k = papier::Papier::lancer("refus");
        // Déjà déclaré : on ne repart pas de 0.
        k.base()
            .configurer(&depot(Some(0), "a", Some(json!(1))))
            .unwrap();
        let e = k
            .base()
            .configurer(&depot(Some(0), "a", Some(json!(2))))
            .unwrap_err();
        let Echec::Refus(fautes) = &e else {
            panic!("{e}")
        };
        assert_eq!(fautes[0].domain.as_deref(), Some("autre"));
        assert!(e.to_string().contains("la base en est à la version 1"));
        // Une sorte du compositeur, nommée.
        let r = reponse(r#"{"refused":[{"kind":"setting","name":"x.y","message":"inconnu"}]}"#);
        assert!(r.unwrap_err().to_string().contains("x.y : inconnu"));
    }

    #[test]
    fn une_declaration_du_compositeur() {
        let lot = Lot {
            reason: "bordure".into(),
            changes: vec![Declaration {
                kind: "setting".into(),
                name: "windows.border".into(),
                value: Some(json!(4)),
            }],
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&lot).unwrap(),
            json!({"reason": "bordure",
                "changes": [{"kind": "setting", "name": "windows.border", "value": 4}]})
        );
    }

    #[test]
    fn ce_qui_empeche_se_dit() {
        let absent = Base::par(Acces::Prise("/nulle/part.sock".into()));
        assert!(matches!(absent.lire("a"), Err(Echec::Impossible(_))));
        let vieux = reponse(r#"{"error":"unknown variant `read-domain`, expected one of"}"#);
        assert!(matches!(vieux, Err(Echec::Impossible(e)) if e.contains("Kinesis")));
        let hors = Base::par(Acces::Programme("/nulle/part".into()));
        let lot = Lot {
            changes: vec![Declaration {
                kind: "bind".into(),
                name: "SUPER + A".into(),
                value: None,
            }],
            ..Default::default()
        };
        assert_eq!(hors.configurer(&lot), Err(hors_session()));
        assert_eq!(hors.annuler_lua("a"), Err(hors_session()));
    }

    #[test]
    fn le_lua_d_un_domaine() {
        let k = papier::Papier::lancer("lua");
        assert_eq!(k.base().lire_lua("autre").unwrap(), None);
        let p = Programme {
            folder: "/x".into(),
            entry: "a.lua".into(),
            sources: [("a.lua".to_string(), "return 1".to_string())].into(),
        };
        k.base().injecter_lua("autre", "essai", &p).unwrap();
        assert_eq!(k.base().lire_lua("autre").unwrap(), Some(p));
    }
}
