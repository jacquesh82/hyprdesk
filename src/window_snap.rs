//! Ancrage des fenêtres aux bords de l'écran (MLG-633) : moitiés, quarts,
//! maximisé, taille d'avant. Rien que des calculs : l'acteur des fenêtres
//! (`windows.rs`) pose le résultat.
//!
//! Les flèches s'enchaînent comme sous Windows 11 : une moitié, puis un
//! quart ; vers le bord opposé, la fenêtre reprend sa taille d'avant.

use crate::hypr::Rect;

/// Touche d'ancrage (`hyprdesk window snap <…>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    /// Taille d'avant.
    Restore,
}

impl Key {
    pub const NAMES: &'static str = "left | right | up | down | restore";

    pub fn parse(s: &str) -> Option<Key> {
        Some(match s.trim() {
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            "restore" => Key::Restore,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Key::Left => "left",
            Key::Right => "right",
            Key::Up => "up",
            Key::Down => "down",
            Key::Restore => "restore",
        }
    }
}

/// Où est ancrée une fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// Maximisée par Hyprland : la barre de titre et ses boutons suivent.
    Max,
}

/// Ce que fait une touche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Ancrer là.
    To(Zone),
    /// Reprendre la taille et la place d'avant.
    Restore,
    /// Réduire (style Windows 11 : flèche bas sur une fenêtre ordinaire).
    Minimize,
    /// Rien de plus dans cette direction.
    Stay,
}

/// L'effet d'une touche selon la zone en cours (`None` : fenêtre ordinaire).
/// `minimize` : la flèche bas finit par réduire la fenêtre.
pub fn step(from: Option<Zone>, key: Key, minimize: bool) -> Step {
    use Key::*;
    use Zone as Z;
    let bottom = if minimize { Step::Minimize } else { Step::Stay };
    match (from, key) {
        (None, Restore) => Step::Stay,
        (Some(_), Restore) => Step::Restore,

        (None | Some(Z::Max), Left) => Step::To(Z::Left),
        (None | Some(Z::Max), Right) => Step::To(Z::Right),
        (Some(Z::Right), Left) | (Some(Z::Left), Right) => Step::Restore,
        (Some(Z::TopRight), Left) => Step::To(Z::TopLeft),
        (Some(Z::TopLeft), Right) => Step::To(Z::TopRight),
        (Some(Z::BottomRight), Left) => Step::To(Z::BottomLeft),
        (Some(Z::BottomLeft), Right) => Step::To(Z::BottomRight),
        (Some(Z::Left | Z::TopLeft | Z::BottomLeft), Left) => Step::Stay,
        (Some(Z::Right | Z::TopRight | Z::BottomRight), Right) => Step::Stay,

        (None, Up) => Step::To(Z::Max),
        (Some(Z::Left), Up) => Step::To(Z::TopLeft),
        (Some(Z::Right), Up) => Step::To(Z::TopRight),
        (Some(Z::TopLeft | Z::TopRight), Up) => Step::To(Z::Max),
        (Some(Z::BottomLeft), Up) => Step::To(Z::Left),
        (Some(Z::BottomRight), Up) => Step::To(Z::Right),
        (Some(Z::Max), Up) => Step::Stay,

        (None, Down) => bottom,
        (Some(Z::Max), Down) => Step::Restore,
        (Some(Z::Left), Down) => Step::To(Z::BottomLeft),
        (Some(Z::Right), Down) => Step::To(Z::BottomRight),
        (Some(Z::TopLeft), Down) => Step::To(Z::Left),
        (Some(Z::TopRight), Down) => Step::To(Z::Right),
        (Some(Z::BottomLeft | Z::BottomRight), Down) => bottom,
    }
}

/// Place d'une fenêtre ancrée. `area` : zone utile de l'écran (sans la barre
/// ni le dock) ; `title` : hauteur de la barre de titre, dessinée au-dessus
/// de la fenêtre ; `border` : épaisseur du bord, dessiné autour. Rien pour
/// `Max`, que Hyprland place lui-même.
pub fn rect(zone: Zone, area: Rect, title: i32, border: i32) -> Option<Rect> {
    if zone == Zone::Max {
        return None;
    }
    let (x, y, w, h) = cell(zone, area);
    Some(under_title(
        (x + border, y + border, w - 2 * border, h - 2 * border),
        title,
    ))
}

/// Part de la zone utile que couvre une zone, barre de titre comprise.
pub fn cell(zone: Zone, area: Rect) -> Rect {
    let (x, y, w, h) = area;
    let (left, top) = (w / 2, h / 2);
    match zone {
        Zone::Left => (x, y, left, h),
        Zone::Right => (x + left, y, w - left, h),
        Zone::TopLeft => (x, y, left, top),
        Zone::TopRight => (x + left, y, w - left, top),
        Zone::BottomLeft => (x, y + top, left, h - top),
        Zone::BottomRight => (x + left, y + top, w - left, h - top),
        Zone::Max => area,
    }
}

/// Place à rendre à une fenêtre ancrée dans `area` : celle d'avant, sauf si
/// elle est sur un autre écran ; sa taille y est alors centrée.
pub fn home(before: Rect, area: Rect) -> Rect {
    let (x, y, w, h) = before;
    let (ax, ay, aw, ah) = area;
    let (cx, cy) = (x + w / 2, y + h / 2);
    if cx >= ax && cx < ax + aw && cy >= ay && cy < ay + ah {
        return before;
    }
    let (w, h) = (w.min(aw), h.min(ah));
    (ax + (aw - w) / 2, ay + (ah - h) / 2, w, h)
}

/// Distance au bord de l'écran où une fenêtre glissée s'ancre. Entre deux
/// écrans, le pointeur ne bute pas : il faut une bande, pas une ligne.
const EDGE: i32 = 12;

/// Zone que vise une fenêtre glissée à la souris : bord gauche ou droit, une
/// moitié ; près d'un coin, un quart ; bord haut, maximisée. `screen` :
/// l'écran entier ; `area` : sa zone utile (passer sur une barre du haut
/// compte comme toucher le bord).
pub fn zone_at((px, py): (i32, i32), screen: Rect, area: Rect) -> Option<Zone> {
    let (x, y, w, h) = screen;
    if px < x || py < y || px >= x + w || py >= y + h {
        return None;
    }
    let corner = h.min(w) / 5;
    let (left, right) = (px < x + EDGE, px >= x + w - EDGE);
    if left || right {
        let (top, bottom) = (py < y + corner, py >= y + h - corner);
        return Some(match (left, top, bottom) {
            (true, true, _) => Zone::TopLeft,
            (true, _, true) => Zone::BottomLeft,
            (true, ..) => Zone::Left,
            (false, true, _) => Zone::TopRight,
            (false, _, true) => Zone::BottomRight,
            (false, ..) => Zone::Right,
        });
    }
    (py < (y + EDGE).max(area.1)).then_some(Zone::Max)
}

/// Une place, une fois la barre de titre comptée dedans.
pub fn under_title((x, y, w, h): Rect, title: i32) -> Rect {
    (x, y + title, w, (h - title).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_d_avant_sur_l_ecran_d_arrivee() {
        let area = (1280, 0, 1280, 622);
        assert_eq!(home((1400, 100, 608, 294), area), (1400, 100, 608, 294));
        // Venue de l'écran de gauche : même taille, au milieu de celui-ci.
        assert_eq!(home((300, 200, 608, 294), area), (1616, 164, 608, 294));
        assert_eq!(
            home((0, 0, 1900, 1000), (3000, 0, 800, 600)),
            (3000, 0, 800, 600)
        );
    }

    #[test]
    fn zone_sous_le_pointeur() {
        // Deuxième écran, une barre de 40 en haut.
        let screen = (1920, 0, 1920, 1080);
        let area = (1920, 40, 1920, 1040);
        let at = |x, y| zone_at((x, y), screen, area);
        assert_eq!(at(1920, 540), Some(Zone::Left));
        assert_eq!(at(3839, 540), Some(Zone::Right));
        assert_eq!(at(1925, 100), Some(Zone::TopLeft));
        assert_eq!(at(3835, 1079), Some(Zone::BottomRight));
        assert_eq!(at(1920, 1000), Some(Zone::BottomLeft));
        assert_eq!(at(3839, 0), Some(Zone::TopRight));
        assert_eq!(at(2800, 0), Some(Zone::Max));
        assert_eq!(at(2800, 39), Some(Zone::Max), "au-dessus de la barre");
        // Sous la barre, au milieu, en bas : un déplacement ordinaire.
        assert_eq!(at(2800, 41), None);
        assert_eq!(at(2800, 540), None);
        assert_eq!(at(2800, 1079), None);
        // L'écran voisin.
        assert_eq!(at(1919, 540), None);
        // Sans barre, il reste une bande en haut.
        assert_eq!(zone_at((2800, 5), screen, screen), Some(Zone::Max));
    }

    const AREA: Rect = (0, 40, 1921, 1000);

    /// Les zones après une suite de touches, depuis une fenêtre ordinaire.
    fn run(keys: &[Key], minimize: bool) -> (Option<Zone>, Step) {
        let mut z = None;
        let mut last = Step::Stay;
        for k in keys {
            last = step(z, *k, minimize);
            match last {
                Step::To(t) => z = Some(t),
                Step::Restore => z = None,
                Step::Minimize | Step::Stay => {}
            }
        }
        (z, last)
    }

    #[test]
    fn enchainement_des_fleches() {
        use Key::*;
        assert_eq!(run(&[Left], true).0, Some(Zone::Left));
        assert_eq!(run(&[Left, Up], true).0, Some(Zone::TopLeft));
        assert_eq!(run(&[Left, Up, Up], true).0, Some(Zone::Max));
        assert_eq!(run(&[Left, Up, Right], true).0, Some(Zone::TopRight));
        assert_eq!(run(&[Right, Down], true).0, Some(Zone::BottomRight));
        assert_eq!(run(&[Right, Down, Up], true).0, Some(Zone::Right));
        // Vers l'autre bord : la taille d'avant, puis l'autre moitié.
        assert_eq!(run(&[Left, Right], true), (None, Step::Restore));
        assert_eq!(run(&[Left, Right, Right], true).0, Some(Zone::Right));
        // Maximisée : bas rend la taille, bas encore réduit.
        assert_eq!(run(&[Up, Down], true), (None, Step::Restore));
        assert_eq!(run(&[Up, Down, Down], true), (None, Step::Minimize));
        assert_eq!(run(&[Left, Left], true).1, Step::Stay);
        assert_eq!(run(&[Up, Restore], true), (None, Step::Restore));
        assert_eq!(run(&[Restore], true).1, Step::Stay);
    }

    /// Style macOS : la flèche bas ne réduit jamais.
    #[test]
    fn bas_sans_reduire() {
        assert_eq!(run(&[Key::Down], false).1, Step::Stay);
        assert_eq!(run(&[Key::Left, Key::Down, Key::Down], false).1, Step::Stay);
    }

    /// Les moitiés et les quarts couvrent la zone utile, sans trou ni
    /// débordement, barre de titre et bords compris.
    #[test]
    fn zones_jointives() {
        let outer = |z| {
            let (x, y, w, h) = rect(z, AREA, 34, 2).unwrap();
            (x - 2, y - 34 - 2, w + 4, h + 34 + 4)
        };
        let l = outer(Zone::Left);
        let r = outer(Zone::Right);
        assert_eq!((l.0, l.1, l.3), (0, 40, 1000));
        assert_eq!(l.0 + l.2, r.0);
        assert_eq!(r.0 + r.2, 1921);
        let (tl, bl, br) = (
            outer(Zone::TopLeft),
            outer(Zone::BottomLeft),
            outer(Zone::BottomRight),
        );
        assert_eq!(tl.1 + tl.3, bl.1);
        assert_eq!(br.1 + br.3, 1040);
        assert_eq!(rect(Zone::Max, AREA, 34, 2), None);
    }

    #[test]
    fn touches() {
        for k in [Key::Left, Key::Right, Key::Up, Key::Down, Key::Restore] {
            assert_eq!(Key::parse(k.name()), Some(k));
            assert!(Key::NAMES.contains(k.name()));
        }
        assert_eq!(Key::parse("gauche"), None);
    }
}
