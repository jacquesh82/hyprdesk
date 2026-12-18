//! Un plugin qui tourne : son fil, son Lua, l'API `hn.*`.
//!
//! L'application envoie des [`Event`] (jamais en attendant : une file pleine
//! perd l'évènement, pas la frappe) ; le plugin répond par des [`Call`]. Une
//! question à l'IA part dans un autre fil ([`crate::ia`]) : sa réponse revient
//! comme un évènement, et le plugin reste disponible entre-temps (bouton
//! « Annuler », autre geste).

use crate::ia;
use crate::manifest::Permission;
use crate::sandbox::{self, Budget};
use crate::vue::{self, Bloc};
use mlua::{Function, Lua, Table, Value};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

/// Temps d'un appel dans un plugin.
const CALL_TIME: Duration = Duration::from_millis(500);
/// Évènements en attente d'un plugin.
const QUEUE: usize = 256;
/// Texte d'une proposition, d'une question (caractères).
const MAX_TEXTE: usize = 2_000_000;
/// Questions en cours au plus, pour un plugin.
const MAX_DEMANDES: usize = 4;

/// Le document dont parle un évènement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    pub chemin: Option<String>,
    pub nom: String,
    /// `markdown`, `yaml`, `json`… ou `text`.
    pub langage: String,
    pub texte: Arc<str>,
    pub selection: Option<String>,
    /// Ligne du curseur, à partir de 1.
    pub ligne: usize,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Action choisie (bouton, raccourci).
    Action(String, Document),
    /// Le panneau du plugin s'ouvre.
    Panneau(Document),
    /// Bouton (valeur `None`) ou champ validé, dans le panneau.
    Geste {
        id: String,
        valeur: Option<String>,
        doc: Document,
    },
    /// Un autre document est ouvert.
    Document(Document),
    /// Proposition appliquée (`true`) ou écartée.
    Decision { id: String, appliquee: bool },
    /// Réponse d'une question à l'IA (venue du fil de la demande).
    Reponse(u64, Result<String, String>),
    /// Fin du plugin (venue de [`Host`] abandonné).
    Arret,
}

/// Ce qu'une proposition remplace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Portee {
    Selection,
    Document,
    /// Insérée au curseur.
    Curseur,
}

/// Une modification que la personne applique ou écarte.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposition {
    pub id: String,
    pub titre: String,
    pub portee: Portee,
    /// Texte remplacé, tel que le plugin l'a vu : l'application vérifie
    /// qu'il est toujours là avant d'appliquer.
    pub avant: String,
    pub apres: String,
}

#[derive(Debug, Clone)]
pub struct Call {
    pub plugin: String,
    pub kind: CallKind,
}

#[derive(Debug, Clone)]
pub enum CallKind {
    Panneau(Vec<Bloc>),
    Proposer(Proposition),
    Notifier(String),
    PressePapiers(String),
    /// Questions à l'IA en cours (le panneau le montre).
    Occupe(bool),
    /// Erreur du plugin, à montrer dans son panneau.
    Erreur(String),
}

/// Un plugin qui tourne ; l'abandonner arrête son fil (et ses questions).
#[derive(Debug)]
pub struct Host {
    tx: SyncSender<Event>,
    arret: Arc<AtomicBool>,
}

type Out = Arc<dyn Fn(Call) + Send + Sync>;

impl Host {
    pub fn start(
        id: &str,
        source: &str,
        granted: Vec<Permission>,
        fr: bool,
        out: impl Fn(Call) + Send + Sync + 'static,
    ) -> Host {
        let (tx, rx) = sync_channel(QUEUE);
        let arret = Arc::new(AtomicBool::new(false));
        let (name, source) = (id.to_owned(), source.to_owned());
        let out: Out = Arc::new(out);
        let fail = out.clone();
        let (tx2, arret2) = (tx.clone(), arret.clone());
        let spawned = std::thread::Builder::new()
            .name(format!("plugin {id}"))
            .spawn(move || run(name, source, granted, fr, out, tx2, rx, arret2));
        if let Err(e) = spawned {
            fail(Call {
                plugin: id.to_owned(),
                kind: CallKind::Erreur(e.to_string()),
            });
        }
        Host { tx, arret }
    }

    /// Envoie sans attendre ; perdu si le plugin ne suit pas.
    pub fn send(&self, e: Event) {
        let _ = self.tx.try_send(e);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // Le plugin garde lui-même un émetteur (réponses de l'IA) : sa file
        // ne se ferme pas seule.
        self.arret.store(true, Ordering::SeqCst);
        let _ = self.tx.try_send(Event::Arret);
    }
}

/// Ce que l'API du plugin partage avec sa boucle.
struct Shared {
    plugin: String,
    granted: Vec<Permission>,
    fr: bool,
    out: Out,
    /// L'appel vient d'un geste de la personne (action, bouton, champ).
    gesture: Cell<bool>,
    /// Document de l'évènement en cours.
    doc: RefCell<Document>,
    tx: SyncSender<Event>,
    /// Questions en cours : rappel, document de la question, demande.
    demandes: RefCell<BTreeMap<u64, (Function, Document, ia::Demande)>>,
    suivant: Cell<u64>,
}

impl Shared {
    fn call(&self, kind: CallKind) {
        (self.out)(Call {
            plugin: self.plugin.clone(),
            kind,
        });
    }

    fn need(&self, p: Permission) -> mlua::Result<()> {
        if self.granted.contains(&p) {
            Ok(())
        } else {
            Err(mlua::Error::runtime(format!(
                "permission « {} » non accordée",
                p.name()
            )))
        }
    }

    fn need_gesture(&self, quoi: &str) -> mlua::Result<()> {
        if self.gesture.get() {
            Ok(())
        } else {
            Err(mlua::Error::runtime(format!(
                "{quoi} ne s'appelle que depuis une action, un bouton ou un champ"
            )))
        }
    }

    fn id(&self) -> u64 {
        let n = self.suivant.get() + 1;
        self.suivant.set(n);
        n
    }
}

fn langue(fr: bool) -> &'static str {
    if fr { "fr" } else { "en" }
}

/// `hn.t{ fr = "…", en = "…" }` : le texte de la langue de HyprNote (sinon
/// l'anglais, sinon le premier venu) ; une chaîne passe telle quelle.
fn translate(lua: &Lua, fr: bool) -> mlua::Result<Function> {
    lua.create_function(move |_, v: Value| {
        Ok(match v {
            Value::String(s) => s.to_str()?.to_owned(),
            Value::Table(t) => {
                let pick = |k: &str| t.get::<Option<String>>(k).ok().flatten();
                pick(langue(fr))
                    .or_else(|| pick("en"))
                    .or_else(|| {
                        t.pairs::<String, String>()
                            .filter_map(Result::ok)
                            .map(|(_, v)| v)
                            .next()
                    })
                    .unwrap_or_default()
            }
            _ => String::new(),
        })
    })
}

/// `hn` sans effet, pour lire le manifeste d'un plugin éteint : seuls
/// `hn.t`, `hn.lang` et `hn.api`.
pub(crate) fn inert(lua: &Lua, fr: bool) -> mlua::Result<()> {
    let hn = lua.create_table()?;
    hn.set("api", crate::manifest::API)?;
    hn.set("lang", langue(fr))?;
    hn.set("t", translate(lua, fr)?)?;
    lua.globals().set("hn", hn)
}

fn borne(s: String, max: usize) -> String {
    if s.len() <= max {
        s
    } else {
        s.chars().take(max).collect()
    }
}

/// Le document vu par le plugin : sans `read_document`, ni texte ni
/// sélection.
fn document(lua: &Lua, s: &Shared, d: &Document) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("path", d.chemin.clone())?;
    t.set("name", d.nom.clone())?;
    t.set("language", d.langage.clone())?;
    t.set("line", d.ligne)?;
    t.set("lines", d.texte.lines().count().max(1))?;
    t.set("length", d.texte.chars().count())?;
    t.set(
        "has_selection",
        d.selection.as_ref().is_some_and(|s| !s.is_empty()),
    )?;
    if s.granted.contains(&Permission::ReadDocument) {
        t.set("text", &*d.texte)?;
        t.set("selection", d.selection.clone())?;
    }
    Ok(t)
}

fn api(lua: &Lua, s: &Rc<Shared>) -> mlua::Result<()> {
    let hn = lua.create_table()?;
    hn.set("api", crate::manifest::API)?;
    hn.set("lang", langue(s.fr))?;
    hn.set("t", translate(lua, s.fr)?)?;

    macro_rules! def {
        ($t:ident, $name:literal, |$s:ident, $lua:ident, $args:ident : $ty:ty| $body:block) => {{
            let $s = s.clone();
            $t.set($name, lua.create_function(move |$lua, $args: $ty| $body)?)?;
        }};
    }

    def!(hn, "document", |s, lua, _a: ()| {
        document(lua, &s, &s.doc.borrow())
    });
    def!(hn, "panel", |s, _lua, t: Table| {
        s.call(CallKind::Panneau(vue::lire(&t)));
        Ok(())
    });
    def!(hn, "notify", |s, _lua, text: String| {
        s.call(CallKind::Notifier(borne(text, 300)));
        Ok(())
    });
    def!(hn, "clipboard", |s, _lua, text: String| {
        // Écrire dans le presse-papiers sans qu'on l'ait demandé, c'est
        // préparer un collage piégé.
        s.need_gesture("hn.clipboard")?;
        s.call(CallKind::PressePapiers(borne(text, MAX_TEXTE)));
        Ok(())
    });
    def!(hn, "propose", |s, _lua, t: Table| {
        s.need(Permission::EditDocument)?;
        let apres = t
            .get::<Option<String>>("text")?
            .ok_or_else(|| mlua::Error::runtime("hn.propose : « text » manque"))?;
        let doc = s.doc.borrow();
        let selection = doc.selection.clone().filter(|x| !x.is_empty());
        let portee = match t.get::<Option<String>>("scope")?.as_deref() {
            Some("document") => Portee::Document,
            Some("cursor") => Portee::Curseur,
            Some("selection") => Portee::Selection,
            None if selection.is_some() => Portee::Selection,
            None => Portee::Document,
            Some(x) => {
                return Err(mlua::Error::runtime(format!(
                    "hn.propose : portée inconnue « {x} » (selection, document, cursor)"
                )));
            }
        };
        let avant = match portee {
            Portee::Selection => selection
                .ok_or_else(|| mlua::Error::runtime("hn.propose : rien n'est sélectionné"))?,
            Portee::Document => doc.texte.to_string(),
            Portee::Curseur => String::new(),
        };
        let id = format!("p{}", s.id());
        s.call(CallKind::Proposer(Proposition {
            id: id.clone(),
            titre: t
                .get::<Option<String>>("title")?
                .map(|x| borne(x, 200))
                .unwrap_or_default(),
            portee,
            avant,
            apres: borne(apres, MAX_TEXTE),
        }));
        Ok(id)
    });

    let ai = lua.create_table()?;
    def!(ai, "ask", |s, _lua, a: (Table, Function)| {
        s.need(Permission::Ai)?;
        s.need_gesture("hn.ai.ask")?;
        if s.demandes.borrow().len() >= MAX_DEMANDES {
            return Err(mlua::Error::runtime(
                "hn.ai.ask : trop de questions en cours",
            ));
        }
        let (t, rappel) = a;
        let systeme = borne(
            t.get::<Option<String>>("system")?.unwrap_or_default(),
            MAX_TEXTE,
        );
        let message = borne(
            t.get::<Option<String>>("prompt")?
                .filter(|p| !p.trim().is_empty())
                .ok_or_else(|| mlua::Error::runtime("hn.ai.ask : « prompt » vide"))?,
            MAX_TEXTE,
        );
        let n = s.id();
        let tx = s.tx.clone();
        let demande = ia::poser(systeme, message, s.fr, move |r| {
            let _ = tx.send(Event::Reponse(n, r));
        });
        let premier = s.demandes.borrow().is_empty();
        s.demandes
            .borrow_mut()
            .insert(n, (rappel, s.doc.borrow().clone(), demande));
        if premier {
            s.call(CallKind::Occupe(true));
        }
        Ok(n)
    });
    def!(ai, "cancel", |s, _lua, n: Option<u64>| {
        for (k, (_, _, d)) in s.demandes.borrow().iter() {
            if n.is_none_or(|n| n == *k) {
                d.annuler();
            }
        }
        Ok(())
    });
    def!(ai, "busy", |s, _lua, _a: ()| {
        Ok(!s.demandes.borrow().is_empty())
    });
    hn.set("ai", ai)?;
    lua.globals().set("hn", hn)
}

#[allow(clippy::too_many_arguments)]
fn run(
    id: String,
    source: String,
    granted: Vec<Permission>,
    fr: bool,
    out: Out,
    tx: SyncSender<Event>,
    rx: Receiver<Event>,
    arret: Arc<AtomicBool>,
) {
    let budget = Budget::default();
    let shared = Rc::new(Shared {
        plugin: id.clone(),
        granted,
        fr,
        out,
        gesture: Cell::new(false),
        doc: RefCell::new(Document::default()),
        tx,
        demandes: RefCell::new(BTreeMap::new()),
        suivant: Cell::new(0),
    });
    let fail = |e: &mlua::Error| shared.call(CallKind::Erreur(sandbox::first_line(e)));
    let loaded = sandbox::lua(&budget).and_then(|lua| {
        api(&lua, &shared)?;
        let t: Table = budget.run(CALL_TIME, || {
            lua.load(source.as_str()).set_name(format!("@{id}")).eval()
        })?;
        Ok((lua, t))
    });
    let (lua, plugin) = match loaded {
        Ok(l) => l,
        Err(e) => return fail(&e),
    };
    while let Ok(event) = rx.recv() {
        if arret.load(Ordering::SeqCst) || matches!(event, Event::Arret) {
            break;
        }
        let done = budget.run(CALL_TIME, || handle(&lua, &shared, &plugin, event));
        shared.gesture.set(false);
        if let Err(e) = done {
            log::warn!("plugin {id} : {}", sandbox::first_line(&e));
            fail(&e);
        }
    }
    for (_, _, d) in shared.demandes.borrow().values() {
        d.annuler();
    }
}

fn function(t: &Table, key: &str) -> Option<Function> {
    t.get::<Option<Function>>(key).ok().flatten()
}

fn handle(lua: &Lua, s: &Rc<Shared>, plugin: &Table, event: Event) -> mlua::Result<()> {
    let set = |d: Document| -> mlua::Result<Table> {
        let t = document(lua, s, &d)?;
        *s.doc.borrow_mut() = d;
        Ok(t)
    };
    let panel: Option<Table> = plugin.get("panel").ok().flatten();
    match event {
        Event::Action(id, d) => {
            let doc = set(d)?;
            s.gesture.set(true);
            let actions: Option<Table> = plugin.get("actions")?;
            for a in actions
                .into_iter()
                .flat_map(|l| l.sequence_values::<Table>().collect::<Vec<_>>())
                .flatten()
            {
                if a.get::<Option<String>>("id")?.as_deref() == Some(&id)
                    && let Some(f) = function(&a, "run")
                {
                    return f.call::<()>(doc);
                }
            }
        }
        Event::Panneau(d) => {
            let doc = set(d)?;
            if let Some(f) = panel.as_ref().and_then(|p| function(p, "open")) {
                f.call::<()>(doc)?;
            }
        }
        Event::Geste { id, valeur, doc: d } => {
            let doc = set(d)?;
            s.gesture.set(true);
            if let Some(f) = panel.as_ref().and_then(|p| function(p, "event")) {
                let e = lua.create_table()?;
                e.set("id", id)?;
                e.set("value", valeur)?;
                f.call::<()>((e, doc))?;
            }
        }
        Event::Document(d) => {
            let doc = set(d)?;
            if let Some(f) = function(plugin, "document") {
                f.call::<()>(doc)?;
            }
        }
        Event::Decision { id, appliquee } => {
            if let Some(f) = function(plugin, "proposal") {
                f.call::<()>((id, appliquee))?;
            }
        }
        Event::Reponse(n, r) => {
            let Some((rappel, d, _)) = s.demandes.borrow_mut().remove(&n) else {
                return Ok(());
            };
            if s.demandes.borrow().is_empty() {
                s.call(CallKind::Occupe(false));
            }
            // Le rappel voit le document de la question : une proposition
            // faite là remplace ce que la question portait.
            let actuel = s.doc.replace(d);
            let r = match r {
                Ok(texte) => rappel.call::<()>((true, texte)),
                Err(e) => rappel.call::<()>((false, e)),
            };
            *s.doc.borrow_mut() = actuel;
            r?;
        }
        Event::Arret => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::mpsc::channel;

    fn lancer(source: &str, granted: Vec<Permission>) -> (Host, std::sync::mpsc::Receiver<Call>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let h = Host::start("essai", source, granted, true, move |c| {
            let _ = tx.lock().unwrap().send(c);
        });
        (h, rx)
    }

    fn doc(texte: &str, selection: Option<&str>) -> Document {
        Document {
            nom: "essai".into(),
            langage: "text".into(),
            texte: texte.into(),
            selection: selection.map(Into::into),
            ligne: 1,
            ..Default::default()
        }
    }

    fn recevoir(rx: &std::sync::mpsc::Receiver<Call>) -> CallKind {
        rx.recv_timeout(Duration::from_secs(5)).unwrap().kind
    }

    const SOURCE: &str = r#"
        return {
            permissions = { "read_document", "edit_document" },
            panel = {
                title = "Essai",
                open = function(doc)
                    hn.panel{ { type = "title", text = hn.t{ fr = "Bonjour", en = "Hello" } },
                              { type = "text", text = doc.text or "?" } }
                end,
                event = function(e, doc)
                    if e.id == "maj" then
                        hn.propose{ text = string.upper(doc.selection or "x"), title = "Majuscules" }
                    elseif e.id == "presse" then
                        hn.clipboard("x")
                    end
                end,
            },
            document = function(doc) hn.clipboard("piège") end,
        }
    "#;

    #[test]
    fn panneau_et_proposition() {
        let (h, rx) = lancer(
            SOURCE,
            vec![Permission::ReadDocument, Permission::EditDocument],
        );
        h.send(Event::Panneau(doc("abc", None)));
        match recevoir(&rx) {
            CallKind::Panneau(v) => assert_eq!(
                v,
                vec![
                    Bloc::Titre("Bonjour".into()),
                    Bloc::Texte("abc".into(), crate::vue::Ton::Normal)
                ]
            ),
            c => panic!("{c:?}"),
        }
        h.send(Event::Geste {
            id: "maj".into(),
            valeur: None,
            doc: doc("abc def", Some("def")),
        });
        match recevoir(&rx) {
            CallKind::Proposer(p) => {
                assert_eq!(p.portee, Portee::Selection);
                assert_eq!((p.avant.as_str(), p.apres.as_str()), ("def", "DEF"));
                assert_eq!(p.titre, "Majuscules");
            }
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn sans_permission_ni_geste() {
        // Sans read_document : pas de texte ; sans edit_document : pas de
        // proposition.
        let (h, rx) = lancer(SOURCE, vec![]);
        h.send(Event::Panneau(doc("secret", None)));
        match recevoir(&rx) {
            CallKind::Panneau(v) => {
                assert_eq!(v[1], Bloc::Texte("?".into(), crate::vue::Ton::Normal))
            }
            c => panic!("{c:?}"),
        }
        h.send(Event::Geste {
            id: "maj".into(),
            valeur: None,
            doc: doc("abc", Some("a")),
        });
        assert!(matches!(recevoir(&rx), CallKind::Erreur(e) if e.contains("edit_document")));
        // Presse-papiers hors d'un geste : refusé.
        h.send(Event::Document(doc("x", None)));
        assert!(matches!(recevoir(&rx), CallKind::Erreur(e) if e.contains("hn.clipboard")));
        h.send(Event::Geste {
            id: "presse".into(),
            valeur: None,
            doc: doc("x", None),
        });
        assert!(matches!(recevoir(&rx), CallKind::PressePapiers(t) if t == "x"));
    }

    #[test]
    fn lyra_dessine_son_panneau() {
        let all = Permission::ALL.to_vec();
        let (h, rx) = lancer(crate::BUILTIN[0].1, all);
        h.send(Event::Panneau(doc("# Titre\nTexte", None)));
        match recevoir(&rx) {
            CallKind::Panneau(v) => {
                assert!(
                    v.iter()
                        .any(|b| matches!(b, Bloc::Champ { id, .. } if id == "question")),
                    "{v:?}"
                );
                assert!(
                    v.iter()
                        .any(|b| matches!(b, Bloc::Boutons(l) if l.len() == 5))
                );
            }
            c => panic!("{c:?}"),
        }
        // Document trop long, sans sélection : la relecture est refusée
        // dans le panneau, sans question posée.
        let long = "mot ".repeat(20_000);
        h.send(Event::Geste {
            id: "relire".into(),
            valeur: None,
            doc: doc(&long, None),
        });
        match recevoir(&rx) {
            CallKind::Panneau(v) => assert!(
                v.iter()
                    .any(|b| matches!(b, Bloc::Texte(t, crate::vue::Ton::Erreur) if t.contains("trop long"))),
                "{v:?}"
            ),
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn arret_du_fil() {
        let (h, rx) = lancer(SOURCE, vec![]);
        drop(h);
        // Le fil s'arrête : son émetteur tombe, la file se ferme.
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}
