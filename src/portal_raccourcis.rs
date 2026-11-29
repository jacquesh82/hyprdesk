//! Portail GlobalShortcuts (FDO.34, MLG-431) : la logique des raccourcis
//! globaux qu'une application demande, que le socle `hyprdesk-portal` sert et
//! que le gestionnaire de raccourcis de hyprdesk pose dans Hyprland.
//!
//! Décision prouvée (`design-plans/bureau-premium/plans/MLG-431.md`) :
//! hyprdesk sert toute l'interface. xdg-desktop-portal-hyprland 1.5.0 ignore
//! la touche préférée, ne rend jamais un raccourci et confond deux
//! applications hors bac à sable de même identifiant ; Hyprland 0.57 sait
//! émettre une ligne `custom>>…` sur sa socket2 (`hl.dsp.event`) à l'appui
//! comme au relâchement (`release = true`). Chaque raccourci lié devient donc
//! deux `hl.bind` dont l'action est [`charge`] ; le socle lit ces lignes
//! ([`lire_événement`]) et émet `Activated` / `Deactivated` aux sessions
//! vivantes qui le tiennent ([`visées`]).
//!
//! Ce module ne parle pas au bus et ne lance rien : il lit les raccourcis
//! demandés, traduit les touches (spec « shortcuts » de freedesktop ↔
//! combinaison de Hyprland), tient le fichier des liaisons retenues, propose
//! une touche libre, dit les conflits et forme les lignes de pose.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zbus::zvariant::{OwnedValue, Value};

/// Interface du portail servie par le socle.
pub const GLOBAL_SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
/// Version servie : 2 (`ConfigureShortcuts`), celle de la spec 1.22.
pub const VERSION: u32 = 2;

/// Réponse « fait ».
pub const OK: u32 = 0;
/// Réponse « annulé » : Annuler, Échap, la fenêtre fermée.
pub const ANNULÉ: u32 = 1;
/// Réponse « autre » : session inconnue, demande abandonnée.
pub const AUTRE: u32 = 2;

/// Nom du fichier des liaisons retenues, dans le dossier de configuration de
/// hyprdesk (`~/.config/hypr/hyprdesk/`).
pub const FICHIER: &str = "global-shortcuts.json";

/// Préfixe des événements posés dans Hyprland (`custom>>hyprdesk-gs:…`).
pub const PRÉFIXE: &str = "hyprdesk-gs";

/// Le fichier des liaisons retenues, dans `dossier` (celui de settings.lua).
pub fn chemin(dossier: &Path) -> PathBuf {
    dossier.join(FICHIER)
}

/// Un raccourci demandé par l'application (`a(sa{sv})` de `BindShortcuts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demandé {
    pub id: String,
    /// Ce que fait le raccourci, écrit par l'application.
    pub description: String,
    /// `preferred_trigger`, tel quel (`CTRL+ALT+a`).
    pub préférence: Option<String>,
}

fn chaîne(options: &HashMap<String, OwnedValue>, clé: &str) -> Option<String> {
    match options.get(clé).map(|v| &**v) {
        Some(Value::Str(s)) => Some(s.as_str().to_string()),
        _ => None,
    }
}

/// Les raccourcis demandés : identifiant vide écarté, un identifiant répété
/// gardé à sa première occurrence.
pub fn demandés(liste: &[(String, HashMap<String, OwnedValue>)]) -> Vec<Demandé> {
    let mut v: Vec<Demandé> = Vec::new();
    for (id, options) in liste {
        let id = id.trim();
        if id.is_empty() || v.iter().any(|d| d.id == id) {
            continue;
        }
        v.push(Demandé {
            id: id.to_string(),
            description: chaîne(options, "description").unwrap_or_default(),
            préférence: chaîne(options, "preferred_trigger").filter(|s| !s.trim().is_empty()),
        });
    }
    v
}

/// Modificateur de la spec « shortcuts » (`CTRL`, `ALT`, `SHIFT`, `NUM`,
/// `LOGO`) → celui de Hyprland, et son rang d'écriture.
fn modificateur(m: &str) -> Option<(&'static str, usize)> {
    Some(match m.to_ascii_uppercase().as_str() {
        "CTRL" | "CONTROL" => ("CTRL", 0),
        "ALT" => ("ALT", 1),
        "SHIFT" => ("SHIFT", 2),
        "LOGO" | "SUPER" | "META" => ("SUPER", 3),
        "NUM" => ("MOD2", 4),
        _ => return None,
    })
}

/// Touche préférée de la spec « shortcuts » (`CTRL+ALT+a`, `LOGO+Return`)
/// → combinaison de Hyprland (`CTRL + ALT + A`, `SUPER + Return`).
/// Modificateurs dans l'ordre de la HIG (CTRL, ALT, SHIFT, SUPER) ; une
/// lettre seule en capitale, comme dans binds.lua ; rien sans touche, ou
/// avec un modificateur inconnu.
pub fn combo_de_préférence(préférence: &str) -> Option<String> {
    let parts: Vec<&str> = préférence
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let (touche, mods) = parts.split_last()?;
    if modificateur(touche).is_some() {
        return None;
    }
    let mut ms: Vec<(&str, usize)> = Vec::new();
    for m in mods {
        let m = modificateur(m)?;
        if !ms.contains(&m) {
            ms.push(m);
        }
    }
    ms.sort_by_key(|(_, rang)| *rang);
    let touche = if touche.chars().count() == 1 {
        touche.to_uppercase()
    } else {
        touche.to_string()
    };
    let mut écrit: Vec<&str> = ms.iter().map(|(m, _)| *m).collect();
    écrit.push(&touche);
    let combo = écrit.join(" + ");
    crate::hypr::parse_combo(&combo).map(|_| combo)
}

/// `trigger_description` : la combinaison telle qu'on la tape, vide sans
/// touche.
pub fn description_de_touche(combo: &str) -> String {
    if combo.trim().is_empty() {
        String::new()
    } else {
        crate::essentials::pretty(combo)
    }
}

/// L'identité stable d'une application : son `app_id` ; vide (application
/// hors bac à sable sans unité nommée), le programme de l'expéditeur
/// (`programme:<nom>`), sinon `programme:?`. Deux applications ne partagent
/// ainsi jamais un raccourci (xdph les confond sous l'`app_id` vide).
pub fn identité(app_id: &str, programme: Option<&str>) -> String {
    let app_id = app_id.trim();
    if !app_id.is_empty() {
        return app_id.to_string();
    }
    match programme.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => format!("programme:{p}"),
        None => "programme:?".into(),
    }
}

/// Le nom à montrer d'une identité : l'`app_id` tel quel, le programme sans
/// son préfixe.
pub fn nom_montré(app: &str) -> &str {
    app.strip_prefix("programme:").unwrap_or(app)
}

/// L'expéditeur d'une session du frontend, lu dans son chemin
/// (`/org/freedesktop/portal/desktop/session/1_42/jeton` → `:1.42`).
pub fn expéditeur_de_session(handle: &str) -> Option<String> {
    let reste = handle.strip_prefix("/org/freedesktop/portal/desktop/session/")?;
    let (expéditeur, jeton) = reste.split_once('/')?;
    if expéditeur.is_empty() || jeton.is_empty() || jeton.contains('/') {
        return None;
    }
    Some(format!(":{}", expéditeur.replace('_', ".")))
}

/// Une liaison retenue : l'application, son raccourci, la touche choisie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Liaison {
    /// Identité de l'application ([`identité`]).
    pub app: String,
    pub id: String,
    #[serde(default)]
    pub description: String,
    /// Combinaison de Hyprland ; vide : sans touche (« Ne pas lier »).
    #[serde(default)]
    pub combo: String,
    /// Date du choix (secondes depuis l'époque Unix).
    #[serde(default)]
    pub quand: u64,
}

impl Liaison {
    pub fn liée(&self) -> bool {
        !self.combo.trim().is_empty()
    }
}

/// Le fichier des liaisons retenues.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retenues {
    #[serde(default)]
    pub liaisons: Vec<Liaison>,
}

/// Ce qu'une demande de liaison trouve dans le fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fusion {
    /// Déjà choisis : rendus sans dialogue (description à jour).
    pub connus: Vec<Liaison>,
    /// Jamais vus : le dialogue les propose.
    pub nouveaux: Vec<Demandé>,
}

impl Retenues {
    /// Le fichier lu ; illisible ou absent : vide.
    pub fn lire(texte: &str) -> Retenues {
        serde_json::from_str(texte).unwrap_or_default()
    }

    pub fn charger(fichier: &Path) -> Retenues {
        std::fs::read_to_string(fichier)
            .map(|t| Retenues::lire(&t))
            .unwrap_or_default()
    }

    pub fn texte(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into()) + "\n"
    }

    /// Écrit le fichier d'un coup (fichier temporaire puis renommage).
    pub fn enregistrer(&self, fichier: &Path) -> std::io::Result<()> {
        if let Some(d) = fichier.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = fichier.with_extension("json.tmp");
        std::fs::write(&tmp, self.texte())?;
        std::fs::rename(&tmp, fichier)
    }

    pub fn trouve(&self, app: &str, id: &str) -> Option<&Liaison> {
        self.liaisons.iter().find(|l| l.app == app && l.id == id)
    }

    /// Les liaisons d'une application, dans l'ordre du fichier.
    pub fn de<'a>(&'a self, app: &'a str) -> impl Iterator<Item = &'a Liaison> + 'a {
        self.liaisons.iter().filter(move |l| l.app == app)
    }

    /// Ce que `demandés` trouve déjà retenu pour `app`.
    pub fn fusion(&self, app: &str, demandés: &[Demandé]) -> Fusion {
        let mut f = Fusion {
            connus: Vec::new(),
            nouveaux: Vec::new(),
        };
        for d in demandés {
            match self.trouve(app, &d.id) {
                Some(l) => {
                    let mut l = l.clone();
                    if !d.description.is_empty() {
                        l.description = d.description.clone();
                    }
                    f.connus.push(l);
                }
                None => f.nouveaux.push(d.clone()),
            }
        }
        f
    }

    /// Retient (ou remplace) une liaison.
    pub fn retenir(&mut self, l: Liaison) {
        match self
            .liaisons
            .iter_mut()
            .find(|x| x.app == l.app && x.id == l.id)
        {
            Some(x) => *x = l,
            None => self.liaisons.push(l),
        }
    }

    /// Met à jour la description d'une liaison connue ; vrai si elle a changé.
    pub fn décrire(&mut self, app: &str, id: &str, description: &str) -> bool {
        match self
            .liaisons
            .iter_mut()
            .find(|x| x.app == app && x.id == id)
        {
            Some(x) if !description.is_empty() && x.description != description => {
                x.description = description.to_string();
                true
            }
            _ => false,
        }
    }

    /// Change la touche d'une liaison (vide : sans touche) ; vrai si elle a
    /// changé.
    pub fn changer(&mut self, app: &str, id: &str, combo: &str, quand: u64) -> bool {
        match self
            .liaisons
            .iter_mut()
            .find(|x| x.app == app && x.id == id)
        {
            Some(x) if x.combo != combo => {
                x.combo = combo.to_string();
                x.quand = quand;
                true
            }
            _ => false,
        }
    }

    /// Oublie une liaison : l'application la redemandera ; vrai si elle
    /// existait.
    pub fn oublier(&mut self, app: &str, id: &str) -> bool {
        let avant = self.liaisons.len();
        self.liaisons.retain(|x| !(x.app == app && x.id == id));
        self.liaisons.len() != avant
    }
}

/// Qui tient déjà une combinaison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pris {
    /// Un raccourci de hyprdesk (son libellé, en français).
    Hyprdesk(String),
    /// Un raccourci de Hyprland (son action : `exec_cmd`, `window.close`).
    Hyprland(String),
    /// Une autre liaison retenue (application, identifiant, description).
    Application {
        app: String,
        id: String,
        description: String,
    },
}

/// Une combinaison occupée et ce qui la tient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occupé {
    pub combo: (u32, String),
    pub par: Pris,
}

/// Les combinaisons occupées : raccourcis de hyprdesk, de Hyprland (hors
/// ceux posés par hyprdesk, liaisons d'applications comprises), liaisons
/// retenues — sauf `sauf` (application, identifiant), celle que l'on règle.
pub fn occupés(
    hyprdesk: &[crate::keymap::Action],
    hyprland: &[crate::keymap::Foreign],
    retenues: &Retenues,
    sauf: Option<(&str, &str)>,
) -> Vec<Occupé> {
    let mut v = Vec::new();
    for a in hyprdesk {
        if let Some(c) = crate::keymap::norm(&a.combo) {
            v.push(Occupé {
                combo: c,
                par: Pris::Hyprdesk(a.label.to_string()),
            });
        }
    }
    for f in hyprland {
        v.push(Occupé {
            combo: f.combo.clone(),
            par: Pris::Hyprland(f.what.clone()),
        });
    }
    for l in retenues.liaisons.iter().filter(|l| l.liée()) {
        if sauf == Some((l.app.as_str(), l.id.as_str())) {
            continue;
        }
        if let Some(c) = crate::keymap::norm(&l.combo) {
            v.push(Occupé {
                combo: c,
                par: Pris::Application {
                    app: l.app.clone(),
                    id: l.id.clone(),
                    description: l.description.clone(),
                },
            });
        }
    }
    v
}

/// Ce qui tient déjà `combo` (vide : libre).
pub fn conflits<'a>(combo: &str, occupés: &'a [Occupé]) -> Vec<&'a Pris> {
    let Some(c) = crate::keymap::norm(combo) else {
        return Vec::new();
    };
    occupés
        .iter()
        .filter(|o| crate::binds_file::same_combo(&o.combo, &c))
        .map(|o| &o.par)
        .collect()
}

/// Combinaisons voisines essayées quand la préférence est prise : la même
/// touche avec ces modificateurs.
const VOISINES: &[&str] = &[
    "SUPER + CTRL",
    "SUPER + ALT",
    "CTRL + ALT + SHIFT",
    "SUPER + CTRL + SHIFT",
];

/// La touche que le dialogue propose : la préférence de l'application si elle
/// est libre (ni occupée, ni déjà proposée dans ce dialogue), sinon sa touche
/// avec des modificateurs voisins libres, sinon rien — l'utilisateur en
/// saisit une.
pub fn proposer(d: &Demandé, occupés: &[Occupé], déjà: &[String]) -> Option<String> {
    let préférée = combo_de_préférence(d.préférence.as_deref()?)?;
    let libre = |c: &str| {
        conflits(c, occupés).is_empty()
            && !déjà.iter().any(|x| {
                matches!((crate::keymap::norm(x), crate::keymap::norm(c)),
                    (Some(a), Some(b)) if crate::binds_file::same_combo(&a, &b))
            })
    };
    if libre(&préférée) {
        return Some(préférée);
    }
    let touche = préférée.rsplit(" + ").next()?.to_string();
    VOISINES
        .iter()
        .map(|m| format!("{m} + {touche}"))
        .find(|c| libre(c))
}

/// Ce qui tient une combinaison, dit en clair dans le dialogue et dans
/// Réglages (« déjà pris par hyprdesk : Exposé… »).
pub fn texte_conflit(p: &Pris) -> String {
    match p {
        Pris::Hyprdesk(l) => {
            crate::tr!("déjà pris par hyprdesk : {quoi}", quoi = crate::i18n::tr(l))
        }
        Pris::Hyprland(quoi) => crate::tr!("déjà pris par Hyprland : {quoi}", quoi = quoi),
        Pris::Application {
            app,
            id,
            description,
        } => crate::tr!(
            "déjà pris par {app} : {quoi}",
            app = nom_montré(app),
            quoi = if description.is_empty() {
                id
            } else {
                description
            }
        ),
    }
}

/// Une ligne du dialogue de liaison : un raccourci nouveau et la touche
/// choisie (vide : sans touche).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ligne {
    pub id: String,
    pub description: String,
    /// La préférence de l'application, traduite (pour la dire si elle est
    /// prise).
    pub préférée: Option<String>,
    pub combo: String,
}

/// Les lignes du dialogue : pour chaque raccourci nouveau, la touche
/// proposée ([`proposer`]), sans deux fois la même.
pub fn lignes_proposées(nouveaux: &[Demandé], occupés: &[Occupé]) -> Vec<Ligne> {
    let mut déjà: Vec<String> = Vec::new();
    nouveaux
        .iter()
        .map(|d| {
            let combo = proposer(d, occupés, &déjà).unwrap_or_default();
            if !combo.is_empty() {
                déjà.push(combo.clone());
            }
            Ligne {
                id: d.id.clone(),
                description: d.description.clone(),
                préférée: d.préférence.as_deref().and_then(combo_de_préférence),
                combo,
            }
        })
        .collect()
}

/// Ce qui gêne la touche de la ligne `i` : les combinaisons occupées, et les
/// autres lignes du même dialogue (même application `app`).
pub fn conflits_de_ligne(lignes: &[Ligne], i: usize, app: &str, occupés: &[Occupé]) -> Vec<Pris> {
    let Some(l) = lignes.get(i) else {
        return Vec::new();
    };
    let Some(c) = crate::keymap::norm(&l.combo) else {
        return Vec::new();
    };
    let mut v: Vec<Pris> = conflits(&l.combo, occupés).into_iter().cloned().collect();
    for (j, autre) in lignes.iter().enumerate() {
        if j != i
            && crate::keymap::norm(&autre.combo)
                .is_some_and(|a| crate::binds_file::same_combo(&a, &c))
        {
            v.push(Pris::Application {
                app: app.to_string(),
                id: autre.id.clone(),
                description: autre.description.clone(),
            });
        }
    }
    v
}

/// « Lier » n'est permis que sans aucun conflit : deux raccourcis ne
/// partagent jamais une touche, et aucun raccourci de hyprdesk ou de
/// Hyprland n'est délié.
pub fn liable(lignes: &[Ligne], app: &str, occupés: &[Occupé]) -> bool {
    (0..lignes.len()).all(|i| conflits_de_ligne(lignes, i, app, occupés).is_empty())
}

/// La réponse du dialogue de liaison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choix {
    /// « Lier » : les touches des lignes (une ligne sans touche reste sans).
    Lier(Vec<Ligne>),
    /// « Ne pas lier » : retenus sans touche, rien n'est redemandé.
    NePasLier,
}

/// Les liaisons que le choix fait retenir pour `app` : une par raccourci
/// nouveau, dans l'ordre demandé.
pub fn à_retenir(app: &str, nouveaux: &[Demandé], choix: &Choix, quand: u64) -> Vec<Liaison> {
    nouveaux
        .iter()
        .map(|d| {
            let combo = match choix {
                Choix::Lier(lignes) => lignes
                    .iter()
                    .find(|l| l.id == d.id)
                    .map(|l| l.combo.clone())
                    .unwrap_or_default(),
                Choix::NePasLier => String::new(),
            };
            Liaison {
                app: app.to_string(),
                id: d.id.clone(),
                description: d.description.clone(),
                combo,
                quand,
            }
        })
        .collect()
}

/// La submap à remettre après une saisie de touche dans le dialogue : celle
/// d'avant (le bureau affiché : `hyprdesk`), aucune sinon.
pub fn submap_de_retour(avant: &str) -> Option<String> {
    let a = avant.trim();
    if a.is_empty() || a == "default" || a == "reset" || a == crate::hypr::CAPTURE_SUBMAP {
        None
    } else {
        Some(a.to_string())
    }
}

/// Taille (logique) du dialogue pour `n` raccourcis : la liste défile
/// au-delà de six.
pub fn taille_du_dialogue(n: usize) -> (u32, u32) {
    let lignes = n.clamp(1, 6) as u32;
    (620, 196 + 66 * lignes)
}

/// Appui ou relâchement d'un raccourci.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Geste {
    Appui,
    Relâche,
}

impl Geste {
    fn lettre(self) -> char {
        match self {
            Geste::Appui => 'p',
            Geste::Relâche => 'r',
        }
    }
}

/// Encodage d'une identité ou d'un identifiant dans une charge : tout ce qui
/// n'est pas `[A-Za-z0-9._-]` en `%XX`, pour que `:` sépare sans ambiguïté.
fn encoder(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn décoder(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = s.get(i + 1..i + 3)?;
            o.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(o).ok()
}

/// La charge de `hl.dsp.event` d'un raccourci : `hyprdesk-gs:p:<app>:<id>`.
pub fn charge(geste: Geste, app: &str, id: &str) -> String {
    format!(
        "{PRÉFIXE}:{}:{}:{}",
        geste.lettre(),
        encoder(app),
        encoder(id)
    )
}

/// Une ligne de la socket2 de Hyprland → le geste, l'application et
/// l'identifiant, si c'est un événement de hyprdesk.
pub fn lire_événement(ligne: &str) -> Option<(Geste, String, String)> {
    let charge = ligne.trim_end().strip_prefix("custom>>")?;
    let reste = charge.strip_prefix(PRÉFIXE)?.strip_prefix(':')?;
    let mut parts = reste.split(':');
    let geste = match parts.next()? {
        "p" => Geste::Appui,
        "r" => Geste::Relâche,
        _ => return None,
    };
    let app = décoder(parts.next()?)?;
    let id = décoder(parts.next()?)?;
    if parts.next().is_some() || app.is_empty() || id.is_empty() {
        return None;
    }
    Some((geste, app, id))
}

/// Les lignes Lua qui posent `liaisons` (celles qui ont une touche), dans le
/// cadre de [`lua_pose`] (fonction `keep`) : pour chacune, une liaison à
/// l'appui et une au relâchement, actives aussi bureau affiché
/// (`submap_universal`). Description en « hyprdesk : … » pour que
/// `keymap::foreign` ne les compte pas parmi celles de Hyprland.
pub fn lua_liaisons(liaisons: &[&Liaison], indent: &str) -> String {
    let q = |s: &str| format!("\"{}\"", hyprpanel_core::ipc::lua_escape(s));
    let mut lua = String::new();
    for l in liaisons.iter().filter(|l| l.liée()) {
        if crate::hypr::parse_combo(&l.combo).is_none() {
            continue;
        }
        let quoi = if l.description.is_empty() {
            l.id.as_str()
        } else {
            l.description.as_str()
        };
        let desc = q(&format!(
            "hyprdesk : raccourci de {} — {quoi}",
            nom_montré(&l.app)
        ));
        let combo = q(&l.combo);
        lua += &format!(
            "{indent}keep(hl.bind({combo}, hl.dsp.event({}), {{ submap_universal = true, description = {desc} }}))\n",
            q(&charge(Geste::Appui, &l.app, &l.id))
        );
        lua += &format!(
            "{indent}keep(hl.bind({combo}, hl.dsp.event({}), {{ release = true, submap_universal = true, description = {desc} }}))\n",
            q(&charge(Geste::Relâche, &l.app, &l.id))
        );
    }
    lua
}

/// L'événement qui demande au socle de reposer les liaisons et de relire le
/// fichier (`custom>>hyprdesk-gs-reposer`) : émis par le démon après avoir
/// posé ses raccourcis, et par Réglages après un changement.
pub const REPOSER: &str = "hyprdesk-gs-reposer";

/// Le dispatcher qui émet [`REPOSER`] (`hyprpanel_core::ipc::dispatch`).
pub fn reposer_lua() -> String {
    format!("hl.dsp.event(\"{REPOSER}\")")
}

/// La ligne de la socket2 demande-t-elle de reposer les liaisons ? Oui pour
/// [`REPOSER`], et après un rechargement de la configuration de Hyprland
/// (`configreloaded`), qui efface toutes les liaisons posées par Lua.
pub fn demande_de_reposer(ligne: &str) -> bool {
    let l = ligne.trim_end();
    l == format!("custom>>{REPOSER}") || l.starts_with("configreloaded>>")
}

/// Le bloc Lua qui remplace toutes les liaisons d'applications posées par
/// le socle (table `__hyprdesk_gs`, à part de celle du démon) : les
/// anciennes retirées, les nouvelles posées. Vide : tout est retiré.
pub fn lua_pose(liaisons: &[&Liaison]) -> String {
    let mut lua = String::from(
        "if __hyprdesk_gs then for _, b in ipairs(__hyprdesk_gs) do pcall(function() b:remove() end) end end\n\
         __hyprdesk_gs = {}\n\
         local function keep(b) table.insert(__hyprdesk_gs, b) end\n",
    );
    lua += &lua_liaisons(liaisons, "");
    lua
}

/// Ce que le socle pose : les liaisons des sessions vivantes, sauf celles
/// dont la combinaison est déjà tenue par hyprdesk ou Hyprland (jamais
/// déliés), ou par une liaison posée avant elle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pose<'a> {
    pub posées: Vec<&'a Liaison>,
    pub écartées: Vec<(&'a Liaison, Pris)>,
}

pub fn pose<'a>(
    retenues: &'a Retenues,
    sessions: &[Session],
    hyprdesk: &[crate::keymap::Action],
    hyprland: &[crate::keymap::Foreign],
) -> Pose<'a> {
    let occupés = occupés(hyprdesk, hyprland, &Retenues::default(), None);
    let mut p = Pose {
        posées: Vec::new(),
        écartées: Vec::new(),
    };
    for l in à_poser(retenues, sessions) {
        if let Some(pris) = conflits(&l.combo, &occupés).first() {
            p.écartées.push((l, (*pris).clone()));
            continue;
        }
        let déjà = p.posées.iter().find(|x| {
            matches!((crate::keymap::norm(&x.combo), crate::keymap::norm(&l.combo)),
                (Some(a), Some(b)) if crate::binds_file::same_combo(&a, &b))
        });
        match déjà {
            Some(x) => p.écartées.push((
                l,
                Pris::Application {
                    app: x.app.clone(),
                    id: x.id.clone(),
                    description: x.description.clone(),
                },
            )),
            None => p.posées.push(l),
        }
    }
    p
}

/// Les liaisons d'une session, dans l'ordre où elle les a liées (sans
/// touche pour celles que le fichier ne tient plus).
pub fn de_la_session(retenues: &Retenues, s: &Session) -> Vec<Liaison> {
    s.liés
        .iter()
        .map(|id| {
            retenues.trouve(&s.app, id).cloned().unwrap_or(Liaison {
                app: s.app.clone(),
                id: id.clone(),
                description: String::new(),
                combo: String::new(),
                quand: 0,
            })
        })
        .collect()
}

/// Les sessions dont une liaison a changé de touche ou de description entre
/// `avant` et `après` (Réglages → Clavier) : à prévenir par
/// `ShortcutsChanged`, avec leur nouvelle liste.
pub fn changées<'a>(
    avant: &Retenues,
    après: &Retenues,
    sessions: &'a [Session],
) -> Vec<(&'a Session, Vec<Liaison>)> {
    let clé = |l: &Liaison| (l.combo.clone(), l.description.clone());
    sessions
        .iter()
        .filter_map(|s| {
            let a = de_la_session(avant, s);
            let b = de_la_session(après, s);
            let diff = a.iter().zip(&b).any(|(x, y)| clé(x) != clé(y));
            diff.then_some((s, b))
        })
        .collect()
}

/// Une ligne de Réglages → Clavier et souris → Clavier : une liaison
/// retenue et ce qui gêne sa touche (rien : libre, ou sans touche).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LigneRéglages {
    pub liaison: Liaison,
    pub conflit: Option<Pris>,
}

/// Les applications et leurs raccourcis retenus, dans l'ordre du fichier.
pub fn réglages(
    retenues: &Retenues,
    hyprdesk: &[crate::keymap::Action],
    hyprland: &[crate::keymap::Foreign],
) -> Vec<(String, Vec<LigneRéglages>)> {
    let mut v: Vec<(String, Vec<LigneRéglages>)> = Vec::new();
    for l in &retenues.liaisons {
        let o = occupés(hyprdesk, hyprland, retenues, Some((&l.app, &l.id)));
        let conflit = conflits(&l.combo, &o).first().map(|p| (*p).clone());
        let ligne = LigneRéglages {
            liaison: l.clone(),
            conflit,
        };
        match v.iter_mut().find(|(a, _)| *a == l.app) {
            Some((_, lignes)) => lignes.push(ligne),
            None => v.push((l.app.clone(), vec![ligne])),
        }
    }
    v
}

/// Ce que Réglages fait d'une liaison retenue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Réglage {
    /// Une autre touche (capturée).
    Touche(String),
    /// Retirée : retenue sans touche.
    SansTouche,
    /// Oubliée : l'application la redemandera (dialogue).
    Oublier,
}

/// Applique un réglage : jamais une touche déjà prise (le conflit est
/// rendu) ; `Ok(vrai)` si le fichier a changé.
pub fn régler(
    retenues: &mut Retenues,
    app: &str,
    id: &str,
    r: &Réglage,
    hyprdesk: &[crate::keymap::Action],
    hyprland: &[crate::keymap::Foreign],
    quand: u64,
) -> Result<bool, Pris> {
    match r {
        Réglage::Touche(c) => {
            let o = occupés(hyprdesk, hyprland, retenues, Some((app, id)));
            if let Some(p) = conflits(c, &o).first() {
                return Err((*p).clone());
            }
            Ok(retenues.changer(app, id, c, quand))
        }
        Réglage::SansTouche => Ok(retenues.changer(app, id, "", quand)),
        Réglage::Oublier => Ok(retenues.oublier(app, id)),
    }
}

/// Une session GlobalShortcuts vivante, côté socle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub handle: String,
    /// Identité de l'application ([`identité`]).
    pub app: String,
    /// Identifiants liés par cette session (`BindShortcuts`).
    pub liés: Vec<String>,
}

/// Les sessions à qui un événement (`app`, `id`) revient.
pub fn visées<'a>(sessions: &'a [Session], app: &str, id: &str) -> Vec<&'a str> {
    sessions
        .iter()
        .filter(|s| s.app == app && s.liés.iter().any(|x| x == id))
        .map(|s| s.handle.as_str())
        .collect()
}

/// Les applications qui ont une session vivante : leurs liaisons sont posées.
pub fn à_poser<'a>(retenues: &'a Retenues, sessions: &[Session]) -> Vec<&'a Liaison> {
    retenues
        .liaisons
        .iter()
        .filter(|l| l.liée())
        .filter(|l| {
            sessions
                .iter()
                .any(|s| s.app == l.app && s.liés.contains(&l.id))
        })
        .collect()
}

/// `shortcuts` (`a(sa{sv})`) des résultats de `BindShortcuts` et
/// `ListShortcuts`, et du signal `ShortcutsChanged`.
pub fn liste_spec(liaisons: &[Liaison]) -> Vec<(String, HashMap<String, OwnedValue>)> {
    liaisons
        .iter()
        .map(|l| {
            let mut o = HashMap::new();
            for (k, v) in [
                ("description", l.description.clone()),
                ("trigger_description", description_de_touche(&l.combo)),
            ] {
                if let Ok(v) = OwnedValue::try_from(Value::from(v)) {
                    o.insert(k.to_string(), v);
                }
            }
            (l.id.clone(), o)
        })
        .collect()
}

/// Résultats de `BindShortcuts` et `ListShortcuts` : `{shortcuts: a(sa{sv})}`.
pub fn résultats(liaisons: &[Liaison]) -> HashMap<String, OwnedValue> {
    let mut r = HashMap::new();
    if let Ok(v) = OwnedValue::try_from(Value::from(liste_spec(liaisons))) {
        r.insert("shortcuts".to_string(), v);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(v: &[(&str, &str)]) -> HashMap<String, OwnedValue> {
        v.iter()
            .map(|(k, s)| {
                (
                    k.to_string(),
                    OwnedValue::try_from(Value::from(s.to_string())).unwrap(),
                )
            })
            .collect()
    }

    fn liaison(app: &str, id: &str, combo: &str) -> Liaison {
        Liaison {
            app: app.into(),
            id: id.into(),
            description: format!("{id} de {app}"),
            combo: combo.into(),
            quand: 1,
        }
    }

    #[test]
    fn raccourcis_demandés_lus() {
        let v = demandés(&[
            (
                "lecture".into(),
                opts(&[
                    ("description", "Lecture/pause"),
                    ("preferred_trigger", "CTRL+ALT+p"),
                ]),
            ),
            ("lecture".into(), opts(&[("description", "doublon")])),
            ("".into(), opts(&[("description", "sans identifiant")])),
            ("micro".into(), opts(&[("preferred_trigger", " ")])),
        ]);
        assert_eq!(
            v,
            vec![
                Demandé {
                    id: "lecture".into(),
                    description: "Lecture/pause".into(),
                    préférence: Some("CTRL+ALT+p".into()),
                },
                Demandé {
                    id: "micro".into(),
                    description: String::new(),
                    préférence: None,
                },
            ]
        );
    }

    #[test]
    fn préférence_traduite_pour_hyprland() {
        assert_eq!(
            combo_de_préférence("CTRL+ALT+a").as_deref(),
            Some("CTRL + ALT + A")
        );
        assert_eq!(
            combo_de_préférence("LOGO+Return").as_deref(),
            Some("SUPER + Return")
        );
        // Ordre de la HIG, quel que soit l'ordre de l'application.
        assert_eq!(
            combo_de_préférence("LOGO+SHIFT+CTRL+ALT+F9").as_deref(),
            Some("CTRL + ALT + SHIFT + SUPER + F9")
        );
        assert_eq!(
            combo_de_préférence("ctrl+shift+space").as_deref(),
            Some("CTRL + SHIFT + space")
        );
        assert_eq!(
            combo_de_préférence("NUM+KP_1").as_deref(),
            Some("MOD2 + KP_1")
        );
        assert_eq!(combo_de_préférence("F12").as_deref(), Some("F12"));
        // Sans touche, modificateur inconnu.
        assert_eq!(combo_de_préférence("CTRL+ALT"), None);
        assert_eq!(combo_de_préférence("HYPER+a"), None);
        assert_eq!(combo_de_préférence(""), None);
    }

    #[test]
    fn touche_décrite() {
        assert_eq!(description_de_touche(""), "");
        assert!(description_de_touche("SUPER + F9").contains("F9"));
    }

    #[test]
    fn identité_d_application() {
        assert_eq!(
            identité("org.obsproject.Studio", Some("obs")),
            "org.obsproject.Studio"
        );
        assert_eq!(identité("", Some("brave")), "programme:brave");
        assert_eq!(identité(" ", None), "programme:?");
        assert_eq!(nom_montré("programme:brave"), "brave");
        assert_eq!(nom_montré("org.obsproject.Studio"), "org.obsproject.Studio");
    }

    #[test]
    fn expéditeur_lu_dans_la_session() {
        assert_eq!(
            expéditeur_de_session("/org/freedesktop/portal/desktop/session/1_42/obs1").as_deref(),
            Some(":1.42")
        );
        assert_eq!(
            expéditeur_de_session("/org/freedesktop/portal/desktop/request/1_42/x"),
            None
        );
        assert_eq!(
            expéditeur_de_session("/org/freedesktop/portal/desktop/session/1_42"),
            None
        );
        assert_eq!(
            expéditeur_de_session("/org/freedesktop/portal/desktop/session/1_42/a/b"),
            None
        );
    }

    #[test]
    fn fichier_lu_écrit_et_fusionné() {
        let mut r = Retenues::default();
        r.retenir(liaison("org.a", "lecture", "SUPER + F9"));
        r.retenir(liaison("org.a", "micro", ""));
        r.retenir(liaison("programme:brave", "lecture", "SUPER + F10"));
        // Relu à l'identique.
        assert_eq!(Retenues::lire(&r.texte()), r);
        // Illisible : vide.
        assert_eq!(Retenues::lire("pas du json"), Retenues::default());
        // Remplacer ne double pas.
        r.retenir(liaison("org.a", "lecture", "SUPER + F8"));
        assert_eq!(r.de("org.a").count(), 2);
        assert_eq!(r.trouve("org.a", "lecture").unwrap().combo, "SUPER + F8");
        // Une demande : connus (même refusés) rendus, nouveaux au dialogue.
        let d = |id: &str, desc: &str| Demandé {
            id: id.into(),
            description: desc.into(),
            préférence: None,
        };
        let f = r.fusion(
            "org.a",
            &[
                d("lecture", "Lecture (v2)"),
                d("micro", ""),
                d("suivant", ""),
            ],
        );
        assert_eq!(f.connus.len(), 2);
        assert_eq!(f.connus[0].description, "Lecture (v2)");
        assert_eq!(f.connus[1].description, "micro de org.a");
        assert_eq!(f.nouveaux, vec![d("suivant", "")]);
        // L'autre application ne voit pas ces liaisons.
        assert_eq!(
            r.fusion("programme:obs", &[d("lecture", "")])
                .nouveaux
                .len(),
            1
        );
        // Description, touche, oubli.
        assert!(r.décrire("org.a", "lecture", "Lecture (v2)"));
        assert!(!r.décrire("org.a", "lecture", "Lecture (v2)"));
        assert!(r.changer("org.a", "micro", "SUPER + M", 5));
        assert!(!r.changer("org.a", "micro", "SUPER + M", 6));
        assert_eq!(r.trouve("org.a", "micro").unwrap().quand, 5);
        assert!(r.oublier("org.a", "micro"));
        assert!(!r.oublier("org.a", "micro"));
    }

    #[test]
    fn fichier_enregistré_d_un_coup() {
        let d = std::env::temp_dir().join(format!("hyprdesk-gs-{}", std::process::id()));
        let f = chemin(&d);
        let mut r = Retenues::default();
        r.retenir(liaison("org.a", "lecture", "SUPER + F9"));
        r.enregistrer(&f).unwrap();
        assert_eq!(Retenues::charger(&f), r);
        assert!(!f.with_extension("json.tmp").exists());
        assert_eq!(
            Retenues::charger(&d.join("absent.json")),
            Retenues::default()
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    fn occupés_d_essai(r: &Retenues, sauf: Option<(&str, &str)>) -> Vec<Occupé> {
        let hyprdesk = vec![crate::keymap::Action {
            id: "expose",
            key: "keys.expose",
            label: crate::keymap::EXPOSE_LABEL,
            combo: "CTRL + Down".into(),
            scope: crate::keymap::Scope::Everywhere,
        }];
        let hyprland = vec![crate::keymap::Foreign {
            combo: (64, "return".into()),
            universal: false,
            what: "exec_cmd".into(),
        }];
        occupés(&hyprdesk, &hyprland, r, sauf)
    }

    #[test]
    fn conflits_dits() {
        let mut r = Retenues::default();
        r.retenir(liaison("org.a", "lecture", "SUPER + F9"));
        r.retenir(liaison("org.a", "micro", ""));
        let o = occupés_d_essai(&r, None);
        assert_eq!(
            conflits("ctrl + down", &o),
            vec![&Pris::Hyprdesk(crate::keymap::EXPOSE_LABEL.into())]
        );
        assert_eq!(
            conflits("SUPER + Return", &o),
            vec![&Pris::Hyprland("exec_cmd".into())]
        );
        assert!(matches!(
            conflits("SUPER + F9", &o)[..],
            [Pris::Application { .. }]
        ));
        assert!(conflits("SUPER + F11", &o).is_empty());
        assert!(conflits("", &o).is_empty());
        // La liaison que l'on règle ne se gêne pas elle-même ; sans touche,
        // elle n'occupe rien.
        let o = occupés_d_essai(&r, Some(("org.a", "lecture")));
        assert!(conflits("SUPER + F9", &o).is_empty());
    }

    #[test]
    fn touche_proposée() {
        let mut r = Retenues::default();
        r.retenir(liaison("org.b", "x", "SUPER + CTRL + F9"));
        let o = occupés_d_essai(&r, None);
        let d = |p: Option<&str>| Demandé {
            id: "lecture".into(),
            description: String::new(),
            préférence: p.map(String::from),
        };
        // Libre : la préférence.
        assert_eq!(
            proposer(&d(Some("LOGO+F10")), &o, &[]).as_deref(),
            Some("SUPER + F10")
        );
        // Prise par Hyprland : la touche avec un modificateur voisin libre.
        assert_eq!(
            proposer(&d(Some("LOGO+Return")), &o, &[]).as_deref(),
            Some("SUPER + CTRL + Return")
        );
        // La première voisine prise par une autre application : la suivante.
        assert_eq!(
            proposer(&d(Some("LOGO+F9")), &o, &["SUPER + F9".into()]).as_deref(),
            Some("SUPER + ALT + F9")
        );
        // Déjà proposée dans ce dialogue.
        assert_eq!(
            proposer(&d(Some("LOGO+F10")), &o, &["SUPER + F10".into()]).as_deref(),
            Some("SUPER + CTRL + F10")
        );
        // Sans préférence, ou illisible : rien.
        assert_eq!(proposer(&d(None), &o, &[]), None);
        assert_eq!(proposer(&d(Some("CTRL+")), &o, &[]), None);
    }

    #[test]
    fn conflits_dits_en_clair() {
        assert!(
            texte_conflit(&Pris::Hyprdesk(crate::keymap::EXPOSE_LABEL.into())).contains("hyprdesk")
        );
        assert!(texte_conflit(&Pris::Hyprland("exec_cmd".into())).contains("exec_cmd"));
        let p = |description: &str| Pris::Application {
            app: "programme:brave".into(),
            id: "lecture".into(),
            description: description.into(),
        };
        let t = texte_conflit(&p("Lecture/pause"));
        assert!(t.contains("brave") && !t.contains("programme:") && t.contains("Lecture/pause"));
        // Sans description : l'identifiant.
        assert!(texte_conflit(&p("")).contains("lecture"));
    }

    /// Étape 3 : les lignes du dialogue, leurs conflits, « Lier » permis ou
    /// non, ce que le choix fait retenir.
    #[test]
    fn dialogue_de_liaison() {
        let r = Retenues::default();
        let o = occupés_d_essai(&r, None);
        let d = |id: &str, p: Option<&str>| Demandé {
            id: id.into(),
            description: format!("Faire {id}"),
            préférence: p.map(String::from),
        };
        let nouveaux = vec![
            d("lecture", Some("LOGO+F10")),
            // Même préférence : la voisine libre, pas deux fois la même.
            d("suivant", Some("LOGO+F10")),
            // Prise par hyprdesk (Exposé) : la voisine.
            d("expo", Some("CTRL+Down")),
            d("micro", None),
        ];
        let mut lignes = lignes_proposées(&nouveaux, &o);
        let combos: Vec<&str> = lignes.iter().map(|l| l.combo.as_str()).collect();
        assert_eq!(
            combos,
            vec![
                "SUPER + F10",
                "SUPER + CTRL + F10",
                "SUPER + CTRL + Down",
                ""
            ]
        );
        assert_eq!(lignes[2].préférée.as_deref(), Some("CTRL + Down"));
        assert_eq!(lignes[3].préférée, None);
        assert!(liable(&lignes, "org.a", &o));
        // Une touche saisie prise par Hyprland, puis par une autre ligne.
        lignes[3].combo = "SUPER + Return".into();
        assert_eq!(
            conflits_de_ligne(&lignes, 3, "org.a", &o),
            vec![Pris::Hyprland("exec_cmd".into())]
        );
        assert!(!liable(&lignes, "org.a", &o));
        lignes[3].combo = "super + f10".into();
        assert!(matches!(
            &conflits_de_ligne(&lignes, 3, "org.a", &o)[..],
            [Pris::Application { id, .. }] if id == "lecture"
        ));
        assert!(matches!(
            &conflits_de_ligne(&lignes, 0, "org.a", &o)[..],
            [Pris::Application { id, .. }] if id == "micro"
        ));
        assert!(!liable(&lignes, "org.a", &o));
        // Sans touche : aucun conflit.
        lignes[3].combo.clear();
        assert!(conflits_de_ligne(&lignes, 3, "org.a", &o).is_empty());
        assert!(conflits_de_ligne(&lignes, 9, "org.a", &o).is_empty());
        assert!(liable(&lignes, "org.a", &o));
        // « Lier » : chacun sa touche ; « Ne pas lier » : tous sans touche.
        let v = à_retenir("org.a", &nouveaux, &Choix::Lier(lignes.clone()), 7);
        assert_eq!(v.len(), 4);
        assert_eq!(v[0].combo, "SUPER + F10");
        assert_eq!(v[0].description, "Faire lecture");
        assert_eq!(v[3].combo, "");
        assert!(v.iter().all(|l| l.app == "org.a" && l.quand == 7));
        let v = à_retenir("org.a", &nouveaux, &Choix::NePasLier, 7);
        assert!(v.iter().all(|l| !l.liée()));
        assert_eq!(v.len(), 4);
    }

    #[test]
    fn submap_rendue_après_la_saisie() {
        assert_eq!(submap_de_retour(""), None);
        assert_eq!(submap_de_retour("default\n"), None);
        assert_eq!(submap_de_retour(crate::hypr::CAPTURE_SUBMAP), None);
        assert_eq!(
            submap_de_retour(crate::hypr::SUBMAP).as_deref(),
            Some(crate::hypr::SUBMAP)
        );
        // Taille : au moins une ligne, la liste défile au-delà de six.
        assert_eq!(taille_du_dialogue(0), taille_du_dialogue(1));
        assert_eq!(taille_du_dialogue(9), taille_du_dialogue(6));
        assert!(taille_du_dialogue(3).1 > taille_du_dialogue(1).1);
    }

    #[test]
    fn événement_aller_retour() {
        let c = charge(Geste::Appui, "programme:brave", "lecture/pause");
        assert_eq!(c, "hyprdesk-gs:p:programme%3Abrave:lecture%2Fpause");
        assert_eq!(
            lire_événement(&format!("custom>>{c}\n")),
            Some((
                Geste::Appui,
                "programme:brave".into(),
                "lecture/pause".into()
            ))
        );
        let c = charge(Geste::Relâche, "org.é", "a:b");
        assert_eq!(
            lire_événement(&format!("custom>>{c}")),
            Some((Geste::Relâche, "org.é".into(), "a:b".into()))
        );
        // Ce qui n'est pas à hyprdesk, ou mal formé.
        assert_eq!(lire_événement("custom>>autre:p:a:b"), None);
        assert_eq!(lire_événement("workspace>>2"), None);
        assert_eq!(lire_événement("custom>>hyprdesk-gs:x:a:b"), None);
        assert_eq!(lire_événement("custom>>hyprdesk-gs:p:a"), None);
        assert_eq!(lire_événement("custom>>hyprdesk-gs:p:a:b:c"), None);
        assert_eq!(lire_événement("custom>>hyprdesk-gs:p:a:%Z1"), None);
        assert_eq!(lire_événement("custom>>hyprdesk-gs:p::b"), None);
    }

    #[test]
    fn lignes_de_pose() {
        let l = liaison("programme:brave", "lecture", "SUPER + F9");
        let sans = liaison("org.a", "micro", "");
        let faux = liaison("org.a", "faux", "SUPER + ");
        let lua = lua_liaisons(&[&l, &sans, &faux], "  ");
        let lignes: Vec<&str> = lua.lines().collect();
        assert_eq!(lignes.len(), 2, "{lua}");
        assert_eq!(
            lignes[0],
            "  keep(hl.bind(\"SUPER + F9\", hl.dsp.event(\"hyprdesk-gs:p:programme%3Abrave:lecture\"), { submap_universal = true, description = \"hyprdesk : raccourci de brave — lecture de programme:brave\" }))"
        );
        assert!(lignes[1].contains("hyprdesk-gs:r:programme%3Abrave:lecture"));
        assert!(lignes[1].contains("release = true"));
        // Une description qui ferme la chaîne Lua reste dedans.
        let mut q = l.clone();
        q.description = "a\" .. os.exit() .. \"".into();
        assert!(lua_liaisons(&[&q], "").contains("a\\\" .. os.exit() .. \\\""));
    }

    #[test]
    fn sessions_visées_et_liaisons_posées() {
        let s = vec![
            Session {
                handle: "/s/1".into(),
                app: "org.a".into(),
                liés: vec!["lecture".into()],
            },
            Session {
                handle: "/s/2".into(),
                app: "org.a".into(),
                liés: vec!["lecture".into(), "micro".into()],
            },
            Session {
                handle: "/s/3".into(),
                app: "programme:brave".into(),
                liés: vec!["lecture".into()],
            },
        ];
        assert_eq!(visées(&s, "org.a", "lecture"), vec!["/s/1", "/s/2"]);
        assert_eq!(visées(&s, "org.a", "micro"), vec!["/s/2"]);
        assert!(visées(&s, "org.b", "lecture").is_empty());
        let mut r = Retenues::default();
        r.retenir(liaison("org.a", "lecture", "SUPER + F9"));
        r.retenir(liaison("org.a", "micro", ""));
        r.retenir(liaison("org.c", "x", "SUPER + F7"));
        let p: Vec<&str> = à_poser(&r, &s).iter().map(|l| l.id.as_str()).collect();
        // Sans touche ou sans session vivante : rien posé.
        assert_eq!(p, vec!["lecture"]);
    }

    fn touches_d_essai() -> (Vec<crate::keymap::Action>, Vec<crate::keymap::Foreign>) {
        (
            vec![crate::keymap::Action {
                id: "expose",
                key: "keys.expose",
                label: crate::keymap::EXPOSE_LABEL,
                combo: "CTRL + Down".into(),
                scope: crate::keymap::Scope::Everywhere,
            }],
            vec![crate::keymap::Foreign {
                combo: (64, "return".into()),
                universal: false,
                what: "exec_cmd".into(),
            }],
        )
    }

    /// Étape 4 : ce que le socle pose dans Hyprland — sessions vivantes
    /// seulement, jamais sur une combinaison de hyprdesk ou de Hyprland, ni
    /// deux fois la même ; le bloc Lua remplace l'ancien.
    #[test]
    fn pose_dans_hyprland() {
        let s = vec![
            Session {
                handle: "/s/1".into(),
                app: "org.a".into(),
                liés: vec!["lecture".into(), "expo".into(), "ret".into()],
            },
            Session {
                handle: "/s/2".into(),
                app: "org.b".into(),
                liés: vec!["x".into()],
            },
        ];
        let mut r = Retenues::default();
        r.retenir(liaison("org.a", "lecture", "SUPER + F9"));
        r.retenir(liaison("org.a", "expo", "CTRL + Down"));
        r.retenir(liaison("org.a", "ret", "SUPER + Return"));
        r.retenir(liaison("org.b", "x", "super + f9"));
        r.retenir(liaison("org.c", "y", "SUPER + F7"));
        let (hd, hl) = touches_d_essai();
        let p = pose(&r, &s, &hd, &hl);
        let ids: Vec<&str> = p.posées.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, vec!["lecture"]);
        let écartées: Vec<(&str, &Pris)> =
            p.écartées.iter().map(|(l, p)| (l.id.as_str(), p)).collect();
        assert_eq!(écartées.len(), 3);
        assert!(matches!(écartées[0], ("expo", Pris::Hyprdesk(_))));
        assert!(matches!(écartées[1], ("ret", Pris::Hyprland(_))));
        assert!(matches!(écartées[2], ("x", Pris::Application { id, .. }) if id == "lecture"));
        // Le bloc : l'ancien retiré d'abord, puis deux liaisons par raccourci.
        let lua = lua_pose(&p.posées);
        assert!(lua.find("b:remove()") < lua.find("__hyprdesk_gs = {}"));
        assert_eq!(lua.matches("keep(hl.bind(").count(), 2);
        assert_eq!(lua.matches("submap_universal = true").count(), 2);
        // Rien à poser : tout retiré.
        assert_eq!(lua_pose(&[]).matches("hl.bind(").count(), 0);
        assert!(lua_pose(&[]).contains("b:remove()"));
    }

    #[test]
    fn reposer_à_la_demande() {
        assert!(demande_de_reposer(&format!("custom>>{REPOSER}\n")));
        assert!(demande_de_reposer("configreloaded>>"));
        assert!(!demande_de_reposer("custom>>hyprdesk-gs:p:a:b"));
        assert!(!demande_de_reposer("workspace>>2"));
        assert_eq!(reposer_lua(), "hl.dsp.event(\"hyprdesk-gs-reposer\")");
    }

    /// `ShortcutsChanged` : seules les sessions dont une liaison a changé,
    /// avec leur nouvelle liste dans leur ordre.
    #[test]
    fn sessions_à_prévenir() {
        let s = vec![
            Session {
                handle: "/s/1".into(),
                app: "org.a".into(),
                liés: vec!["micro".into(), "lecture".into()],
            },
            Session {
                handle: "/s/2".into(),
                app: "org.b".into(),
                liés: vec!["x".into()],
            },
        ];
        let mut avant = Retenues::default();
        avant.retenir(liaison("org.a", "lecture", "SUPER + F9"));
        avant.retenir(liaison("org.a", "micro", ""));
        avant.retenir(liaison("org.b", "x", "SUPER + F7"));
        assert!(changées(&avant, &avant, &s).is_empty());
        let mut après = avant.clone();
        après.changer("org.a", "lecture", "SUPER + F8", 2);
        let c = changées(&avant, &après, &s);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0.handle, "/s/1");
        let ids: Vec<&str> = c[0].1.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, vec!["micro", "lecture"]);
        assert_eq!(c[0].1[1].combo, "SUPER + F8");
        // Oubliée : rendue sans touche.
        après.oublier("org.b", "x");
        let c = changées(&avant, &après, &s);
        assert_eq!(c.len(), 2);
        assert!(!c[1].1[0].liée());
        assert_eq!(de_la_session(&après, &s[1])[0].combo, "");
    }

    /// Réglages → Clavier : les applications et leurs raccourcis, le conflit
    /// de chacun ; une touche prise refusée, retirer, oublier.
    #[test]
    fn réglages_des_raccourcis() {
        let mut r = Retenues::default();
        r.retenir(liaison("org.a", "lecture", "SUPER + F9"));
        r.retenir(liaison("programme:brave", "x", "SUPER + Return"));
        r.retenir(liaison("org.a", "micro", ""));
        let (hd, hl) = touches_d_essai();
        let v = réglages(&r, &hd, &hl);
        let apps: Vec<&str> = v.iter().map(|(a, _)| a.as_str()).collect();
        assert_eq!(apps, vec!["org.a", "programme:brave"]);
        assert_eq!(v[0].1.len(), 2);
        assert_eq!(v[0].1[0].conflit, None);
        assert_eq!(v[1].1[0].conflit, Some(Pris::Hyprland("exec_cmd".into())));
        // Une touche de hyprdesk, ou d'une autre application : refusée.
        assert!(matches!(
            régler(
                &mut r,
                "org.a",
                "micro",
                &Réglage::Touche("CTRL + Down".into()),
                &hd,
                &hl,
                3
            ),
            Err(Pris::Hyprdesk(_))
        ));
        assert!(matches!(
            régler(
                &mut r,
                "org.a",
                "micro",
                &Réglage::Touche("SUPER + F9".into()),
                &hd,
                &hl,
                3
            ),
            Err(Pris::Application { .. })
        ));
        // La sienne, ou une libre : posée.
        assert_eq!(
            régler(
                &mut r,
                "org.a",
                "lecture",
                &Réglage::Touche("SUPER + F9".into()),
                &hd,
                &hl,
                3
            ),
            Ok(false)
        );
        assert_eq!(
            régler(
                &mut r,
                "org.a",
                "micro",
                &Réglage::Touche("SUPER + M".into()),
                &hd,
                &hl,
                3
            ),
            Ok(true)
        );
        assert_eq!(r.trouve("org.a", "micro").unwrap().combo, "SUPER + M");
        assert_eq!(
            régler(&mut r, "org.a", "micro", &Réglage::SansTouche, &hd, &hl, 4),
            Ok(true)
        );
        assert!(!r.trouve("org.a", "micro").unwrap().liée());
        assert_eq!(
            régler(&mut r, "org.a", "micro", &Réglage::Oublier, &hd, &hl, 5),
            Ok(true)
        );
        assert!(r.trouve("org.a", "micro").is_none());
    }

    #[test]
    fn résultats_au_format_de_la_spec() {
        let r = résultats(&[
            liaison("org.a", "lecture", "SUPER + F9"),
            liaison("org.a", "micro", ""),
        ]);
        let v = r.get("shortcuts").unwrap();
        assert_eq!(v.value_signature().to_string(), "a(sa{sv})");
        let l = liste_spec(&[liaison("org.a", "micro", "")]);
        assert_eq!(l[0].0, "micro");
        assert_eq!(&*l[0].1["trigger_description"], &Value::from(String::new()));
    }
}
