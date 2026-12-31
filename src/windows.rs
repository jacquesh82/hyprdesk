//! Acteur séquentiel : aucun IPC de déplacement ne bloque le rendu graphique.
//!
//! Plein bureau (MLG-55) : les fenêtres du workspace passent en flottant,
//! organisées sur l'écran ou à la place qu'elles avaient la dernière fois
//! sur ce workspace ; en quittant le mode, leurs positions sont mémorisées et
//! elles reprennent leur configuration d'origine.
//!
//! Une fenêtre que l'utilisateur a déplacée ou redimensionnée (elle n'est
//! plus là où hyprdesk l'a posée) n'est plus jamais réorganisée : sa place
//! devient une préférence, par workspace et par application, gardée d'une
//! session à l'autre (`~/.local/state/hyprdesk/window-places.json`) ;
//! Réglages → Bureau permet de les oublier.
use std::collections::{HashMap, HashSet};

use crate::hypr;
use crate::window_snap::{self, Key, Step, Zone};
use tokio::sync::oneshot;

enum Request {
    Restore(Option<String>, oneshot::Sender<Result<(), String>>),
    /// Rend une seule fenêtre (par adresse), les autres restent de côté.
    RestoreOne(String, oneshot::Sender<Result<(), String>>),
    Submap(bool, oneshot::Sender<Result<(), String>>),
    /// Plein bureau : ces fenêtres passent en flottant (taille, centrées) ;
    /// `launched` : ouvertes depuis le bureau (déjà flottantes à leur lancement).
    Float(
        Vec<String>,
        (u32, u32),
        bool,
        oneshot::Sender<Result<(), String>>,
    ),
    /// Plein bureau sur un workspace : ses fenêtres passent en flottant,
    /// à la place mémorisée pour ce workspace, sinon organisées dans la zone
    /// utile de l'écran ; `Some(chemin réglé)` : barres de titre à loger.
    Arrange(
        String,
        hypr::Rect,
        Option<String>,
        oneshot::Sender<Result<(), String>>,
    ),
    /// Ancre la fenêtre active (`hyprdesk window snap`).
    Snap(Snap, oneshot::Sender<Result<(), String>>),
    /// Fenêtre saisie par sa barre de titre, à ce point : ancrée, elle
    /// reprend sa taille d'avant sous le pointeur.
    Grab(String, (i32, i32), oneshot::Sender<Result<(), String>>),
    /// Fenêtre relâchée : ancrée là où elle l'a été.
    Drop(Dropped, oneshot::Sender<Result<(), String>>),
    /// Sortie du plein bureau : positions mémorisées par workspace, puis les
    /// fenêtres qu'il a fait flotter reprennent leur configuration d'origine ;
    /// `Some(workspaces)` : seulement celles de ces workspaces (un écran).
    Release(Option<Vec<String>>, oneshot::Sender<Result<(), String>>),
    /// Bureau affiché ou arrêt : elles reviennent.
    Unpark(oneshot::Sender<Result<(), String>>),
    /// Oublie les places choisies par l'utilisateur (Réglages → Bureau).
    Forget(oneshot::Sender<Result<(), String>>),
}

/// Ancrage demandé, avec ce que l'interface sait du bureau.
#[derive(Debug, Clone)]
pub struct Snap {
    pub key: Key,
    /// Workspaces affichés en plein bureau et leur zone utile : ailleurs, la
    /// touche passe à la fenêtre voisine.
    pub desks: Vec<(String, hypr::Rect)>,
    /// Barres de titre voulues : chemin réglé du plugin (vide : trouvé seul).
    pub title: Option<String>,
    /// Classes sans barre de titre.
    pub bare: Vec<String>,
    /// La flèche bas finit par réduire la fenêtre (style Windows 11).
    pub minimize: bool,
    /// En mosaïque, échanger avec la voisine au lieu d'y passer (style
    /// macOS, dont les touches sont celles de l'échange).
    pub swap: bool,
}

/// Fenêtre glissée par sa barre de titre, relâchée.
#[derive(Debug, Clone)]
pub struct Dropped {
    pub address: String,
    /// Zone visée et zone utile de son écran ; `None` : simple déplacement.
    pub target: Option<(Zone, hypr::Rect)>,
    /// Comme dans [`Snap`].
    pub title: Option<String>,
    pub bare: Vec<String>,
}

/// Fenêtre en cours de glissé par sa barre de titre.
struct Grabbed {
    address: String,
    /// Sa place avant le glissé (avant l'ancrage si elle était ancrée).
    before: hypr::Rect,
    /// Taille ancrée qu'elle quitte.
    left: Option<(i32, i32)>,
}

/// Fenêtre ancrée : où, sa place d'avant, celle qu'elle a reçue.
#[derive(Debug, Clone, Copy)]
struct Snapped {
    zone: Zone,
    before: hypr::Rect,
    rect: hypr::Rect,
}

/// Fichier des places choisies par l'utilisateur en plein bureau.
pub fn places_path() -> std::path::PathBuf {
    crate::layout::state_dir().join("window-places.json")
}

/// Places choisies : « workspace|classe » → (x, y, largeur, hauteur).
pub fn load_places() -> HashMap<String, hypr::Rect> {
    std::fs::read_to_string(places_path())
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, [i32; 4]>>(&s).ok())
        .map(|m| {
            m.into_iter()
                .map(|(k, r)| (k, (r[0], r[1], r[2], r[3])))
                .collect()
        })
        .unwrap_or_default()
}

fn save_places(places: &HashMap<String, hypr::Rect>) {
    let m: HashMap<&String, [i32; 4]> = places
        .iter()
        .map(|(k, r)| (k, [r.0, r.1, r.2, r.3]))
        .collect();
    let path = places_path();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(s) = serde_json::to_string_pretty(&m) {
        let _ = std::fs::write(path, s);
    }
}

/// Nombre de places choisies mémorisées (Réglages → Bureau).
pub fn places_count() -> usize {
    load_places().len()
}

fn place_key(workspace: &str, class: &str) -> String {
    format!("{workspace}|{class}")
}

/// Deux positions qui diffèrent assez pour venir de l'utilisateur
/// (Hyprland arrondit et applique ses tailles minimales).
fn moved(a: hypr::Rect, b: hypr::Rect) -> bool {
    let d = |x: i32, y: i32| (x - y).abs() > 8;
    d(a.0, b.0) || d(a.1, b.1) || d(a.2, b.2) || d(a.3, b.3)
}

/// Une fenêtre encore à la taille reçue d'un ancrage.
fn same_size(size: (i32, i32), now: hypr::Rect) -> bool {
    !moved((0, 0, size.0, size.1), (0, 0, now.2, now.3))
}

pub struct WindowManager(std::sync::mpsc::SyncSender<Request>);

impl WindowManager {
    pub fn disabled() -> Self {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        Self(tx)
    }
    pub fn spawn() -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel(64);
        std::thread::Builder::new().name("hyprdesk-windows".into()).spawn(move || {
            let mut stash = match hypr::load_stash() {
                Ok(stash) => stash,
                Err(e) => {
                    tracing::error!("{}", crate::tr!("journal des fenêtres conservé, gestionnaire suspendu : {e}", e = e));
                    return;
                }
            };
            let mut desk = Floating::default();
            while let Ok(request) = rx.recv() {
                match request {
                    Request::Float(addresses, size, launched, reply) => {
                        let _ = reply.send(desk.float(addresses, size, launched));
                    }
                    Request::Arrange(workspace, area, title, reply) => {
                        let _ = reply.send(desk.arrange(&workspace, area, title_height(title.as_deref())));
                    }
                    Request::Snap(snap, reply) => {
                        let _ = reply.send(desk.snap(&snap));
                    }
                    Request::Grab(address, at, reply) => {
                        let _ = reply.send(desk.grab(address, at));
                    }
                    Request::Drop(drop, reply) => {
                        let _ = reply.send(desk.drop_at(&drop));
                    }
                    Request::Release(scope, reply) => {
                        let _ = reply.send(desk.release(scope.as_deref()));
                    }
                    Request::Unpark(reply) => {
                        let _ = reply.send(hypr::unpark_desk_windows());
                    }
                    Request::Forget(reply) => {
                        let _ = reply.send(desk.forget());
                    }
                    Request::Submap(active, reply) => {
                        hypr::set_submap(active.then_some(hypr::SUBMAP));
                        let _ = reply.send(Ok(()));
                    }
                    Request::RestoreOne(address, reply) => {
                        let (back, mut keep): (Vec<_>, Vec<_>) = stash.iter().cloned().partition(|s| s.address == address);
                        let pending = hypr::restore(&back);
                        let unresolved = pending.len();
                        keep.extend(pending);
                        stash = keep;
                        let result = hypr::save_stash(&stash).map_err(|e| e.to_string()).and_then(|()| {
                            if unresolved == 0 { Ok(()) } else { Err(crate::tr!("fenêtre {address} en attente de restitution", address = address)) }
                        });
                        let _ = reply.send(result);
                    }
                    Request::Restore(monitor, reply) => {
                        let (back, mut keep): (Vec<_>, Vec<_>) = stash.iter().cloned().partition(|s| monitor.as_ref().is_none_or(|m| &s.monitor == m));
                        let pending = hypr::restore(&back);
                        let unresolved = pending.len();
                        keep.extend(pending);
                        stash = keep;
                        let result = hypr::save_stash(&stash).map_err(|e| e.to_string()).and_then(|()| {
                            if unresolved == 0 { Ok(()) } else { Err(crate::tr!("{unresolved} fenêtre(s) en attente de restitution ; journal conservé", unresolved = unresolved)) }
                        });
                        let _ = reply.send(result);
                    }
                }
            }
        }).expect("thread de gestion des fenêtres");
        Self(tx)
    }

    fn enqueue(
        &self,
        request: impl FnOnce(oneshot::Sender<Result<(), String>>) -> Request,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (tx, rx) = oneshot::channel();
        if let Err(e) = self.0.try_send(request(tx)) {
            let (std::sync::mpsc::TrySendError::Full(request)
            | std::sync::mpsc::TrySendError::Disconnected(request)) = e;
            match request {
                Request::Restore(_, reply)
                | Request::RestoreOne(_, reply)
                | Request::Submap(_, reply)
                | Request::Float(_, _, _, reply)
                | Request::Arrange(_, _, _, reply)
                | Request::Snap(_, reply)
                | Request::Grab(_, _, reply)
                | Request::Drop(_, reply)
                | Request::Release(_, reply)
                | Request::Unpark(reply)
                | Request::Forget(reply) => {
                    let _ = reply.send(Err(crate::i18n::tr(
                        "gestionnaire de fenêtres occupé ou arrêté",
                    )
                    .into()));
                }
            }
        }
        rx
    }

    pub fn restore(&self, monitor: Option<&str>) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Restore(monitor.map(str::to_owned), reply))
    }

    pub fn restore_window(&self, address: &str) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::RestoreOne(address.to_owned(), reply))
    }

    pub fn float(
        &self,
        addresses: Vec<String>,
        size: (u32, u32),
        launched: bool,
    ) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Float(addresses, size, launched, reply))
    }

    pub fn arrange(
        &self,
        workspace: String,
        area: hypr::Rect,
        title: Option<String>,
    ) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Arrange(workspace, area, title, reply))
    }

    /// Ancre la fenêtre active.
    pub fn snap(&self, snap: Snap) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Snap(snap, reply))
    }

    /// Fenêtre saisie par sa barre de titre.
    pub fn grab(&self, address: String, at: (i32, i32)) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Grab(address, at, reply))
    }

    /// Fenêtre relâchée après un glissé par sa barre de titre.
    pub fn drop_at(&self, drop: Dropped) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Drop(drop, reply))
    }

    pub fn release(&self) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Release(None, reply))
    }

    /// Comme `release`, pour les fenêtres de ces workspaces seulement.
    pub fn release_workspaces(
        &self,
        workspaces: Vec<String>,
    ) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Release(Some(workspaces), reply))
    }

    pub fn unpark(&self) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(Request::Unpark)
    }

    /// Oublie les places choisies (fichier et mémoire de la session).
    pub fn forget(&self) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(Request::Forget)
    }

    pub fn submap(&self, active: bool) -> oneshot::Receiver<Result<(), String>> {
        self.enqueue(|reply| Request::Submap(active, reply))
    }
}

/// Écart entre les fenêtres organisées en plein bureau.
const GAP: i32 = 16;

/// Fenêtres du plein bureau (état de l'acteur).
#[derive(Default)]
struct Floating {
    /// Passées en flottant par le plein bureau : en mosaïque à la sortie.
    floated: HashSet<String>,
    /// Fenêtres affichées sur le bureau, et leur workspace.
    managed: HashMap<String, String>,
    /// Positions au moment de quitter le plein bureau, par workspace.
    memory: HashMap<String, HashMap<String, hypr::Rect>>,
    /// Dernière place donnée par hyprdesk à chaque fenêtre : une fenêtre
    /// ailleurs a été déplacée par l'utilisateur.
    applied: HashMap<String, hypr::Rect>,
    /// Fenêtres déplacées par l'utilisateur : plus jamais réorganisées.
    touched: HashSet<String>,
    /// Places choisies (fichier), lues au premier besoin.
    places: Option<HashMap<String, hypr::Rect>>,
    /// Fenêtres ancrées aux bords.
    snapped: HashMap<String, Snapped>,
    /// Fenêtre glissée par sa barre de titre.
    grabbed: Option<Grabbed>,
}

/// Zone où une fenêtre est encore ancrée : `None` si l'utilisateur l'a
/// déplacée depuis.
fn zone_of(snapped: Option<&Snapped>, now: hypr::Rect, maximized: bool) -> Option<Zone> {
    if maximized {
        return Some(Zone::Max);
    }
    snapped.filter(|s| !moved(s.rect, now)).map(|s| s.zone)
}

impl Floating {
    fn clients() -> Result<Vec<hypr::Geometry>, String> {
        hyprpanel_core::ipc::query_json("clients")
            .map(|v| hypr::geometries(&v))
            .map_err(|e| e.to_string())
    }

    fn float(
        &mut self,
        addresses: Vec<String>,
        size: (u32, u32),
        launched: bool,
    ) -> Result<(), String> {
        let changed = hypr::float_windows(&addresses, size)?;
        // Hyprland les centre un instant après : leur place réelle ensuite.
        std::thread::sleep(std::time::Duration::from_millis(120));
        if let Ok(list) = Self::clients() {
            for g in list.into_iter().filter(|g| addresses.contains(&g.address)) {
                self.applied.insert(g.address.clone(), g.rect);
                self.managed.insert(g.address, g.workspace);
            }
        }
        self.floated
            .extend(if launched { addresses } else { changed });
        Ok(())
    }

    /// Fenêtres qui ne sont plus là où hyprdesk les a posées : déplacées
    /// par l'utilisateur. Plus jamais réorganisées ; leur place devient une
    /// préférence (workspace, application).
    fn note_user_moves(&mut self, list: &[hypr::Geometry]) {
        let mut changed = false;
        // Maximisée ou en plein écran : ce n'est pas une place choisie.
        for g in list.iter().filter(|g| g.floating && !g.fullscreen) {
            let Some(was) = self.applied.get(&g.address) else {
                continue;
            };
            if moved(*was, g.rect) {
                self.touched.insert(g.address.clone());
                self.applied.insert(g.address.clone(), g.rect);
                self.places
                    .get_or_insert_with(load_places)
                    .insert(place_key(&g.workspace, &g.class), g.rect);
                changed = true;
            }
        }
        if changed && let Some(p) = &self.places {
            save_places(p);
        }
    }

    fn forget(&mut self) -> Result<(), String> {
        self.touched.clear();
        self.memory.clear();
        self.places = Some(HashMap::new());
        match std::fs::remove_file(places_path()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn arrange(&mut self, workspace: &str, area: hypr::Rect, title: i32) -> Result<(), String> {
        let all = Self::clients()?;
        self.note_user_moves(&all);
        let list: Vec<hypr::Geometry> = all
            .into_iter()
            .filter(|g| g.workspace == workspace)
            .collect();
        let remembered = self.memory.get(workspace).cloned().unwrap_or_default();
        let places = self.places.get_or_insert_with(load_places).clone();
        let mut errors = Vec::new();
        let mut fresh = Vec::new();
        for g in &list {
            self.managed.insert(g.address.clone(), g.workspace.clone());
            if !g.floating {
                if let Err(e) = hypr::set_floating(&g.address, true) {
                    errors.push(e);
                    continue;
                }
                self.floated.insert(g.address.clone());
            }
            // Déplacée par l'utilisateur : on n'y touche plus.
            if self.touched.contains(&g.address) {
                continue;
            }
            // Sa place choisie (workspace, application), sinon celle de la
            // dernière fois, sinon l'organisation automatique.
            let target = places
                .get(&place_key(workspace, &g.class))
                .or_else(|| remembered.get(&g.address))
                .copied();
            match target {
                Some(rect) => {
                    if let Err(e) = hypr::place(&g.address, rect) {
                        errors.push(e);
                    }
                    self.applied.insert(g.address.clone(), rect);
                }
                // Déjà flottante sans place connue : elle garde la sienne.
                None if !g.floating => fresh.push(g.address.clone()),
                None => {
                    self.applied.insert(g.address.clone(), g.rect);
                }
            }
        }
        for (a, rect) in fresh.iter().zip(hypr::arrange(fresh.len(), area, GAP)) {
            let rect = window_snap::under_title(rect, title);
            if let Err(e) = hypr::place(a, rect) {
                errors.push(e);
            }
            // Place demandée (Hyprland l'applique un instant après).
            self.applied.insert(a.clone(), rect);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join(" ; "))
        }
    }

    /// Ancre la fenêtre active, ou passe à sa voisine en mosaïque.
    fn snap(&mut self, s: &Snap) -> Result<(), String> {
        let active = hyprpanel_core::ipc::query_json("activewindow").map_err(|e| e.to_string())?;
        let address = active["address"].as_str().unwrap_or_default().to_string();
        let workspace = active["workspace"]["name"].as_str().unwrap_or_default();
        let desk = s
            .desks
            .iter()
            .find(|(ws, _)| ws == workspace)
            .map(|(_, area)| *area);
        let (Some(area), false) = (desk, address.is_empty()) else {
            return neighbour(s);
        };
        if active["floating"].as_bool() != Some(true) {
            return neighbour(s);
        }
        // En plein écran (vidéo, jeu) : on n'y touche pas.
        let full = active["fullscreen"].as_i64().unwrap_or(0);
        if full > 1 {
            return Ok(());
        }
        let maximized = full == 1;
        let n = |v: &serde_json::Value, i: usize| v[i].as_i64().unwrap_or(0) as i32;
        let now = (
            n(&active["at"], 0),
            n(&active["at"], 1),
            n(&active["size"], 0),
            n(&active["size"], 1),
        );
        let known = self.snapped.get(&address).copied();
        let from = zone_of(known.as_ref(), now, maximized);
        if from.is_none() {
            self.snapped.remove(&address);
        }
        let step = window_snap::step(from, s.key, s.minimize);
        match step {
            Step::Stay => return Ok(()),
            Step::Minimize => {
                return hypr::minimize_active().map(|_| ());
            }
            Step::To(Zone::Max) => return hypr::set_maximized(&address, true),
            Step::To(_) | Step::Restore => {}
        }
        // Maximisée : sa place d'avant revient d'abord.
        let mut own = now;
        if maximized {
            hypr::set_maximized(&address, false)?;
            own = Self::settled(&address).unwrap_or(now);
        }
        // Encore à sa place ancrée : celle d'avant reste connue.
        let before = known.filter(|k| !moved(k.rect, own)).map(|k| k.before);
        let target = match step {
            Step::To(zone) => {
                let class = active["class"].as_str().unwrap_or_default();
                let title = title_of(class, &s.bare, s.title.as_deref());
                window_snap::rect(zone, area, title, border()).map(|r| (Some(zone), r))
            }
            _ => before.map(|b| (None, b)),
        };
        let Some((zone, rect)) = target else {
            // Elle était seulement maximisée : c'est fait.
            return Ok(());
        };
        self.put(address, rect, zone.map(|z| (z, before.unwrap_or(own))))
    }

    /// Pose une fenêtre et retient sa zone, avec sa place d'avant.
    fn put(
        &mut self,
        address: String,
        rect: hypr::Rect,
        zone: Option<(Zone, hypr::Rect)>,
    ) -> Result<(), String> {
        hypr::place(&address, rect)?;
        // Sa place réelle (taille minimale de l'application) : elle n'est pas
        // prise pour un déplacement de l'utilisateur.
        let real = Self::settled(&address).unwrap_or(rect);
        self.applied.insert(address.clone(), real);
        match zone {
            Some((zone, before)) => {
                self.snapped.insert(
                    address,
                    Snapped {
                        zone,
                        before,
                        rect: real,
                    },
                );
            }
            None => {
                self.snapped.remove(&address);
            }
        }
        Ok(())
    }

    /// Fenêtre saisie par sa barre de titre. La fenêtre maximisée est l'affaire
    /// du plugin ; l'ancrée reprend ici sa taille d'avant.
    fn grab(&mut self, address: String, at: (i32, i32)) -> Result<(), String> {
        self.grabbed = None;
        let Some(g) = Self::clients()?
            .into_iter()
            .find(|g| g.address == address && g.floating && !g.fullscreen)
        else {
            return Ok(());
        };
        // Le glissé l'a déjà déplacée : sa taille dit si elle était ancrée.
        let known = self
            .snapped
            .remove(&address)
            .filter(|k| same_size((k.rect.2, k.rect.3), g.rect));
        self.grabbed = Some(Grabbed {
            address,
            before: known.map_or(g.rect, |k| k.before),
            left: known.map(|k| (k.rect.2, k.rect.3)),
        });
        let Some(k) = known else {
            return Ok(());
        };
        // Le pointeur garde sa place relative sur la barre de titre.
        let fx = (f64::from(at.0 - k.rect.0) / f64::from(k.rect.2.max(1))).clamp(0.05, 0.95);
        hyprpanel_core::ipc::eval(&format!(
            "hl.plugin.hyprbars.hyprdesk_grab({}, {}, {fx:.3})",
            k.before.2, k.before.3
        ))
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    /// Fenêtre relâchée après un glissé.
    fn drop_at(&mut self, d: &Dropped) -> Result<(), String> {
        let grabbed = self.grabbed.take().filter(|g| g.address == d.address);
        let Some(g) = Self::clients()?
            .into_iter()
            .find(|g| g.address == d.address && g.floating && !g.fullscreen)
        else {
            return Ok(());
        };
        let Some((zone, area)) = d.target else {
            // Relâchée avant d'avoir repris sa taille d'avant.
            if let Some(b) = grabbed
                && b.left.is_some_and(|s| same_size(s, g.rect))
                && !same_size((b.before.2, b.before.3), g.rect)
            {
                return hypr::place(&d.address, (g.rect.0, g.rect.1, b.before.2, b.before.3));
            }
            return Ok(());
        };
        let before = window_snap::home(grabbed.map_or(g.rect, |b| b.before), area);
        let title = title_of(&g.class, &d.bare, d.title.as_deref());
        match window_snap::rect(zone, area, title, border()) {
            Some(rect) => self.put(d.address.clone(), rect, Some((zone, before))),
            // Maximisée : Hyprland lui rendra la place d'où elle part.
            None => {
                hypr::place(&d.address, before)?;
                hypr::set_maximized(&d.address, true)
            }
        }
    }

    /// Place d'une fenêtre une fois la dernière demande appliquée.
    fn settled(address: &str) -> Option<hypr::Rect> {
        std::thread::sleep(std::time::Duration::from_millis(60));
        Self::clients()
            .ok()?
            .into_iter()
            .find(|g| g.address == address)
            .map(|g| g.rect)
    }

    fn release(&mut self, scope: Option<&[String]>) -> Result<(), String> {
        let list = Self::clients().unwrap_or_default();
        // Déplacées depuis : préférences retenues avant de quitter.
        self.note_user_moves(&list);
        let in_scope = |ws: &str| scope.is_none_or(|s| s.iter().any(|w| w == ws));
        // Positions mémorisées, par workspace, pour le prochain plein bureau.
        let (managed, keep): (HashMap<String, String>, HashMap<String, String>) =
            std::mem::take(&mut self.managed)
                .into_iter()
                .partition(|(_, ws)| in_scope(ws));
        self.managed = keep;
        for (address, workspace) in &managed {
            if let Some(g) = list
                .iter()
                .find(|g| &g.address == address && &g.workspace == workspace && g.floating)
                .filter(|g| !g.fullscreen)
            {
                self.memory
                    .entry(workspace.clone())
                    .or_default()
                    .insert(address.clone(), g.rect);
            }
        }
        // Fenêtres fermées depuis : oubliées.
        for places in self.memory.values_mut() {
            places.retain(|a, _| list.iter().any(|g| &g.address == a));
        }
        self.memory.retain(|_, places| !places.is_empty());
        self.snapped
            .retain(|a, _| list.iter().any(|g| &g.address == a));
        // Fenêtres que le plein bureau a fait flotter, sur ces workspaces.
        let (floated, keep): (HashSet<String>, HashSet<String>) = std::mem::take(&mut self.floated)
            .into_iter()
            .partition(|a| {
                scope.is_none()
                    || list
                        .iter()
                        .find(|g| &g.address == a)
                        .is_some_and(|g| in_scope(&g.workspace))
            });
        self.floated = keep;
        let floated: Vec<String> = floated.into_iter().collect();
        hypr::tile_windows(&floated)
    }
}

/// Mosaïque : la touche passe à la fenêtre voisine, ou échange avec elle.
fn neighbour(s: &Snap) -> Result<(), String> {
    if s.key == Key::Restore {
        return Ok(());
    }
    let d = s.key.name();
    let lua = if s.swap {
        format!("hl.dsp.window.swap({{ direction = \"{d}\" }})")
    } else {
        format!("hl.dsp.focus({{ direction = \"{d}\" }})")
    };
    // Pas de voisine de ce côté : Hyprland le dit, ce n'est pas une erreur.
    hyprpanel_core::ipc::dispatch(&lua)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Celle d'une application : rien si elle est de celles qui n'en ont pas.
fn title_of(class: &str, bare: &[String], bars: Option<&str>) -> i32 {
    if bare.iter().any(|b| b.eq_ignore_ascii_case(class)) {
        0
    } else {
        title_height(bars)
    }
}

/// Place que prend la barre de titre : rien si elles ne sont pas voulues, ou
/// si rien ne les dessine (plugin manquant).
fn title_height(bars: Option<&str>) -> i32 {
    bars.filter(|custom| crate::hyprbars::available(custom))
        .map_or(0, |_| crate::hyprbars::HEIGHT as i32)
}

/// Épaisseur du bord des fenêtres.
fn border() -> i32 {
    hyprpanel_core::ipc::query_json("getoption general:border_size")
        .ok()
        .and_then(|v| v["int"].as_i64())
        .map_or(0, |b| b.clamp(0, 40) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pendant un glissé, la place change : seule la taille dit l'ancrage.
    #[test]
    fn taille_ancree_pendant_un_glisse() {
        assert!(same_size((958, 1000), (300, 200, 955, 1000)));
        assert!(!same_size((958, 1000), (1, 35, 608, 294)));
    }

    /// Une fenêtre ancrée puis déplacée à la main redevient ordinaire.
    #[test]
    fn ancrage_oublie_une_fois_deplacee() {
        let s = Snapped {
            zone: Zone::Left,
            before: (100, 100, 600, 400),
            rect: (1, 35, 958, 1000),
        };
        assert_eq!(
            zone_of(Some(&s), (2, 35, 955, 1000), false),
            Some(Zone::Left)
        );
        assert_eq!(zone_of(Some(&s), (300, 200, 958, 1000), false), None);
        assert_eq!(zone_of(None, (1, 35, 958, 1000), false), None);
        assert_eq!(zone_of(Some(&s), s.rect, true), Some(Zone::Max));
    }

    #[test]
    fn deplacement_par_l_utilisateur() {
        // Arrondis de Hyprland : pas un déplacement ; au-delà : oui.
        assert!(!moved((100, 100, 800, 600), (104, 98, 803, 600)));
        assert!(moved((100, 100, 800, 600), (300, 100, 800, 600)));
        assert!(moved((100, 100, 800, 600), (100, 100, 1000, 600)));
        assert_eq!(place_key("3", "kitty"), "3|kitty");
    }
}
