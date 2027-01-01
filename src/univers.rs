//! Un écran = un rangement, un nombre de workspaces, un univers.
//!
//! L'univers dit comment les workspaces d'un écran se tiennent les uns par
//! rapport aux autres : alignés, en grille, sur un plan sans fin, ou autour
//! d'un globe. Chaque écran compte les siens à partir de 1 : ALT + 3 mène au
//! troisième de l'écran actif, sans toucher aux autres. Le plan sans fin n'en
//! a pas : ses numéros sont des lieux où la vue revient, que Kinesis dit comme
//! des workspaces.
//!
//! Kinesis seul sait le faire (`Compositeur::univers`). Pour les programmes,
//! ses workspaces gardent un numéro unique (103 : le troisième du deuxième
//! écran) ; ce qu'on montre est toujours le numéro de l'écran.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::config::General;

/// Workspaces d'un écran dont on n'a rien dit.
pub const COUNT: u32 = 4;
/// Au plus, par écran : les touches 1 à 0.
pub const MAX: u32 = 10;
/// Clé de tous les écrans dont on n'a rien dit.
pub const ANY: &str = "*";

/// La forme d'un univers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Row,
    Grid,
    Pan,
    Globe,
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Row, Shape::Grid, Shape::Pan, Shape::Globe];

    /// Nom dans la configuration et pour le compositeur.
    pub fn name(self) -> &'static str {
        match self {
            Shape::Row => "row",
            Shape::Grid => "grid",
            Shape::Pan => "pan",
            Shape::Globe => "globe",
        }
    }

    pub fn parse(s: &str) -> Option<Shape> {
        Shape::ALL.into_iter().find(|u| u.name() == s)
    }

    /// Libellé, en français : traduit à l'affichage.
    pub fn label(self) -> &'static str {
        match self {
            Shape::Row => "Aligné",
            Shape::Grid => "Grille",
            Shape::Pan => "Plan infini",
            Shape::Globe => "Globe",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Shape::Row => "côte à côte, de gauche à droite",
            Shape::Grid => "en lignes et en colonnes",
            Shape::Pan => "un seul plan sans bords, où tout flotte",
            Shape::Globe => "on en fait le tour, dans tous les sens",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Shape::Row => "hyprdesk-univers-row-symbolic",
            Shape::Grid => "hyprdesk-univers-grid-symbolic",
            Shape::Pan => "hyprdesk-univers-pan-symbolic",
            Shape::Globe => "hyprdesk-univers-globe-symbolic",
        }
    }

    /// Les fenêtres y suivent la disposition de l'écran. Sur le plan infini,
    /// tout flotte : elle n'y change rien, on ne la montre ni ne la propose.
    pub fn arranged(self) -> bool {
        self != Shape::Pan
    }
}

/// Les workspaces d'un écran. Dans les réglages, ce qui n'est pas choisi
/// reste vide ; `resolve` le complète.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Space {
    pub shape: Option<Shape>,
    pub count: Option<u32>,
}

impl Space {
    pub fn shape(self) -> Shape {
        self.shape.unwrap_or_default()
    }

    pub fn count(self) -> u32 {
        self.count.unwrap_or(COUNT).clamp(1, MAX)
    }

    /// Sur combien de colonnes ils se tiennent : le compte de Kinesis
    /// (`Univers::columns`), quand aucune règle n'en demande un autre.
    pub fn columns(self) -> u32 {
        let n = self.count();
        match self.shape() {
            Shape::Row => n,
            Shape::Globe if n <= 6 => n,
            Shape::Globe => n.div_ceil(2).max(6),
            Shape::Grid | Shape::Pan => (1..=n).find(|c| c * c >= n).unwrap_or(1),
        }
    }

    /// Ce qui est choisi ici l'emporte, le reste vient de `base`.
    fn over(self, base: Space) -> Space {
        Space {
            shape: self.shape.or(base.shape),
            count: self.count.or(base.count),
        }
    }

    fn full(self) -> Space {
        Space {
            shape: Some(self.shape()),
            count: Some(self.count()),
        }
    }
}

/// Le voisin de `now` dans `all`, en boucle.
pub fn cycle<T: PartialEq + Copy>(all: &[T], now: Option<T>, back: bool) -> Option<T> {
    let n = all.len();
    let i = now.and_then(|now| all.iter().position(|x| *x == now));
    match i {
        Some(i) => all.get((i + if back { n - 1 } else { 1 }) % n).copied(),
        None => all.first().copied(),
    }
}

/// Chaque écran compte ses workspaces : le compositeur sait le faire, et le
/// paquet « Workspaces » est en service.
pub fn on(cfg: &crate::config::Config) -> bool {
    crate::compositeur::actuel().univers() && cfg.plugin_on("workspaces")
}

/// Les workspaces de chaque écran, réglages complétés. L'ancien réglage, un
/// nombre pour tous les écrans et une liste par écran, donne les nombres tant
/// qu'on n'en a pas choisi d'autres.
pub fn resolve(g: &General, primary: Option<&str>) -> BTreeMap<String, Space> {
    let chosen = &g.tiling.screens;
    let any = chosen.get(ANY).copied().unwrap_or_default();
    let mut out: BTreeMap<String, Space> = BTreeMap::new();
    let mut old = |screen: &str, count: usize| {
        let count = u32::try_from(count).unwrap_or(MAX);
        let e = out.entry(screen.to_string()).or_default();
        e.count = Some(e.count.unwrap_or(0).max(count));
    };
    if any.count.is_none() {
        if let (Some(p), Some(n)) = (primary, g.workspaces) {
            old(p, usize::from(n));
        }
        for (screen, list) in &g.workspace_monitors_declared {
            match (screen.as_str(), primary) {
                ("primary", Some(p)) => old(p, list.len()),
                ("primary", None) => {}
                (s, _) => old(s, list.len().max(COUNT as usize)),
            }
        }
    }
    for (screen, space) in chosen.iter().filter(|(s, _)| *s != ANY) {
        let e = out.entry(screen.clone()).or_default();
        *e = space.over(*e);
    }
    for space in out.values_mut() {
        *space = space.over(any).full();
    }
    out.insert(ANY.into(), any.full());
    out
}

/// `DP-4~2` : le deuxième workspace de l'écran DP-4.
pub fn target(screen: &str, rank: u32) -> String {
    format!("{screen}~{rank}")
}

/// Écran et rang d'un `DP-4~2`.
pub fn split(target: &str) -> Option<(&str, u32)> {
    let (screen, rank) = target.rsplit_once('~')?;
    let rank = rank.parse().ok().filter(|n| *n > 0)?;
    (!screen.is_empty()).then_some((screen, rank))
}

/// Le workspace d'une ancienne règle, « 6 », là où il est maintenant : à son
/// rang dans la liste de son écran, sinon sur l'écran principal.
pub fn migrate(ws: &str, g: &General, primary: Option<&str>) -> String {
    let Some(n) = ws.parse::<u32>().ok().filter(|n| *n > 0) else {
        return ws.to_string();
    };
    for (screen, list) in &g.workspace_monitors_declared {
        let screen = match (screen.as_str(), primary) {
            ("primary", Some(p)) => p,
            ("primary", None) => continue,
            (s, _) => s,
        };
        if let Some(i) = list.iter().position(|w| w == ws) {
            return target(screen, i as u32 + 1);
        }
    }
    primary.map_or_else(|| ws.to_string(), |p| target(p, n))
}

/// Le compositeur en marche connaît les univers. Mis à jour pendant la
/// session, le bureau parle encore à l'ancien Kinesis : on le lui demande.
/// Lit le compositeur : jamais dans le fil de l'interface.
pub fn served() -> bool {
    static SERVED: OnceLock<bool> = OnceLock::new();
    if !crate::compositeur::actuel().univers() {
        return false;
    }
    if let Some(s) = SERVED.get() {
        return *s;
    }
    match hyprpanel_core::ipc::repl(
        "tostring(kinesis ~= nil and kinesis.dsp.workspace.beside ~= nil)",
    ) {
        Ok(r) => *SERVED.get_or_init(|| r.trim().trim_matches('"') == "true"),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(shape: Shape, count: u32) -> Space {
        Space {
            shape: Some(shape),
            count: Some(count),
        }
    }

    #[test]
    fn sans_reglage_quatre_alignes_partout() {
        let all = resolve(&General::default(), Some("DP-4"));
        assert_eq!(all[ANY], space(Shape::Row, 4));
        assert!(all.values().all(|s| s.shape.is_some() && s.count.is_some()));
    }

    #[test]
    fn les_anciens_reglages_donnent_les_nombres() {
        let mut g = General {
            workspaces: Some(6),
            ..Default::default()
        };
        let list = |l: &[&str]| l.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        g.workspace_monitors_declared
            .insert("DP-5".into(), list(&["7", "8", "9", "10", "11"]));
        let all = resolve(&g, Some("DP-4"));
        assert_eq!(all["DP-4"], space(Shape::Row, 6));
        assert_eq!(all["DP-5"], space(Shape::Row, 5));
        assert_eq!(all[ANY], space(Shape::Row, 4));
        // Les règles des applications suivent.
        assert_eq!(migrate("8", &g, Some("DP-4")), "DP-5~2");
        assert_eq!(migrate("3", &g, Some("DP-4")), "DP-4~3");
        assert_eq!(migrate("DP-5~3", &g, Some("DP-4")), "DP-5~3");
        assert_eq!(migrate("name:web", &g, Some("DP-4")), "name:web");
        assert_eq!(migrate("3", &g, None), "3");
        // Un choix l'emporte, le reste demeure.
        g.tiling.screens.insert(
            "DP-5".into(),
            Space {
                shape: Some(Shape::Globe),
                count: None,
            },
        );
        g.tiling.screens.insert("DP-4".into(), space(Shape::Pan, 2));
        let all = resolve(&g, Some("DP-4"));
        assert_eq!(all["DP-5"], space(Shape::Globe, 5));
        assert_eq!(all["DP-4"], space(Shape::Pan, 2));
    }

    #[test]
    fn colonnes_comme_kinesis() {
        for (shape, count, columns) in [
            (Shape::Row, 5, 5),
            (Shape::Grid, 4, 2),
            (Shape::Grid, 5, 3),
            (Shape::Pan, 10, 4),
            (Shape::Globe, 6, 6),
            (Shape::Globe, 10, 6),
        ] {
            assert_eq!(space(shape, count).columns(), columns, "{shape:?} {count}");
        }
    }

    #[test]
    fn noms_et_cycles() {
        for s in Shape::ALL {
            assert_eq!(Shape::parse(s.name()), Some(s));
        }
        assert_eq!(split("DP-4~2"), Some(("DP-4", 2)));
        assert_eq!(split("DP-4"), None);
        assert_eq!(split("DP-4~0"), None);
        assert_eq!(
            cycle(&Shape::ALL, Some(Shape::Globe), false),
            Some(Shape::Row)
        );
        assert_eq!(
            cycle(&Shape::ALL, Some(Shape::Row), true),
            Some(Shape::Globe)
        );
        assert_eq!(cycle(&Shape::ALL, None, true), Some(Shape::Row));
    }
}
