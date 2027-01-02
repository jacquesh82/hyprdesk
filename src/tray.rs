//! Zone de notification (StatusNotifierItem) : hyprdesk est un « hôte » qui
//! lit les éléments enregistrés auprès du `org.kde.StatusNotifierWatcher`
//! (fourni par la session, ex. wayle), affiche leurs icônes, les active, et
//! présente leur menu `com.canonical.dbusmenu` dans un menu déroulant natif.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::{Mutex, OnceCell};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::config::MenuEntry;

static BUS: OnceCell<zbus::Connection> = OnceCell::const_new();

async fn bus() -> zbus::Result<&'static zbus::Connection> {
    BUS.get_or_try_init(|| async {
        let conn = zbus::Connection::session().await?;
        conn.object_server()
            .at("/StatusNotifierWatcher", Watcher::default())
            .await?;
        Ok::<_, zbus::Error>(conn)
    })
    .await
}

/// La barre montre la zone de notification (un hôte est là) : lu par la
/// propriété `IsStatusNotifierHostRegistered`, posé par [`serve`].
static HOST: AtomicBool = AtomicBool::new(false);

/// Ce que le démon a déjà fait du watcher : nom demandé, hôte annoncé.
/// Tenu par l'interface du démon (un par processus), hors des relevés des
/// modules : le nom est demandé au démarrage, verrou ou écrans éteints
/// compris (MLG-440), et l'hôte suit la barre à chaque relevé.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Suivi {
    demandé: bool,
    hôte: bool,
}

impl Suivi {
    /// Le démon doit-il (re)passer par [`serve`], et avec quel hôte :
    /// premier appel (le nom n'a pas encore été demandé), ou la barre vient
    /// de prendre ou de perdre la zone de notification. Retient l'état
    /// aussitôt, pour qu'un seul appel parte.
    pub fn à_servir(&mut self, host: bool) -> Option<bool> {
        let premier = !self.demandé;
        let changé = self.hôte != host;
        self.demandé = true;
        self.hôte = host;
        (premier || changé).then_some(host)
    }

    /// Le nom du watcher a été demandé.
    pub fn demandé(&self) -> bool {
        self.demandé
    }

    /// Dernier état de l'hôte annoncé.
    pub fn hôte(&self) -> bool {
        self.hôte
    }
}

/// Le watcher `org.kde.StatusNotifierWatcher` tenu par le démon, que la
/// barre ait la zone de notification ou non (MLG-419, service du cœur) :
/// les applications s'inscrivent dès l'ouverture de session. Pris seulement
/// s'il est libre (un watcher externe reste maître). `host` : la barre
/// montre la zone ; son arrivée est annoncée (`StatusNotifierHostRegistered`).
pub async fn serve(host: bool) {
    HOST.store(host, Ordering::Relaxed);
    let Ok(conn) = bus().await else {
        return;
    };
    if registered(conn).await.is_err() {
        let _ = conn
            .request_name_with_flags(WATCHER, zbus::fdo::RequestNameFlags::DoNotQueue.into())
            .await;
    }
    if let Ok(interface) = conn
        .object_server()
        .interface::<_, Watcher>("/StatusNotifierWatcher")
        .await
    {
        let w = interface.get().await;
        let _ = w
            .is_status_notifier_host_registered_changed(interface.signal_emitter())
            .await;
        if host {
            let _ = Watcher::status_notifier_host_registered(interface.signal_emitter()).await;
        }
    }
}

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

#[derive(Default)]
struct Watcher {
    items: Mutex<Vec<String>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: String,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let key = if service.starts_with('/') {
            let sender = header.sender().ok_or_else(|| {
                zbus::fdo::Error::InvalidArgs(crate::i18n::tr("expéditeur absent").into())
            })?;
            format!("{sender}{service}")
        } else {
            service
        };
        let (bus, path) = split_service(&key);
        zbus::names::BusName::try_from(bus.as_str())
            .map_err(|e| zbus::fdo::Error::InvalidArgs(e.to_string()))?;
        zbus::zvariant::ObjectPath::try_from(path.as_str())
            .map_err(|e| zbus::fdo::Error::InvalidArgs(e.to_string()))?;
        let mut items = self.items.lock().await;
        if !items.contains(&key) {
            items.push(key.clone());
            drop(items);
            Self::status_notifier_item_registered(&emitter, &key).await?;
            self.registered_status_notifier_items_changed(&emitter)
                .await?;
        }
        Ok(())
    }

    async fn register_status_notifier_host(
        &self,
        _service: String,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        Self::status_notifier_host_registered(&emitter)
            .await
            .map_err(zbus::fdo::Error::from)
    }

    #[zbus(signal)]
    async fn status_notifier_host_registered(
        emitter: &zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    async fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().await.clone()
    }

    /// Vrai seulement quand la barre montre la zone de notification
    /// (MLG-419) : sans hôte, une application ne se cache pas dans une zone
    /// que personne ne voit.
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        HOST.load(Ordering::Relaxed)
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;
}

/// Élément de la zone de notification.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayItem {
    /// `bus` + `path` : clé stable de l'élément.
    pub key: String,
    pub bus: String,
    pub path: String,
    /// Nom que se donne l'application (`nm-applet`, `CopyQ_copyq`…).
    pub id: String,
    pub title: String,
    pub icon_name: Option<String>,
    pub icon_theme_path: Option<String>,
    /// Image fournie par l'application (RGBA), si pas de nom d'icône.
    pub pixmap: Option<(u32, u32, Vec<u8>)>,
    pub menu: Option<String>,
    pub item_is_menu: bool,
    /// `Passive` : l'application demande à être masquée.
    pub passive: bool,
}

impl TrayItem {
    /// Glyphe de la barre pour cet élément, s'il en a un.
    pub fn glyph(&self) -> Option<&'static str> {
        bar_glyph(&self.id, self.icon_name.as_deref().unwrap_or_default())
    }
}

/// Glyphe du jeu de la barre qui remplace l'icône en couleur d'un outil du
/// système : réseau (nm-applet), Bluetooth (Blueman), presse-papiers (CopyQ).
/// L'état que dit le nom de l'icône est gardé. `None` : l'application garde
/// son image, sa marque.
pub fn bar_glyph(id: &str, icon: &str) -> Option<&'static str> {
    let id = id.to_ascii_lowercase();
    let icon = icon.strip_suffix("-symbolic").unwrap_or(icon);
    if id.starts_with("copyq") {
        return Some("edit-paste-symbolic");
    }
    if id.starts_with("blueman") || icon.starts_with("blueman") {
        return Some(if icon.ends_with("-disabled") {
            "bluetooth-disabled-symbolic"
        } else if icon.ends_with("-active") {
            "bluetooth-active-symbolic"
        } else {
            "bluetooth-symbolic"
        });
    }
    let nm = icon.strip_prefix("nm-")?;
    if let Some(signal) = nm.strip_prefix("signal-") {
        // `nm-signal-75`, `nm-signal-75-secure` : mêmes seuils que le widget
        // Réseau.
        let n: u32 = signal.split('-').next()?.parse().ok()?;
        return Some(match n {
            75.. => "network-wireless-signal-excellent-symbolic",
            50.. => "network-wireless-signal-good-symbolic",
            25.. => "network-wireless-signal-ok-symbolic",
            _ => "network-wireless-signal-weak-symbolic",
        });
    }
    match nm {
        "no-connection" => Some("network-offline-symbolic"),
        "device-wired" | "device-wired-secure" => Some("network-wired-symbolic"),
        "device-wireless" | "adhoc" => Some("network-wireless-symbolic"),
        // Connexion en cours, VPN, mobile : pas de glyphe qui le dise.
        _ => None,
    }
}

/// `":1.42/org/ayatana/NotificationItem/x"` ou `"org.kde.StatusNotifierItem-12-1"`.
pub fn split_service(s: &str) -> (String, String) {
    match s.find('/') {
        Some(i) => (s[..i].to_string(), s[i..].to_string()),
        None => (s.to_string(), "/StatusNotifierItem".to_string()),
    }
}

/// ARGB32 (ordre réseau) → RGBA.
pub fn argb_to_rgba(data: &[u8]) -> Vec<u8> {
    data.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[1], p[2], p[3], p[0]])
        .collect()
}

/// Taille à laquelle une image d'application est gardée (affichée bien plus petite).
const PIXMAP_KEEP: u32 = 64;

/// Image à retenir parmi celles proposées : la plus petite assez grande, sinon
/// la plus grande. Certaines applications n'envoient qu'une image 1024×1024.
pub fn pick_pixmap(list: Vec<(i32, i32, Vec<u8>)>) -> Option<(u32, u32, Vec<u8>)> {
    let ok: Vec<(u32, u32, Vec<u8>)> = list
        .into_iter()
        .filter(|(w, h, d)| {
            (1..=4096).contains(w)
                && (1..=4096).contains(h)
                && d.len() == (*w as usize * *h as usize * 4)
        })
        .map(|(w, h, d)| (w as u32, h as u32, d))
        .collect();
    let enough = |p: &&(u32, u32, Vec<u8>)| p.0 >= PIXMAP_KEEP;
    let idx = ok
        .iter()
        .enumerate()
        .filter(|(_, p)| enough(p))
        .min_by_key(|(_, p)| p.0)
        .or_else(|| ok.iter().enumerate().max_by_key(|(_, p)| p.0))
        .map(|(i, _)| i)?;
    ok.into_iter().nth(idx)
}

/// Réduit une image RGBA trop grande : inutile de garder 4 Mo pour 20 px.
pub fn shrink(w: u32, h: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    if w <= PIXMAP_KEEP * 2 && h <= PIXMAP_KEEP * 2 {
        return (w, h, rgba);
    }
    match image::RgbaImage::from_raw(w, h, rgba) {
        Some(img) => {
            let small = image::imageops::thumbnail(&img, PIXMAP_KEEP, PIXMAP_KEEP * h / w.max(1));
            (small.width(), small.height(), small.into_raw())
        }
        None => (0, 0, Vec::new()),
    }
}

fn get<T: TryFrom<OwnedValue>>(props: &HashMap<String, OwnedValue>, k: &str) -> Option<T> {
    props
        .get(k)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| T::try_from(v).ok())
}

async fn registered(conn: &zbus::Connection) -> zbus::Result<Vec<String>> {
    let reply = conn
        .call_method(
            Some(WATCHER),
            "/StatusNotifierWatcher",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(WATCHER, "RegisteredStatusNotifierItems"),
        )
        .await?;
    let v: OwnedValue = reply.body().deserialize()?;
    Ok(Vec::<String>::try_from(v).unwrap_or_default())
}

async fn item(conn: &zbus::Connection, service: &str) -> Option<TrayItem> {
    let (bus, path) = split_service(service);
    let reply = conn
        .call_method(
            Some(bus.as_str()),
            path.as_str(),
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(ITEM,),
        )
        .await
        .ok()?;
    let body = reply.body();
    // Décodage typé d'abord ; une application qui donne à une propriété un
    // type inattendu passe par la lecture champ par champ, plus tolérante.
    let p = body.deserialize::<ItemProps>().ok().or_else(|| {
        let props: HashMap<String, OwnedValue> = body.deserialize().ok()?;
        Some(ItemProps::from_values(&props))
    })?;
    let pixmap = p
        .icon_pixmap
        .and_then(pick_pixmap)
        .map(|(w, h, d)| shrink(w, h, argb_to_rgba(&d)));
    let title = p
        .title
        .filter(|s| !s.trim().is_empty())
        .or_else(|| p.id.clone())
        .unwrap_or_default();
    Some(TrayItem {
        key: format!("{bus}{path}"),
        id: p.id.unwrap_or_default(),
        title,
        icon_name: p.icon_name.filter(|s| !s.is_empty()),
        icon_theme_path: p.icon_theme_path.filter(|s| !s.is_empty()),
        pixmap,
        menu: p.menu.map(|p| p.to_string()).filter(|p| p != "/"),
        item_is_menu: p.item_is_menu.unwrap_or(false),
        passive: p.status.is_some_and(|s| s == "Passive"),
        bus,
        path,
    })
}

/// Propriétés d'un `StatusNotifierItem`, décodées droit dans leurs types.
/// Passer par `OwnedValue` fait d'une icône de 1024 × 1024 (ZCode, une
/// application Electron, n'en publie pas d'autre) quatre millions de `Value`,
/// clonées puis converties, toutes les 2 s : un cinquième de cœur (MLG-126).
#[derive(zbus::zvariant::DeserializeDict, zbus::zvariant::Type, Default, Debug)]
#[zvariant(signature = "a{sv}", rename_all = "PascalCase")]
struct ItemProps {
    icon_pixmap: Option<Vec<(i32, i32, Vec<u8>)>>,
    title: Option<String>,
    id: Option<String>,
    icon_name: Option<String>,
    icon_theme_path: Option<String>,
    menu: Option<OwnedObjectPath>,
    item_is_menu: Option<bool>,
    status: Option<String>,
}

impl ItemProps {
    /// Repli : chaque propriété lue à part, celle de type inattendu ignorée.
    fn from_values(props: &HashMap<String, OwnedValue>) -> Self {
        Self {
            icon_pixmap: get(props, "IconPixmap"),
            title: get(props, "Title"),
            id: get(props, "Id"),
            icon_name: get(props, "IconName"),
            icon_theme_path: get(props, "IconThemePath"),
            menu: get(props, "Menu"),
            item_is_menu: get(props, "ItemIsMenu"),
            status: get(props, "Status"),
        }
    }
}

/// Éléments actuels (vide s'il n'y a pas de watcher dans la session).
pub async fn items() -> Vec<TrayItem> {
    let Ok(conn) = bus().await else {
        return Vec::new();
    };
    // Coexiste avec un watcher externe ; prend le relais seulement s'il est absent.
    if registered(conn).await.is_err() {
        let _ = conn
            .request_name_with_flags(WATCHER, zbus::fdo::RequestNameFlags::DoNotQueue.into())
            .await;
    }
    let Ok(list) = registered(conn).await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // Une application peut s'inscrire deux fois (nom connu et nom unique) :
    // un seul élément par processus et par chemin.
    let mut seen = std::collections::HashSet::new();
    for s in list {
        let (bus, path) = split_service(&s);
        let owner = if bus.starts_with(':') {
            bus.clone()
        } else {
            match conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "GetNameOwner",
                    &(bus.as_str(),),
                )
                .await
            {
                Ok(r) => r.body().deserialize::<String>().unwrap_or(bus.clone()),
                Err(_) => bus.clone(),
            }
        };
        if !seen.insert((owner, path)) {
            continue;
        }
        if let Ok(Some(i)) =
            tokio::time::timeout(std::time::Duration::from_millis(800), item(conn, &s)).await
            && !i.passive
        {
            out.push(i);
        }
    }
    // Retire les inscriptions dont le propriétaire a quitté le bus.
    if let Ok(interface) = conn
        .object_server()
        .interface::<_, Watcher>("/StatusNotifierWatcher")
        .await
    {
        let watcher = interface.get().await;
        let registered = watcher.items.lock().await.clone();
        for service in registered {
            let (name, _) = split_service(&service);
            if let Ok(reply) = conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "NameHasOwner",
                    &(name,),
                )
                .await
                && reply.body().deserialize::<bool>().ok() == Some(false)
            {
                watcher.items.lock().await.retain(|s| s != &service);
                let _ = Watcher::status_notifier_item_unregistered(
                    interface.signal_emitter(),
                    &service,
                )
                .await;
                let _ = watcher
                    .registered_status_notifier_items_changed(interface.signal_emitter())
                    .await;
            }
        }
    }
    out
}

/// Clic gauche (`Activate`) ou du milieu (`SecondaryActivate`).
pub async fn activate(bus_name: String, path: String, secondary: bool, x: i32, y: i32) {
    let Ok(conn) = bus().await else { return };
    let method = if secondary {
        "SecondaryActivate"
    } else {
        "Activate"
    };
    if let Err(e) = conn
        .call_method(
            Some(bus_name.as_str()),
            path.as_str(),
            Some(ITEM),
            method,
            &(x, y),
        )
        .await
    {
        tracing::debug!(
            "{}",
            crate::tr!(
                "zone de notification {method} : {e}",
                method = method,
                e = e
            )
        );
    }
}

/// Libellé dbusmenu sans les mnémoniques (`_Fichier` → `Fichier`, `__` → `_`).
pub fn clean_label(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// Entrée de l'arbre dbusmenu, lue une fois (puis aplatie, testable).
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: i32,
    pub label: String,
    pub visible: bool,
    pub separator: bool,
    /// Sous-menu (même vide : à remplir par AboutToShow).
    pub submenu: bool,
    pub toggle: Option<bool>,
    pub enabled: bool,
    pub icon: Option<String>,
    /// Raccourci de l'entrée (`shortcut`), lisible (« Ctrl+Maj+S »).
    pub shortcut: Option<String>,
    pub children: Vec<Node>,
}

impl Default for Node {
    fn default() -> Self {
        Node {
            id: 0,
            label: String::new(),
            visible: true,
            separator: false,
            submenu: false,
            toggle: None,
            enabled: true,
            icon: None,
            shortcut: None,
            children: Vec::new(),
        }
    }
}

/// Nom d'une touche dbusmenu (`shortcut`, noms de GDK et de Qt) tel que le
/// menu le montre.
fn key_name(k: &str) -> String {
    let tr = |s: &str| crate::i18n::tr(s).to_string();
    match k {
        "Control" | "Ctrl" => tr("Ctrl"),
        "Shift" => tr("Maj"),
        "Alt" => "Alt".into(),
        "Super" | "Meta" => "Super".into(),
        // « Entrée » est déjà au catalogue pour un champ de saisie : la
        // flèche vaut dans toutes les langues.
        "Return" | "Enter" | "KP_Enter" => "↵".into(),
        "Escape" | "Esc" => tr("Échap"),
        "Delete" | "Del" => tr("Suppr"),
        "BackSpace" | "Backspace" => "⌫".into(),
        "space" | "Space" => tr("Espace"),
        "Tab" => "Tab".into(),
        "plus" => "+".into(),
        "minus" => "-".into(),
        "equal" => "=".into(),
        "comma" => ",".into(),
        "period" => ".".into(),
        "slash" => "/".into(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_string(),
    }
}

/// Raccourci d'une entrée dbusmenu (`aas` : une suite de combinaisons, chacune
/// ses touches) : la première combinaison, touches jointes par « + »
/// (`[["Control", "Shift", "s"]]` → « Ctrl+Maj+S »). Rien si elle est vide.
pub fn shortcut_text(combos: &[Vec<String>]) -> Option<String> {
    let first = combos
        .iter()
        .find(|c| c.iter().any(|k| !k.trim().is_empty()))?;
    Some(
        first
            .iter()
            .map(|k| k.trim())
            .filter(|k| !k.is_empty())
            .map(key_name)
            .collect::<Vec<_>>()
            .join("+"),
    )
}

/// Arbre dbusmenu (profondeur bornée).
fn nodes(children: Vec<OwnedValue>, depth: u8) -> Vec<Node> {
    if depth > 8 {
        return Vec::new();
    }
    children
        .into_iter()
        .take(256)
        .filter_map(|c| {
            let (id, props, sub) = Layout::try_from(c).ok()?;
            let children = nodes(sub, depth + 1);
            Some(Node {
                id,
                label: clean_label(&get::<String>(&props, "label").unwrap_or_default()),
                visible: get::<bool>(&props, "visible") != Some(false),
                separator: get::<String>(&props, "type").as_deref() == Some("separator"),
                submenu: get::<String>(&props, "children-display").as_deref() == Some("submenu")
                    || !children.is_empty(),
                toggle: match get::<String>(&props, "toggle-type").as_deref() {
                    Some("checkmark") | Some("radio") => {
                        Some(get::<i32>(&props, "toggle-state") == Some(1))
                    }
                    _ => None,
                },
                enabled: get::<bool>(&props, "enabled").unwrap_or(true),
                icon: get::<String>(&props, "icon-name").filter(|s| !s.is_empty()),
                shortcut: get::<Vec<Vec<String>>>(&props, "shortcut")
                    .and_then(|c| shortcut_text(&c)),
                children,
            })
        })
        .collect()
}

/// Sous-menus encore vides (l'application les remplit à l'ouverture).
pub fn empty_submenus(nodes: &[Node], out: &mut Vec<i32>) {
    for n in nodes {
        if n.submenu && n.children.is_empty() && n.visible {
            out.push(n.id);
        }
        empty_submenus(&n.children, out);
    }
}

/// Plafond d'entrées d'un menu de la zone de notification, colonnes comprises.
const MAX_ENTRIES: usize = 256;

/// Range l'arbre en menus d'un niveau (HIG MENU-03) : un sous-menu du premier
/// niveau reste un sous-menu ; en dessous, chaque sous-menu devient un titre
/// de section portant son chemin (« Fichier › Récents »), à toute profondeur.
/// Un sous-menu du premier niveau reste masqué tant qu'il est vide
/// (`AboutToShow` le remplit, puis il paraît).
pub fn flatten(nodes: &[Node], path: &str, out: &mut Vec<MenuEntry>) {
    // Les traits et les colonnes comptent dans le plafond.
    let mut budget = MAX_ENTRIES.saturating_sub(out.len());
    walk(nodes, path, out, &mut budget);
}

fn walk(nodes: &[Node], path: &str, out: &mut Vec<MenuEntry>, budget: &mut usize) {
    for n in nodes {
        if *budget == 0 {
            break;
        }
        if !n.visible {
            continue;
        }
        if n.separator {
            if !matches!(out.last(), None | Some(MenuEntry::Separator)) {
                out.push(MenuEntry::Separator);
                *budget -= 1;
            }
            continue;
        }
        if n.submenu {
            let here = match (path.is_empty(), n.label.is_empty()) {
                (true, _) => n.label.clone(),
                (false, true) => path.to_string(),
                (false, false) => format!("{path} › {}", n.label),
            };
            if path.is_empty() {
                if !n.label.is_empty() && !n.children.is_empty() {
                    // La ligne du sous-menu compte ; sa colonne puise dans ce
                    // qui reste.
                    *budget -= 1;
                    let mut children = Vec::new();
                    walk(&n.children, &here, &mut children, budget);
                    trim(&mut children);
                    out.push(MenuEntry::Submenu {
                        label: n.label.clone(),
                        icon: n.icon.clone(),
                        enabled: n.enabled,
                        children,
                    });
                }
                continue;
            }
            if !here.is_empty() && !n.children.is_empty() {
                out.push(MenuEntry::Header(here.clone()));
                *budget -= 1;
            }
            walk(&n.children, &here, out, budget);
            continue;
        }
        out.push(MenuEntry::Item {
            label: n.label.clone(),
            detail: n.shortcut.clone(),
            icon: n.icon.clone(),
            checked: n.toggle,
            enabled: n.enabled,
            action: Some(n.id as i64),
            confirm: None,
        });
        *budget -= 1;
    }
    trim(out);
}

/// Retire les traits de fin de liste.
fn trim(out: &mut Vec<MenuEntry>) {
    while matches!(out.last(), Some(MenuEntry::Separator)) {
        out.pop();
    }
}

/// Arbre sous l'entrée `parent` (0 : la racine), à `depth` niveaux (-1 : tout).
pub async fn layout_at(
    conn: &zbus::Connection,
    bus_name: &str,
    menu_path: &str,
    parent: i32,
    depth: i32,
) -> Result<Vec<Node>, String> {
    let reply = conn
        .call_method(
            Some(bus_name),
            menu_path,
            Some(MENU),
            "GetLayout",
            &(parent, depth, Vec::<String>::new()),
        )
        .await
        .map_err(|e| e.to_string())?;
    let (_rev, (_id, _props, children)): (u32, Layout) =
        reply.body().deserialize().map_err(|e| e.to_string())?;
    Ok(nodes(children, 0))
}

/// Menu d'un élément (dbusmenu).
pub async fn menu(bus_name: &str, menu_path: &str) -> Result<Vec<MenuEntry>, String> {
    let conn = bus().await.map_err(|e| e.to_string())?;
    submenu(conn, bus_name, menu_path, 0).await
}

/// Entrées sous l'entrée `parent` d'un menu dbusmenu (0 : tout le menu), sur
/// la connexion `conn` : la zone de notification et le menu global
/// (`globalmenu`) les lisent de la même façon.
pub async fn submenu(
    conn: &zbus::Connection,
    bus_name: &str,
    menu_path: &str,
    parent: i32,
) -> Result<Vec<MenuEntry>, String> {
    let about = |id: i32| {
        let conn = conn.clone();
        async move {
            let _ = conn
                .call_method(Some(bus_name), menu_path, Some(MENU), "AboutToShow", &(id,))
                .await;
        }
    };
    // Certaines applications ne remplissent leur menu qu'à l'ouverture.
    about(parent).await;
    // Profondeur -1 : tout l'arbre.
    let mut tree = layout_at(conn, bus_name, menu_path, parent, -1).await?;
    // Sous-menus vides : les ouvrir, puis relire l'arbre (une fois).
    let mut empty = Vec::new();
    empty_submenus(&tree, &mut empty);
    if !empty.is_empty() {
        for id in empty.into_iter().take(32) {
            about(id).await;
        }
        tree = layout_at(conn, bus_name, menu_path, parent, -1).await?;
    }
    let mut out = Vec::new();
    flatten(&tree, "", &mut out);
    Ok(out)
}

/// Clic sur une entrée du menu.
pub async fn menu_event(bus_name: &str, menu_path: &str, id: i32) {
    let Ok(conn) = bus().await else { return };
    clicked(conn, bus_name, menu_path, id).await;
}

/// Clic sur l'entrée `id` d'un menu dbusmenu, sur la connexion `conn`.
pub async fn clicked(conn: &zbus::Connection, bus_name: &str, menu_path: &str, id: i32) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    if let Err(e) = conn
        .call_method(
            Some(bus_name),
            menu_path,
            Some(MENU),
            "Event",
            &(id, "clicked", Value::from(0i32), ts),
        )
        .await
    {
        tracing::warn!(
            "{}",
            crate::tr!("menu de la zone de notification : {e}", e = e)
        );
    }
}

#[cfg(test)]
mod tests {
    /// Le nom du watcher est demandé au premier appel, barre ou non
    /// (MLG-440) ; ensuite, seul un changement de l'hôte rappelle `serve`.
    #[test]
    fn watcher_demandé_une_fois_hôte_suivi() {
        let mut s = Suivi::default();
        assert!(!s.demandé());
        assert_eq!(s.à_servir(false), Some(false), "démarrage sans barre");
        assert!(s.demandé());
        assert_eq!(s.à_servir(false), None);
        assert_eq!(s.à_servir(true), Some(true), "la barre prend la zone");
        assert_eq!(s.à_servir(true), None);
        assert_eq!(s.à_servir(false), Some(false), "la barre la quitte");
        let mut d = Suivi::default();
        assert_eq!(d.à_servir(true), Some(true), "démarrage avec la barre");
        assert!(d.hôte());
    }

    fn item(id: i32, label: &str) -> Node {
        Node {
            id,
            label: label.into(),
            ..Default::default()
        }
    }

    fn sub(id: i32, label: &str, children: Vec<Node>) -> Node {
        Node {
            id,
            label: label.into(),
            submenu: true,
            children,
            ..Default::default()
        }
    }

    #[test]
    fn raccourcis_lisibles() {
        let c = |v: &[&[&str]]| {
            shortcut_text(
                &v.iter()
                    .map(|k| k.iter().map(|s| s.to_string()).collect())
                    .collect::<Vec<Vec<String>>>(),
            )
        };
        assert_eq!(
            c(&[&["Control", "Shift", "s"]]).as_deref(),
            Some(format!("{}+{}+S", crate::i18n::tr("Ctrl"), crate::i18n::tr("Maj")).as_str())
        );
        assert_eq!(c(&[&["Alt", "F4"]]).as_deref(), Some("Alt+F4"));
        assert_eq!(
            c(&[&["Control", "Return"]]).as_deref(),
            Some(format!("{}+↵", crate::i18n::tr("Ctrl")).as_str())
        );
        assert_eq!(
            c(&[&["Control", "plus"]]).as_deref(),
            Some(format!("{}++", crate::i18n::tr("Ctrl")).as_str())
        );
        // La première combinaison non vide seule.
        assert_eq!(c(&[&[], &["F1"], &["F2"]]).as_deref(), Some("F1"));
        assert_eq!(c(&[]), None);
        assert_eq!(c(&[&[" "]]), None);
    }

    #[test]
    fn watcher_servi_puis_hote_selon_la_barre() {
        // Premier passage : le démon prend le watcher, sans hôte (barre sans
        // zone de notification) ; puis seulement quand la barre change.
        let mut s = Suivi::default();
        assert!(s.à_servir(false).is_some());
        assert!(!s.hôte());
        assert!(s.à_servir(false).is_none());
        assert!(s.à_servir(true).is_some());
        assert!(s.hôte());
        assert!(s.à_servir(true).is_none());
        assert!(s.à_servir(false).is_some());
        assert!(s.à_servir(false).is_none());
    }

    #[test]
    fn raccourci_en_detail_de_l_entree() {
        let tree = vec![Node {
            shortcut: Some("Ctrl+O".into()),
            ..item(1, "Ouvrir")
        }];
        let mut out = Vec::new();
        flatten(&tree, "", &mut out);
        assert!(matches!(
            &out[0],
            MenuEntry::Item { detail: Some(d), action: Some(1), .. } if d == "Ctrl+O"
        ));
    }

    #[test]
    fn sous_menus_imbriques() {
        let tree = vec![
            item(1, "Ouvrir"),
            Node {
                separator: true,
                ..Default::default()
            },
            sub(
                2,
                "Fichier",
                vec![
                    item(3, "Nouveau"),
                    sub(4, "Récents", vec![item(5, "a.txt")]),
                ],
            ),
            Node {
                visible: false,
                ..item(6, "Caché")
            },
            Node {
                separator: true,
                ..Default::default()
            },
        ];
        let mut out = Vec::new();
        flatten(&tree, "", &mut out);
        // Un niveau de sous-menu (HIG MENU-03) : « Fichier » porte un chevron,
        // sa colonne aplatit ce qui est encore imbriqué.
        assert_eq!(labels(&out), ["Ouvrir", "-", "Fichier ›"]);
        let MenuEntry::Submenu { children, .. } = &out[2] else {
            panic!("sous-menu attendu");
        };
        assert_eq!(
            labels(children),
            ["Nouveau", "# Fichier › Récents", "a.txt"]
        );
        // Entrée cachée et trait de fin : rien.
        assert!(out.len() == 3);
    }

    /// Libellés d'une liste de menu ; « › » marque une ligne de sous-menu.
    fn labels(entries: &[MenuEntry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| match e {
                MenuEntry::Item { label, .. } => label.clone(),
                MenuEntry::Header(h) => format!("# {h}"),
                MenuEntry::Separator => "-".into(),
                MenuEntry::Input { .. } => "input".into(),
                MenuEntry::Image(_) => "image".into(),
                MenuEntry::Submenu { label, .. } => format!("{label} ›"),
            })
            .collect()
    }

    #[test]
    fn sous_menu_du_premier_niveau_vide_ou_sans_nom_masque() {
        let tree = vec![
            sub(2, "", vec![item(3, "Sans nom")]),
            sub(4, "Vide", vec![]),
            sub(5, "Désactivé", vec![item(6, "x")]),
        ];
        let mut out = Vec::new();
        flatten(&tree, "", &mut out);
        // Vide ou sans titre : rien à ouvrir. Désactivé : la ligne paraît,
        // grisée, et reste là quand ses entrées le sont (HIG menus › Submenus).
        assert_eq!(labels(&out), ["Désactivé ›"]);
        let MenuEntry::Submenu {
            enabled, children, ..
        } = &out[0]
        else {
            panic!("sous-menu attendu");
        };
        assert!(*enabled);
        assert_eq!(labels(children), ["x"]);
        let mut disabled = Vec::new();
        flatten(
            &[Node {
                enabled: false,
                ..sub(
                    5,
                    "Grisé",
                    vec![Node {
                        enabled: false,
                        ..item(6, "x")
                    }],
                )
            }],
            "",
            &mut disabled,
        );
        assert!(matches!(
            &disabled[0],
            MenuEntry::Submenu { enabled: false, .. }
        ));
    }

    #[test]
    fn plafond_de_256_entrees_compte_les_colonnes() {
        let many: Vec<Node> = (0..300).map(|i| item(i, &i.to_string())).collect();
        let mut flat = Vec::new();
        flatten(&many, "", &mut flat);
        assert_eq!(flat.len(), 256);
        let mut nested = Vec::new();
        flatten(
            &[
                item(1, "Seul"),
                sub(2, "Tout", many.clone()),
                sub(3, "Rien", many.clone()),
            ],
            "",
            &mut nested,
        );
        assert_eq!(labels(&nested), ["Seul", "Tout ›"]);
        let columns: Vec<usize> = nested
            .iter()
            .map(|e| match e {
                MenuEntry::Submenu { children, .. } => children.len(),
                _ => 1,
            })
            .collect();
        // Le plafond atteint dans la première colonne : elle prend ce qui
        // restait, et la suite du menu est coupée, comme celle d'une liste
        // aplatie.
        assert_eq!(columns, [1, 254]);
        // Pas de trait en fin de colonne après la coupe.
        let with_sep = vec![
            item(1, "a"),
            Node {
                separator: true,
                ..Default::default()
            },
        ];
        let mut out = Vec::new();
        flatten(&[sub(2, "Colonne", with_sep)], "", &mut out);
        let MenuEntry::Submenu { children, .. } = &out[0] else {
            panic!("sous-menu attendu");
        };
        assert_eq!(labels(children), ["a"]);
    }

    #[test]
    fn sous_menus_vides_reperes() {
        let tree = vec![
            sub(2, "Vide", vec![]),
            sub(3, "Plein", vec![item(4, "x"), sub(5, "Vide aussi", vec![])]),
        ];
        let mut ids = Vec::new();
        empty_submenus(&tree, &mut ids);
        assert_eq!(ids, [2, 5]);
    }

    use super::*;

    #[tokio::test]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn native_watcher_lifecycle() {
        // Démarrage du démon sans barre (verrou, écrans éteints, MLG-440) :
        // `serve` prend le nom libre, sans hôte annoncé.
        serve(false).await;
        let watcher = bus().await.unwrap();
        let owner = |c: &'static zbus::Connection| async move {
            c.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &(WATCHER,),
            )
            .await
            .ok()
            .and_then(|r| r.body().deserialize::<String>().ok())
        };
        let host = |c: &'static zbus::Connection| async move {
            let r = c
                .call_method(
                    Some(WATCHER),
                    "/StatusNotifierWatcher",
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(WATCHER, "IsStatusNotifierHostRegistered"),
                )
                .await
                .unwrap();
            bool::try_from(r.body().deserialize::<OwnedValue>().unwrap()).unwrap()
        };
        assert_eq!(
            owner(watcher).await.as_deref(),
            Some(watcher.unique_name().unwrap().as_str())
        );
        assert!(!host(watcher).await, "pas d'hôte sans la barre");
        serve(true).await;
        assert!(host(watcher).await, "l'hôte suit la barre");
        serve(false).await;
        assert!(!host(watcher).await);
        assert!(items().await.is_empty());
        let app = zbus::Connection::session().await.unwrap();
        let name = app.unique_name().unwrap().to_string();
        app.call_method(
            Some(WATCHER),
            "/StatusNotifierWatcher",
            Some(WATCHER),
            "RegisterStatusNotifierItem",
            &("/Demo",),
        )
        .await
        .unwrap();
        assert_eq!(
            registered(watcher).await.unwrap(),
            vec![format!("{name}/Demo")]
        );
        app.close().await.unwrap();
        assert!(items().await.is_empty());
        assert!(registered(watcher).await.unwrap().is_empty());
        // Même un watcher externe remplaçable et momentanément indisponible reste propriétaire.
        watcher.release_name(WATCHER).await.unwrap();
        let external = zbus::Connection::session().await.unwrap();
        external
            .object_server()
            .at("/OtherObject", Watcher::default())
            .await
            .unwrap();
        external
            .request_name_with_flags(
                WATCHER,
                zbus::fdo::RequestNameFlags::AllowReplacement
                    | zbus::fdo::RequestNameFlags::DoNotQueue,
            )
            .await
            .unwrap();
        let expected = external.unique_name().unwrap().to_string();
        assert!(items().await.is_empty());
        let reply = watcher
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &(WATCHER,),
            )
            .await
            .unwrap();
        assert_eq!(reply.body().deserialize::<String>().unwrap(), expected);
        external.close().await.unwrap();
        assert!(items().await.is_empty());
    }

    #[test]
    fn grandes_images_reduites() {
        let px = |n: i32| (n, n, vec![255u8; (n * n * 4) as usize]);
        // Seule une 1024×1024 : retenue puis réduite.
        let (w, h, d) = pick_pixmap(vec![px(1024)]).unwrap();
        assert_eq!((w, h), (1024, 1024));
        let (w, h, d) = shrink(w, h, argb_to_rgba(&d));
        assert_eq!((w, h, d.len()), (64, 64, 64 * 64 * 4));
        // La plus petite assez grande, sinon la plus grande.
        assert_eq!(pick_pixmap(vec![px(16), px(256), px(64)]).unwrap().0, 64);
        assert_eq!(pick_pixmap(vec![px(16), px(32)]).unwrap().0, 32);
        // Taille incohérente : ignorée.
        assert!(pick_pixmap(vec![(8, 8, vec![0; 10])]).is_none());
    }

    /// Corps d'un `GetAll` encodé comme sur le bus.
    fn get_all(
        props: HashMap<&str, Value<'_>>,
    ) -> zbus::zvariant::serialized::Data<'static, 'static> {
        use zbus::zvariant::{LE, serialized::Context, to_bytes};
        to_bytes(Context::new_dbus(LE, 0), &props).unwrap()
    }

    #[test]
    fn proprietes_decodees_sans_value_par_octet() {
        let pix = vec![(1024, 1024, vec![7u8; 1024 * 1024 * 4])];
        let data = get_all(HashMap::from([
            ("IconPixmap", Value::from(pix.clone())),
            ("Title", Value::from("ZCode")),
            (
                "Menu",
                Value::from(OwnedObjectPath::try_from("/MenuBar").unwrap()),
            ),
            ("Status", Value::from("Active")),
            ("Inconnue", Value::from(3u32)),
        ]));
        let (p, _): (ItemProps, _) = data.deserialize().unwrap();
        assert_eq!(p.icon_pixmap, Some(pix));
        assert_eq!(p.title.as_deref(), Some("ZCode"));
        assert_eq!(p.menu.map(|m| m.to_string()).as_deref(), Some("/MenuBar"));
        assert_eq!(p.item_is_menu, None);
    }

    #[test]
    fn propriete_de_type_inattendu_ignoree_seule() {
        // `Menu` en chaîne au lieu d'un chemin d'objet : le décodage typé
        // échoue, le repli garde le reste.
        let data = get_all(HashMap::from([
            ("Title", Value::from("App")),
            ("Menu", Value::from("/MenuBar")),
        ]));
        assert!(data.deserialize::<ItemProps>().is_err());
        let (props, _): (HashMap<String, OwnedValue>, _) = data.deserialize().unwrap();
        let p = ItemProps::from_values(&props);
        assert_eq!(p.title.as_deref(), Some("App"));
        assert!(p.menu.is_none());
    }

    /// Les outils du système prennent le glyphe de la barre, avec leur état ;
    /// les autres applications gardent leur image.
    #[test]
    fn glyphes_de_la_barre() {
        for (id, icon, want) in [
            (
                "nm-applet",
                "nm-signal-100",
                "network-wireless-signal-excellent-symbolic",
            ),
            (
                "nm-applet",
                "nm-signal-75",
                "network-wireless-signal-excellent-symbolic",
            ),
            (
                "nm-applet",
                "nm-signal-50-secure",
                "network-wireless-signal-good-symbolic",
            ),
            (
                "nm-applet",
                "nm-signal-25",
                "network-wireless-signal-ok-symbolic",
            ),
            (
                "nm-applet",
                "nm-signal-00",
                "network-wireless-signal-weak-symbolic",
            ),
            ("nm-applet", "nm-device-wired", "network-wired-symbolic"),
            ("nm-applet", "nm-no-connection", "network-offline-symbolic"),
            ("blueman", "blueman-tray", "bluetooth-symbolic"),
            (
                "blueman",
                "blueman-tray-active",
                "bluetooth-active-symbolic",
            ),
            (
                "blueman",
                "blueman-tray-disabled",
                "bluetooth-disabled-symbolic",
            ),
            ("CopyQ_copyq", "", "edit-paste-symbolic"),
        ] {
            assert_eq!(bar_glyph(id, icon), Some(want), "{id} {icon}");
            assert!(crate::ui::icons::get(want).is_some(), "{want} non dessiné");
        }
        assert_eq!(bar_glyph("discord", "discord-tray"), None);
        assert_eq!(bar_glyph("nm-applet", "nm-stage01-connecting01"), None);
        assert_eq!(bar_glyph("nm-applet", "nm-signal-"), None);
        assert_eq!(bar_glyph("", ""), None);
    }

    #[test]
    fn services_pixels_et_libelles() {
        assert_eq!(
            split_service(":1.4/org/ayatana/NotificationItem/x"),
            (":1.4".into(), "/org/ayatana/NotificationItem/x".into())
        );
        assert_eq!(
            split_service("org.kde.StatusNotifierItem-1-1"),
            (
                "org.kde.StatusNotifierItem-1-1".into(),
                "/StatusNotifierItem".into()
            )
        );
        assert_eq!(argb_to_rgba(&[255, 10, 20, 30]), vec![10, 20, 30, 255]);
        assert_eq!(clean_label("_Fichier"), "Fichier");
        assert_eq!(clean_label("a__b"), "a_b");
    }
}
