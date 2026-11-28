//! Exposé (MLG-363, `hyprdesk expose`) : toutes les fenêtres d'un espace en
//! vignettes, disposées sans recouvrement. Ce module tient la logique pure :
//! lecture des fenêtres (`hyprctl clients -j`, avec `stableId`, l'identifiant
//! que `grim -T` accepte), disposition en rangées qui garde l'ordre spatial,
//! filtre par titre ou application, voisin au clavier, commande de capture,
//! interpolation du mouvement d'entrée et de sortie, sections par espace et
//! rangée des espaces. La surface est dans `ui/expose.rs`.

use serde_json::Value;

use crate::hypr::Rect;

/// Une fenêtre montrée par l'Exposé.
#[derive(Debug, Clone, PartialEq)]
pub struct Win {
    pub address: String,
    /// Identifiant du toplevel étranger (`stableId` de Hyprland), que
    /// `grim -T` capture ; vide sur un Hyprland qui ne le donne pas (alors
    /// icône seule).
    pub stable_id: String,
    pub class: String,
    pub title: String,
    pub workspace: String,
    /// Numéro de l'écran (`monitor` de `clients`).
    pub monitor: i64,
    /// Rectangle réel, en coordonnées globales (point de départ du mouvement).
    pub rect: Rect,
    /// Ordre du dernier focus (0 : la fenêtre active).
    pub focus: i64,
}

impl Win {
    /// Nom affiché sous la vignette : le titre, sinon la classe.
    pub fn label(&self) -> &str {
        if self.title.trim().is_empty() {
            &self.class
        } else {
            &self.title
        }
    }
}

/// Fenêtres d'après `clients` : visibles (mappées, non masquées), hors des
/// espaces spéciaux (le plein bureau y range les fenêtres mises de côté),
/// dans l'ordre du dernier focus.
pub fn parse(v: &Value) -> Vec<Win> {
    let mut out: Vec<Win> = v
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|c| {
            c["mapped"].as_bool().unwrap_or(true) && !c["hidden"].as_bool().unwrap_or(false)
        })
        .filter_map(|c| {
            let workspace = c["workspace"]["name"].as_str()?.to_string();
            if workspace.starts_with("special:") {
                return None;
            }
            let n = |v: &Value, i: usize| v[i].as_i64().unwrap_or(0) as i32;
            Some(Win {
                address: c["address"].as_str()?.to_string(),
                stable_id: c["stableId"].as_str().unwrap_or_default().to_string(),
                class: c["class"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or(c["initialClass"].as_str())
                    .unwrap_or_default()
                    .to_string(),
                title: c["title"].as_str().unwrap_or_default().to_string(),
                workspace,
                monitor: c["monitor"].as_i64().unwrap_or(-1),
                rect: (
                    n(&c["at"], 0),
                    n(&c["at"], 1),
                    n(&c["size"], 0),
                    n(&c["size"], 1),
                ),
                focus: c["focusHistoryID"].as_i64().unwrap_or(i64::MAX),
            })
        })
        .collect();
    out.sort_by_key(|w| w.focus);
    out
}

/// Rectangle en points de surface (flottants).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Slot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Slot {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Slot { x, y, w, h }
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// Deux rectangles se recouvrent (bords communs exclus).
    pub fn overlaps(&self, o: &Slot) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    fn from_rect(r: Rect) -> Self {
        Slot::new(r.0 as f32, r.1 as f32, r.2.max(1) as f32, r.3.max(1) as f32)
    }
}

/// Disposition des vignettes dans `area` : une place par fenêtre (dans l'ordre
/// de `rects`, rectangles réels), sans recouvrement, proportions gardées. Les
/// fenêtres sont rangées par centre vertical puis, dans une rangée, par centre
/// horizontal : l'Exposé garde l'ordre de l'écran. Le nombre de rangées est
/// celui qui donne la plus grande échelle commune, jamais au-delà de la taille
/// réelle. `label` : hauteur réservée sous chaque rangée (titre et icône) ;
/// `gap` : écart entre vignettes et entre rangées. Rangées centrées.
pub fn layout(rects: &[Rect], area: Slot, gap: f32, label: f32) -> Vec<Slot> {
    let n = rects.len();
    if n == 0 || area.w <= 0.0 || area.h <= 0.0 {
        return Vec::new();
    }
    let real: Vec<Slot> = rects.iter().map(|&r| Slot::from_rect(r)).collect();
    let mut by_y: Vec<usize> = (0..n).collect();
    by_y.sort_by(|&a, &b| {
        let (ax, ay) = real[a].center();
        let (bx, by) = real[b].center();
        ay.total_cmp(&by).then(ax.total_cmp(&bx)).then(a.cmp(&b))
    });

    let mut best: Option<(f32, Vec<Vec<usize>>)> = None;
    for r in 1..=n {
        let rows = split_rows(&by_y, r, &real);
        let s = row_scale(&rows, &real, area, gap, label);
        // À échelle égale, le moins de rangées (`>` strict).
        if best.as_ref().is_none_or(|(b, _)| s > *b + 1e-4) {
            best = Some((s, rows));
        }
    }
    let Some((s, rows)) = best else {
        return Vec::new();
    };

    let row_h: Vec<f32> = rows
        .iter()
        .map(|row| row.iter().map(|&i| real[i].h * s).fold(0.0, f32::max))
        .collect();
    let total_h = row_h.iter().sum::<f32>()
        + label * rows.len() as f32
        + gap * rows.len().saturating_sub(1) as f32;
    let mut y = area.y + ((area.h - total_h) / 2.0).max(0.0);
    let mut out = vec![Slot::default(); n];
    for (row, &rh) in rows.iter().zip(&row_h) {
        let row_w = row.iter().map(|&i| real[i].w * s).sum::<f32>()
            + gap * row.len().saturating_sub(1) as f32;
        let mut x = area.x + ((area.w - row_w) / 2.0).max(0.0);
        for &i in row {
            let (w, h) = (real[i].w * s, real[i].h * s);
            out[i] = Slot::new(x, y + (rh - h) / 2.0, w, h);
            x += w + gap;
        }
        y += rh + label + gap;
    }
    out
}

/// `r` rangées consécutives de l'ordre vertical, de tailles aussi égales que
/// possible (les premières prennent le reste), chacune triée de gauche à
/// droite.
fn split_rows(by_y: &[usize], r: usize, real: &[Slot]) -> Vec<Vec<usize>> {
    let n = by_y.len();
    let (base, extra) = (n / r, n % r);
    let mut rows = Vec::with_capacity(r);
    let mut at = 0;
    for k in 0..r {
        let len = base + usize::from(k < extra);
        let mut row: Vec<usize> = by_y[at..at + len].to_vec();
        row.sort_by(|&a, &b| {
            real[a]
                .center()
                .0
                .total_cmp(&real[b].center().0)
                .then(a.cmp(&b))
        });
        rows.push(row);
        at += len;
    }
    rows
}

/// Échelle commune qui fait tenir les rangées dans `area` (≤ 1).
fn row_scale(rows: &[Vec<usize>], real: &[Slot], area: Slot, gap: f32, label: f32) -> f32 {
    let r = rows.len() as f32;
    let avail_h = area.h - gap * (r - 1.0) - label * r;
    let sum_h: f32 = rows
        .iter()
        .map(|row| row.iter().map(|&i| real[i].h).fold(0.0, f32::max))
        .sum();
    let mut s = (avail_h / sum_h).min(1.0);
    for row in rows {
        let avail_w = area.w - gap * (row.len() as f32 - 1.0);
        let sum_w: f32 = row.iter().map(|&i| real[i].w).sum();
        s = s.min(avail_w / sum_w);
    }
    s.max(1e-3)
}

/// Fenêtres qui répondent à la frappe, dans l'ordre d'entrée : chaque mot
/// tapé se trouve dans le titre ou dans l'application, sans casse ni accents
/// (pas de recherche floue : « rust » ne doit pas trouver « hyprdesk — Visual
/// Studio »). Requête vide : toutes.
pub fn filter(wins: &[Win], query: &str) -> Vec<usize> {
    let fold = |s: &str| -> String { s.chars().map(crate::search::fold).collect() };
    let words: Vec<String> = query.split_whitespace().map(fold).collect();
    (0..wins.len())
        .filter(|&i| {
            let hay = fold(&format!("{} {}", wins[i].title, wins[i].class));
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// Direction d'une flèche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// Vignette voisine de `from` dans la direction : centre le plus proche dans
/// le demi-plan visé, l'écart de travers comptant double (une flèche à droite
/// reste dans la rangée tant qu'elle peut). `None` au bord.
pub fn neighbour(slots: &[Slot], from: usize, dir: Dir) -> Option<usize> {
    let (fx, fy) = slots.get(from)?.center();
    slots
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != from)
        .filter_map(|(i, s)| {
            let (x, y) = s.center();
            let (along, across) = match dir {
                Dir::Right => (x - fx, y - fy),
                Dir::Left => (fx - x, y - fy),
                Dir::Down => (y - fy, x - fx),
                Dir::Up => (fy - y, x - fx),
            };
            (along > 1.0).then_some((i, along + 2.0 * across.abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Échelle de capture de `grim` (rapport à la taille logique de la fenêtre)
/// pour remplir une vignette de `slot` points sur un écran d'échelle `out` :
/// pas plus de pixels que la vignette n'en montre, jamais plus que l'écran.
pub fn capture_scale(rect: Rect, slot: Slot, out: f32) -> f32 {
    let out = if out.is_finite() && out > 0.0 {
        out
    } else {
        1.0
    };
    let (w, h) = (rect.2.max(1) as f32, rect.3.max(1) as f32);
    (slot.w * out / w).min(slot.h * out / h).clamp(0.05, out)
}

/// Arguments de `grim` pour capturer une fenêtre (PNG sur la sortie
/// standard). `None` sans identifiant de toplevel.
pub fn capture_args(stable_id: &str, scale: f32) -> Option<Vec<String>> {
    let id = stable_id.trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(vec![
        "-s".into(),
        format!("{scale:.3}"),
        "-T".into(),
        id.into(),
        "-".into(),
    ])
}

/// Au plus tant de captures à l'ouverture, les fenêtres les plus récemment
/// actives d'abord : les autres gardent leur icône. Borne le coût d'un espace
/// très chargé (une capture : quelques dizaines de millisecondes).
pub const MAX_SHOTS: usize = 24;

/// Captures à lancer à l'ouverture : pour les vignettes placées `(indice dans
/// wins, place)`, dans l'ordre du dernier focus, au plus [`MAX_SHOTS`], l'indice
/// et les arguments de `grim`, à l'échelle de la place sur un écran d'échelle
/// `out`. Une fenêtre sans identifiant de toplevel n'en a pas (icône seule).
pub fn capture_plan(wins: &[Win], placed: &[(usize, Slot)], out: f32) -> Vec<(usize, Vec<String>)> {
    let mut order: Vec<(usize, Slot)> = placed
        .iter()
        .copied()
        .filter(|&(i, _)| i < wins.len())
        .collect();
    order.sort_by_key(|&(i, _)| (wins[i].focus, i));
    order.dedup_by_key(|p| p.0);
    order
        .into_iter()
        .filter_map(|(i, slot)| {
            let w = &wins[i];
            capture_args(&w.stable_id, capture_scale(w.rect, slot, out)).map(|a| (i, a))
        })
        .take(MAX_SHOTS)
        .collect()
}

/// Ce que l'Exposé annonce sans `grim` : les vignettes restent des icônes,
/// jamais un échec muet.
pub fn missing_note(present: impl Fn(&str) -> bool) -> Option<String> {
    (!present("grim")).then(|| {
        crate::i18n::tr("Aperçus des fenêtres indisponibles : installer grim.").to_string()
    })
}

/// Rectangle entre `a` (t = 0) et `b` (t = 1).
pub fn lerp(a: Slot, b: Slot, t: f32) -> Slot {
    let t = t.clamp(0.0, 1.0);
    let m = |p: f32, q: f32| p + (q - p) * t;
    Slot::new(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w), m(a.h, b.h))
}

/// Rectangle réel d'une fenêtre ramené dans la surface de l'écran (origine
/// `origin`, coordonnées globales logiques) : départ du mouvement d'entrée.
pub fn on_surface(r: Rect, origin: (i32, i32)) -> Slot {
    Slot::new(
        (r.0 - origin.0) as f32,
        (r.1 - origin.1) as f32,
        r.2.max(1) as f32,
        r.3.max(1) as f32,
    )
}

/// Ordre des espaces : numériques d'abord (par numéro), puis nommés (par nom).
fn ws_key(name: &str) -> (u8, i64, String) {
    match name.parse::<i64>() {
        Ok(n) => (0, n, String::new()),
        Err(_) => (1, 0, name.to_string()),
    }
}

/// Mode « tous les espaces » : les fenêtres groupées par espace, espaces dans
/// l'ordre (numéros puis noms), fenêtres dans l'ordre d'entrée.
pub fn sections(wins: &[Win]) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, w) in wins.iter().enumerate() {
        match out.iter_mut().find(|(n, _)| *n == w.workspace) {
            Some((_, l)) => l.push(i),
            None => out.push((w.workspace.clone(), vec![i])),
        }
    }
    out.sort_by_key(|(n, _)| ws_key(n));
    out
}

/// Bandes horizontales des sections dans `area` : un titre de `header` points
/// en tête de chacune, hauteur selon le nombre de rangées probable (√n
/// arrondi au-dessus), `gap` entre bandes. Rend la zone des vignettes de
/// chaque bande (sous son titre).
pub fn bands(area: Slot, counts: &[usize], header: f32, gap: f32) -> Vec<Slot> {
    if counts.is_empty() {
        return Vec::new();
    }
    let weight = |n: usize| (n.max(1) as f32).sqrt().ceil();
    let total: f32 = counts.iter().map(|&n| weight(n)).sum();
    let k = counts.len() as f32;
    let free = (area.h - gap * (k - 1.0) - header * k).max(0.0);
    let mut y = area.y;
    counts
        .iter()
        .map(|&n| {
            let h = free * weight(n) / total;
            let s = Slot::new(area.x, y + header, area.w, h);
            y += header + h + gap;
            s
        })
        .collect()
}

/// Rangée des espaces en haut de l'Exposé : `n` petites cartes de proportion
/// `aspect` (largeur / hauteur de l'écran), au plus `max_w` de large, centrées
/// dans la largeur `area_w` à partir de `top`.
pub fn strip(area_w: f32, top: f32, n: usize, max_w: f32, aspect: f32, gap: f32) -> Vec<Slot> {
    if n == 0 || area_w <= 0.0 {
        return Vec::new();
    }
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        16.0 / 9.0
    };
    let w = ((area_w - gap * (n as f32 - 1.0)) / n as f32)
        .min(max_w)
        .max(1.0);
    let h = w / aspect;
    let row_w = w * n as f32 + gap * (n as f32 - 1.0);
    let x0 = ((area_w - row_w) / 2.0).max(0.0);
    (0..n)
        .map(|i| Slot::new(x0 + i as f32 * (w + gap), top, w, h))
        .collect()
}

/// Espaces de la rangée du haut : `(nom, écran)` de Hyprland, ceux de l'écran
/// `monitor`, hors spéciaux, dans l'ordre (numéros puis noms), sans doublon.
/// L'espace montré y figure même s'il n'est pas encore lu.
pub fn strip_spaces<'a>(
    spaces: impl IntoIterator<Item = (&'a str, &'a str)>,
    monitor: &str,
    shown: Option<&str>,
) -> Vec<String> {
    let mut out: Vec<String> = spaces
        .into_iter()
        .filter(|&(name, mon)| mon == monitor && !name.is_empty() && !name.starts_with("special:"))
        .map(|(name, _)| name.to_string())
        .chain(
            shown
                .filter(|s| !s.is_empty() && !s.starts_with("special:"))
                .map(str::to_string),
        )
        .collect();
    out.sort_by_key(|n| ws_key(n));
    out.dedup();
    out
}

/// Espace visé par le dépôt, en `(x, y)`, d'une fenêtre de l'espace `from`
/// sur la rangée des espaces (`slots` et `names` dans le même ordre) : aucun
/// hors des cartes, ni sur son propre espace.
pub fn drop_target(slots: &[Slot], names: &[String], from: &str, x: f32, y: f32) -> Option<String> {
    hit(slots, x, y)
        .and_then(|k| names.get(k))
        .filter(|n| n.as_str() != from)
        .cloned()
}

/// Place sous le point (vignette visée par un clic, espace visé par un dépôt).
pub fn hit(slots: &[Slot], x: f32, y: f32) -> Option<usize> {
    slots.iter().position(|s| s.contains(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn win(title: &str, class: &str, ws: &str, rect: Rect) -> Win {
        Win {
            address: format!("0x{title}"),
            stable_id: String::new(),
            class: class.into(),
            title: title.into(),
            workspace: ws.into(),
            monitor: 0,
            rect,
            focus: 0,
        }
    }

    fn no_overlap(slots: &[Slot]) -> bool {
        slots
            .iter()
            .enumerate()
            .all(|(i, a)| slots[i + 1..].iter().all(|b| !a.overlaps(b)))
    }

    fn inside(slots: &[Slot], area: Slot) -> bool {
        let e = 0.01;
        slots.iter().all(|s| {
            s.x >= area.x - e
                && s.y >= area.y - e
                && s.x + s.w <= area.x + area.w + e
                && s.y + s.h <= area.y + area.h + e
        })
    }

    #[test]
    fn lecture_des_fenetres() {
        let v = json!([
            {"address":"0x2","stableId":"18000090","class":"kitty","title":"t","workspace":{"name":"1"},
             "monitor":1,"at":[10,20],"size":[300,200],"focusHistoryID":1,"mapped":true,"hidden":false},
            {"address":"0x1","class":"","initialClass":"firefox","title":"f","workspace":{"name":"2"},
             "at":[0,0],"size":[800,600],"focusHistoryID":0},
            {"address":"0x3","class":"x","title":"rangée","workspace":{"name":"special:hyprdesk"},"focusHistoryID":2},
            {"address":"0x4","class":"y","title":"masquée","workspace":{"name":"3"},"focusHistoryID":3,"hidden":true},
            {"address":"0x5","class":"z","title":"non mappée","workspace":{"name":"3"},"focusHistoryID":4,"mapped":false}
        ]);
        let l = parse(&v);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].address, "0x1");
        assert_eq!(l[0].class, "firefox", "classe vide : la classe initiale");
        assert_eq!(l[0].stable_id, "", "sans stableId : vide (icône seule)");
        assert_eq!(l[0].monitor, -1);
        assert_eq!(l[1].stable_id, "18000090");
        assert_eq!(l[1].rect, (10, 20, 300, 200));
        assert_eq!(l[1].monitor, 1);
        assert!(parse(&json!({})).is_empty());
    }

    #[test]
    fn nom_affiche() {
        assert_eq!(win("Doc", "gedit", "1", (0, 0, 1, 1)).label(), "Doc");
        assert_eq!(win(" ", "gedit", "1", (0, 0, 1, 1)).label(), "gedit");
    }

    #[test]
    fn disposition_vide_ou_zone_nulle() {
        assert!(layout(&[], Slot::new(0.0, 0.0, 100.0, 100.0), 10.0, 20.0).is_empty());
        assert!(
            layout(
                &[(0, 0, 10, 10)],
                Slot::new(0.0, 0.0, 0.0, 100.0),
                10.0,
                20.0
            )
            .is_empty()
        );
    }

    #[test]
    fn une_fenetre_petite_garde_sa_taille_et_se_centre() {
        let area = Slot::new(0.0, 0.0, 1000.0, 800.0);
        let s = layout(&[(500, 500, 200, 100)], area, 20.0, 30.0);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].w, s[0].h), (200.0, 100.0), "jamais agrandie");
        assert_eq!(s[0].x, 400.0);
        // Bloc vignette + titre centré : (800 - 130) / 2.
        assert_eq!(s[0].y, 335.0);
    }

    #[test]
    fn fenetres_pleines_tiennent_sans_recouvrement() {
        // Sept fenêtres plein écran superposées (le cas qui motive l'Exposé).
        let rects = vec![(0, 0, 2560, 1440); 7];
        let area = Slot::new(40.0, 120.0, 2480.0, 1200.0);
        let s = layout(&rects, area, 24.0, 36.0);
        assert_eq!(s.len(), 7);
        assert!(no_overlap(&s), "{s:?}");
        assert!(inside(&s, area), "{s:?}");
        for x in &s {
            assert!(
                (x.w / x.h - 2560.0 / 1440.0).abs() < 0.01,
                "proportions gardées"
            );
        }
        // Plusieurs rangées : un seul rang les rendrait minuscules.
        let rows: std::collections::BTreeSet<i32> = s.iter().map(|x| x.y as i32).collect();
        assert!(rows.len() >= 2, "{rows:?}");
    }

    #[test]
    fn les_titres_tiennent_sous_la_derniere_rangee() {
        let rects = vec![(0, 0, 1920, 1080); 4];
        let area = Slot::new(0.0, 0.0, 1920.0, 1080.0);
        let label = 40.0;
        let s = layout(&rects, area, 20.0, label);
        let bottom = s.iter().map(|x| x.y + x.h).fold(0.0, f32::max);
        assert!(bottom + label <= area.y + area.h + 0.01, "{bottom}");
    }

    #[test]
    fn l_ordre_de_l_ecran_est_garde() {
        // Deux fenêtres côte à côte : la gauche reste à gauche.
        let rects = [(1000, 0, 900, 1000), (0, 0, 900, 1000)];
        let s = layout(&rects, Slot::new(0.0, 0.0, 1920.0, 1080.0), 20.0, 30.0);
        assert!(s[1].x < s[0].x);
        // Deux fenêtres l'une sur l'autre, larges : la haute reste en haut.
        let rects = [(0, 600, 1900, 500), (0, 0, 1900, 500)];
        let s = layout(&rects, Slot::new(0.0, 0.0, 1920.0, 1080.0), 20.0, 30.0);
        assert!(s[1].y < s[0].y);
        assert!(no_overlap(&s));
    }

    #[test]
    fn tailles_extremes() {
        // Très large et très haute, avec une taille nulle (bornée à 1).
        let rects = [
            (0, 0, 5000, 80),
            (0, 0, 60, 3000),
            (0, 0, 0, 0),
            (100, 100, 800, 600),
        ];
        let area = Slot::new(0.0, 0.0, 1600.0, 900.0);
        let s = layout(&rects, area, 16.0, 32.0);
        assert_eq!(s.len(), 4);
        assert!(no_overlap(&s), "{s:?}");
        assert!(inside(&s, area), "{s:?}");
        assert!(s.iter().all(|x| x.w > 0.0 && x.h > 0.0));
    }

    #[test]
    fn vingt_fenetres() {
        let rects: Vec<Rect> = (0..20)
            .map(|i| (i * 37 % 1500, i * 53 % 900, 640 + i * 10, 480))
            .collect();
        let area = Slot::new(0.0, 100.0, 1920.0, 900.0);
        let s = layout(&rects, area, 12.0, 28.0);
        assert_eq!(s.len(), 20);
        assert!(no_overlap(&s));
        assert!(inside(&s, area));
    }

    #[test]
    fn filtre_titre_ou_application() {
        let l = vec![
            win("Écran de démarrage", "kitty", "1", (0, 0, 1, 1)),
            win("Mail", "thunderbird", "1", (0, 0, 1, 1)),
            win("notes.md", "code", "1", (0, 0, 1, 1)),
        ];
        assert_eq!(filter(&l, ""), vec![0, 1, 2]);
        assert_eq!(filter(&l, "  "), vec![0, 1, 2]);
        assert_eq!(filter(&l, "ecran"), vec![0], "sans accents ni casse");
        assert_eq!(filter(&l, "thund"), vec![1], "par l'application");
        assert_eq!(filter(&l, "MD"), vec![2]);
        assert!(filter(&l, "zzz").is_empty());
        assert_eq!(filter(&l, "mail thunder"), vec![1], "chaque mot");
        assert!(filter(&l, "mail kitty").is_empty());
        // Pas de recherche floue : les lettres dans l'ordre ne suffisent pas.
        assert!(filter(&l, "nmd").is_empty());
    }

    #[test]
    fn voisin_au_clavier() {
        // Grille 2 × 2 + une vignette seule en bas.
        let s = [
            Slot::new(0.0, 0.0, 100.0, 100.0),
            Slot::new(200.0, 0.0, 100.0, 100.0),
            Slot::new(0.0, 200.0, 100.0, 100.0),
            Slot::new(200.0, 200.0, 100.0, 100.0),
            Slot::new(100.0, 400.0, 100.0, 100.0),
        ];
        assert_eq!(neighbour(&s, 0, Dir::Right), Some(1));
        assert_eq!(neighbour(&s, 1, Dir::Left), Some(0));
        assert_eq!(neighbour(&s, 0, Dir::Down), Some(2));
        assert_eq!(neighbour(&s, 3, Dir::Up), Some(1));
        assert_eq!(neighbour(&s, 1, Dir::Right), None, "bord");
        assert_eq!(neighbour(&s, 0, Dir::Up), None);
        assert!(matches!(neighbour(&s, 2, Dir::Down), Some(4)));
        assert_eq!(neighbour(&s, 9, Dir::Down), None, "hors liste");
        assert_eq!(neighbour(&s[..1], 0, Dir::Right), None);
    }

    #[test]
    fn echelle_de_capture() {
        let slot = Slot::new(0.0, 0.0, 400.0, 225.0);
        // Fenêtre 1600 × 900 en vignette 400 × 225 : un quart.
        assert!((capture_scale((0, 0, 1600, 900), slot, 1.0) - 0.25).abs() < 1e-6);
        // Écran à 1,6 : autant de pixels que la vignette en montre.
        assert!((capture_scale((0, 0, 1600, 900), slot, 1.6) - 0.4).abs() < 1e-6);
        // Petite fenêtre : jamais plus que l'écran.
        assert_eq!(capture_scale((0, 0, 100, 50), slot, 1.0), 1.0);
        assert_eq!(capture_scale((0, 0, 100, 50), slot, 2.0), 2.0);
        // Énorme fenêtre : plancher ; échelle d'écran invalide : 1.
        assert_eq!(capture_scale((0, 0, 100_000, 100_000), slot, 1.0), 0.05);
        assert_eq!(capture_scale((0, 0, 100, 50), slot, f32::NAN), 1.0);
    }

    #[test]
    fn commande_de_capture() {
        assert_eq!(
            capture_args("18000090", 0.25).unwrap(),
            ["-s", "0.250", "-T", "18000090", "-"]
        );
        assert!(
            capture_args("", 1.0).is_none(),
            "sans identifiant : icône seule"
        );
        assert!(
            capture_args("18 -o x", 1.0).is_none(),
            "identifiant douteux refusé"
        );
    }

    #[test]
    fn plan_des_captures() {
        let mut a = win("A", "kitty", "1", (0, 0, 1600, 900));
        a.stable_id = "1a".into();
        a.focus = 2;
        let mut b = win("B", "kitty", "1", (0, 0, 800, 900));
        b.stable_id = "1b".into();
        b.focus = 0;
        let c = win("C", "kitty", "1", (0, 0, 800, 900)); // sans identifiant
        let wins = vec![a, b, c];
        let slot = Slot::new(0.0, 0.0, 400.0, 225.0);
        let placed = vec![(0, slot), (1, slot), (2, slot), (9, slot)];
        let plan = capture_plan(&wins, &placed, 2.0);
        let order: Vec<usize> = plan.iter().map(|(i, _)| *i).collect();
        assert_eq!(order, [1, 0], "ordre du focus, sans identifiant : rien");
        // 400 points × 2 (écran HiDPI) / 1600 : un demi.
        assert_eq!(plan[1].1, ["-s", "0.500", "-T", "1a", "-"]);
        // Borne : pas plus de MAX_SHOTS captures.
        let many: Vec<Win> = (0..MAX_SHOTS + 5)
            .map(|k| {
                let mut w = win("W", "kitty", "1", (0, 0, 800, 600));
                w.stable_id = format!("{k:x}");
                w.focus = k as i64;
                w
            })
            .collect();
        let placed: Vec<(usize, Slot)> = (0..many.len()).map(|i| (i, slot)).collect();
        let plan = capture_plan(&many, &placed, 1.0);
        assert_eq!(plan.len(), MAX_SHOTS);
        assert_eq!(plan[0].0, 0, "les plus récemment actives d'abord");
        assert!(capture_plan(&many, &[], 1.0).is_empty());
    }

    #[test]
    fn rangee_des_espaces_et_depot() {
        let spaces = [
            ("3", "DP-1"),
            ("special:magic", "DP-1"),
            ("1", "DP-1"),
            ("notes", "DP-1"),
            ("2", "HDMI-A-1"),
            ("10", "DP-1"),
        ];
        let names = strip_spaces(spaces, "DP-1", Some("4"));
        assert_eq!(
            names,
            ["1", "3", "4", "10", "notes"],
            "écran seul, ordonnés"
        );
        assert_eq!(
            strip_spaces(spaces, "DP-1", Some("1")).len(),
            4,
            "sans doublon"
        );
        assert!(strip_spaces([], "DP-1", None).is_empty());
        let slots = strip(1000.0, 10.0, names.len(), 120.0, 1.6, 12.0);
        let (cx, cy) = slots[1].center();
        assert_eq!(
            drop_target(&slots, &names, "1", cx, cy).as_deref(),
            Some("3")
        );
        assert_eq!(drop_target(&slots, &names, "3", cx, cy), None, "son espace");
        assert_eq!(
            drop_target(&slots, &names, "1", cx, 500.0),
            None,
            "hors rangée"
        );
    }

    #[test]
    fn grim_absent_annonce() {
        assert!(missing_note(|_| false).unwrap().contains("grim"));
        assert!(missing_note(|_| true).is_none());
    }

    #[test]
    fn mouvement() {
        let a = Slot::new(0.0, 0.0, 100.0, 100.0);
        let b = Slot::new(100.0, 50.0, 50.0, 20.0);
        assert_eq!(lerp(a, b, 0.0), a);
        assert_eq!(lerp(a, b, 1.0), b);
        assert_eq!(lerp(a, b, 2.0), b, "borné");
        assert_eq!(lerp(a, b, 0.5), Slot::new(50.0, 25.0, 75.0, 60.0));
        assert_eq!(
            on_surface((2660, 140, 800, 600), (2560, 0)),
            Slot::new(100.0, 140.0, 800.0, 600.0)
        );
    }

    #[test]
    fn sections_par_espace() {
        let l = vec![
            win("a", "k", "10", (0, 0, 1, 1)),
            win("b", "k", "2", (0, 0, 1, 1)),
            win("c", "k", "code", (0, 0, 1, 1)),
            win("d", "k", "2", (0, 0, 1, 1)),
        ];
        let s = sections(&l);
        let names: Vec<&str> = s.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["2", "10", "code"],
            "numéros dans l'ordre, puis les noms"
        );
        assert_eq!(s[0].1, vec![1, 3]);
        assert!(sections(&[]).is_empty());
    }

    #[test]
    fn bandes_des_sections() {
        let area = Slot::new(0.0, 100.0, 1000.0, 900.0);
        let b = bands(area, &[1, 9], 30.0, 20.0);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].y, 130.0, "sous son titre");
        // 9 fenêtres (3 rangées) : trois fois la bande d'une seule.
        assert!((b[1].h - 3.0 * b[0].h).abs() < 0.01);
        let bottom = b[1].y + b[1].h;
        assert!((bottom - (area.y + area.h)).abs() < 0.01, "{bottom}");
        assert!(!b[0].overlaps(&b[1]));
        assert!(bands(area, &[], 30.0, 20.0).is_empty());
    }

    #[test]
    fn rangee_des_espaces() {
        let s = strip(1000.0, 20.0, 3, 200.0, 2.0, 10.0);
        assert_eq!(s.len(), 3);
        assert_eq!((s[0].w, s[0].h, s[0].y), (200.0, 100.0, 20.0));
        // Centrée : 3 × 200 + 2 × 10 = 620 → marge 190.
        assert_eq!(s[0].x, 190.0);
        assert_eq!(s[2].x, 610.0);
        // Beaucoup d'espaces : rétrécies pour tenir.
        let s = strip(1000.0, 0.0, 10, 200.0, 16.0 / 9.0, 10.0);
        assert!((s[9].x + s[9].w - 1000.0).abs() < 0.01);
        assert!(no_overlap(&s));
        assert!(strip(1000.0, 0.0, 0, 200.0, 2.0, 10.0).is_empty());
        assert_eq!(
            strip(100.0, 0.0, 1, 50.0, 0.0, 0.0)[0].h,
            50.0 / (16.0 / 9.0),
            "proportion invalide"
        );
    }

    #[test]
    fn place_sous_le_point() {
        let s = [
            Slot::new(0.0, 0.0, 10.0, 10.0),
            Slot::new(20.0, 0.0, 10.0, 10.0),
        ];
        assert_eq!(hit(&s, 5.0, 5.0), Some(0));
        assert_eq!(hit(&s, 25.0, 9.9), Some(1));
        assert_eq!(hit(&s, 15.0, 5.0), None);
        assert_eq!(hit(&s, 30.0, 5.0), None, "bord droit exclu");
    }
}
