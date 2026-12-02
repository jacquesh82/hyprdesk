//! Déposer un onglet sur une autre fenêtre (MLG-496) : la zone visée sous le
//! curseur, son aperçu, et la greffe de l'onglet (tous ses panneaux) sur le
//! panneau visé.

use iced::widget::pane_grid::{self, Axis, Configuration, Node, Pane};
use iced::{Point, Rectangle, Size};
use std::collections::BTreeMap;

/// Part de chaque bord d'un panneau qui le partage ; le milieu restant
/// ajoute l'onglet tel quel.
const EDGE: f32 = 0.25;

/// Bord d'un panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drop {
    /// Dans la barre : un onglet à cette place.
    Tab(usize),
    /// Au milieu d'un panneau : un onglet après le courant.
    Center(Pane),
    /// Près d'un bord : le panneau est partagé de ce côté.
    Split(Pane, Side),
}

impl Drop {
    /// Ce que fera le dépôt, écrit dans l'aperçu.
    pub fn label(self) -> &'static str {
        match self {
            Drop::Tab(_) | Drop::Center(_) => "Ajouter en onglet",
            Drop::Split(_, Side::Left) => "Partager à gauche",
            Drop::Split(_, Side::Right) => "Partager à droite",
            Drop::Split(_, Side::Top) => "Partager en haut",
            Drop::Split(_, Side::Bottom) => "Partager en bas",
        }
    }
}

/// Place des panneaux affichés dans la zone des panneaux (un panneau
/// agrandi la prend toute).
pub fn regions<T>(
    panes: &pane_grid::State<T>,
    body: Size,
    spacing: f32,
) -> BTreeMap<Pane, Rectangle> {
    match panes.maximized() {
        Some(p) => BTreeMap::from([(p, Rectangle::with_size(body))]),
        None => panes.layout().pane_regions(spacing, 50.0, body),
    }
}

/// Zone sous un point de la fenêtre (barre comprise, en haut).
pub fn zone(
    at: Point,
    bar_height: f32,
    tab_width: f32,
    tabs: usize,
    regions: &BTreeMap<Pane, Rectangle>,
) -> Option<Drop> {
    if at.y < bar_height {
        // La séparation entre deux onglets la plus proche.
        let i = (at.x / tab_width.max(1.0) + 0.5).floor().max(0.0) as usize;
        return Some(Drop::Tab(i.min(tabs)));
    }
    let p = Point::new(at.x, at.y - bar_height);
    let (pane, r) = regions.iter().find(|(_, r)| r.contains(p))?;
    let fx = (p.x - r.x) / r.width.max(1.0);
    let fy = (p.y - r.y) / r.height.max(1.0);
    let (d, edge) = [
        (fx, Side::Left),
        (1.0 - fx, Side::Right),
        (fy, Side::Top),
        (1.0 - fy, Side::Bottom),
    ]
    .into_iter()
    .min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(if d > EDGE {
        Drop::Center(*pane)
    } else {
        Drop::Split(*pane, edge)
    })
}

/// Rectangle de l'aperçu dans la zone des panneaux : la moitié que prendra
/// l'onglet, ou le panneau entier pour un onglet.
pub fn preview(drop: Drop, regions: &BTreeMap<Pane, Rectangle>) -> Option<Rectangle> {
    let (pane, edge) = match drop {
        Drop::Tab(_) => return None,
        Drop::Center(p) => (p, None),
        Drop::Split(p, e) => (p, Some(e)),
    };
    let r = *regions.get(&pane)?;
    let (w, h) = (r.width / 2.0, r.height / 2.0);
    Some(match edge {
        None => r,
        Some(Side::Left) => Rectangle { width: w, ..r },
        Some(Side::Right) => Rectangle {
            x: r.x + w,
            width: w,
            ..r
        },
        Some(Side::Top) => Rectangle { height: h, ..r },
        Some(Side::Bottom) => Rectangle {
            y: r.y + h,
            height: h,
            ..r
        },
    })
}

/// Les panneaux de `into`, dont `target` partagé côté `edge` avec tout
/// l'arbre de `from`. Les numéros de panneaux changent : la main se
/// retrouve par ce que tient le panneau.
pub fn graft<T: Clone>(
    into: &pane_grid::State<T>,
    target: Pane,
    edge: Side,
    from: &pane_grid::State<T>,
) -> Option<pane_grid::State<T>> {
    into.get(target)?;
    let mut moved = Some(tree(from, from.layout(), &mut |_, c| c)?);
    let config = tree(into, into.layout(), &mut |p, here| {
        if p != target {
            return here;
        }
        let Some(new) = moved.take() else {
            return here;
        };
        let (axis, first, second) = match edge {
            Side::Left => (Axis::Vertical, new, here),
            Side::Right => (Axis::Vertical, here, new),
            Side::Top => (Axis::Horizontal, new, here),
            Side::Bottom => (Axis::Horizontal, here, new),
        };
        Configuration::Split {
            axis,
            ratio: 0.5,
            a: Box::new(first),
            b: Box::new(second),
        }
    })?;
    Some(pane_grid::State::with_configuration(config))
}

/// L'arbre d'un `State`, chaque feuille passée par `leaf`.
fn tree<T: Clone>(
    state: &pane_grid::State<T>,
    node: &Node,
    leaf: &mut dyn FnMut(Pane, Configuration<T>) -> Configuration<T>,
) -> Option<Configuration<T>> {
    Some(match node {
        Node::Split {
            axis, ratio, a, b, ..
        } => Configuration::Split {
            axis: *axis,
            ratio: *ratio,
            a: Box::new(tree(state, a, leaf)?),
            b: Box::new(tree(state, b, leaf)?),
        },
        Node::Pane(p) => leaf(*p, Configuration::Pane(state.get(*p)?.clone())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: Size = Size::new(800.0, 600.0);

    fn one(t: u32) -> (pane_grid::State<u32>, Pane) {
        pane_grid::State::new(t)
    }

    /// Les feuilles dans l'ordre de l'arbre, avec l'axe de chaque partage.
    fn shape(s: &pane_grid::State<u32>) -> String {
        fn go(s: &pane_grid::State<u32>, n: &Node) -> String {
            match n {
                Node::Split { axis, a, b, .. } => {
                    let k = if *axis == Axis::Vertical { '|' } else { '-' };
                    format!("({}{k}{})", go(s, a), go(s, b))
                }
                Node::Pane(p) => s.get(*p).unwrap().to_string(),
            }
        }
        go(s, s.layout())
    }

    #[test]
    fn zone_by_nearest_edge() {
        let (s, p) = one(1);
        let r = regions(&s, BODY, 2.0);
        let z = |x, y| zone(Point::new(x, y), 36.0, 200.0, 3, &r);
        assert_eq!(z(10.0, 336.0), Some(Drop::Split(p, Side::Left)));
        assert_eq!(z(790.0, 336.0), Some(Drop::Split(p, Side::Right)));
        assert_eq!(z(400.0, 40.0), Some(Drop::Split(p, Side::Top)));
        assert_eq!(z(400.0, 630.0), Some(Drop::Split(p, Side::Bottom)));
        assert_eq!(z(400.0, 336.0), Some(Drop::Center(p)));
        // Barre : la séparation la plus proche, jamais au-delà du dernier.
        assert_eq!(z(90.0, 10.0), Some(Drop::Tab(0)));
        assert_eq!(z(310.0, 10.0), Some(Drop::Tab(2)));
        assert_eq!(z(780.0, 10.0), Some(Drop::Tab(3)));
    }

    #[test]
    fn preview_takes_the_half() {
        let (s, p) = one(1);
        let r = regions(&s, BODY, 2.0);
        let half = preview(Drop::Split(p, Side::Right), &r).unwrap();
        assert_eq!((half.x, half.width, half.height), (400.0, 400.0, 600.0));
        let low = preview(Drop::Split(p, Side::Bottom), &r).unwrap();
        assert_eq!((low.y, low.height), (300.0, 300.0));
        assert_eq!(preview(Drop::Tab(1), &r), None);
    }

    #[test]
    fn graft_keeps_both_trees() {
        let (mut into, a) = one(1);
        let (b, _) = into.split(Axis::Horizontal, a, 2).unwrap();
        let (mut from, c) = one(7);
        from.split(Axis::Vertical, c, 8).unwrap();
        let g = graft(&into, b, Side::Right, &from).unwrap();
        assert_eq!(shape(&g), "(1-(2|(7|8)))");
        let g = graft(&into, a, Side::Top, &from).unwrap();
        assert_eq!(shape(&g), "(((7|8)-1)-2)");
        assert_eq!(g.len(), 4);
    }

    #[test]
    fn pane_moved_within_its_tree() {
        // 1 | 2 | 3 : la poignée de 3 le pose sous 1.
        let (mut s, a) = one(1);
        let (b, _) = s.split(Axis::Vertical, a, 2).unwrap();
        let (c, _) = s.split(Axis::Vertical, b, 3).unwrap();
        s.close(c);
        let (alone, _) = one(3);
        let g = graft(&s, a, Side::Bottom, &alone).unwrap();
        assert_eq!(shape(&g), "((1-3)|2)");
    }

    #[test]
    fn graft_on_a_lost_pane_fails() {
        // Le panneau visé a été fermé entre l'aperçu et le dépôt.
        let (mut into, a) = one(1);
        let (gone, _) = into.split(Axis::Vertical, a, 2).unwrap();
        into.close(gone);
        let (from, _) = one(3);
        assert!(graft(&into, gone, Side::Left, &from).is_none());
    }
}
