//! Graphiques d'occupation d'un dossier (MLG-468) : les anneaux (un anneau
//! par niveau de sous-dossiers, chaque arc à sa part de son parent, comme
//! l'analyseur de disque de GNOME) et la carte (des rectangles emboîtés, à
//! leur surface, disposés « au plus carré »).
//!
//! L'arbre vient du parcours d'occupation (`dirstats::scan_arbre`). Une
//! couleur par sous-dossier direct, plus soutenue à chaque niveau ; la
//! liste sous le graphique reprend ces couleurs (`couleur_branche`), si
//! bien que le sens ne passe jamais par la couleur seule. Survoler montre
//! le nom et la taille ; cliquer ouvre ce dossier.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use iced::widget::canvas::{self, Frame, Path, Stroke};
use iced::{Color, Element, Font, Length, Point, Rectangle, Renderer, Size, Theme, mouse};

use crate::config::Rgba;
use crate::dirstats::{self as ds, Arbre};

/// Le rendu choisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Forme {
    #[default]
    Anneaux,
    Carte,
}

/// Anneaux montrés au plus.
pub const ANNEAUX_MAX: usize = 5;
/// Niveaux de la carte au plus.
pub const CARTE_MAX: usize = 3;
/// Un arc plus étroit (en radians) n'est pas dessiné.
const ARC_MIN: f32 = 0.006;
/// Un rectangle plus petit (en pixels de côté) n'est pas subdivisé.
const RECT_MIN: f32 = 14.0;

/// La couleur du `i`-ième sous-dossier direct au niveau `niveau` (1 : le
/// sous-dossier lui-même) : teinte tournant de l'angle d'or à partir de
/// l'accent, plus sombre à chaque niveau ; lisible sur le fond (2:1).
pub fn couleur_branche(i: usize, niveau: usize, accent: Rgba, bg: Rgba) -> Color {
    use crate::theme_engine::color as c;
    let o = c::to_oklch(accent);
    let sombre = c::to_oklch(bg).l < 0.5;
    let base = if sombre { 0.78 } else { 0.70 };
    let l = (base - 0.07 * niveau.saturating_sub(1) as f64).clamp(0.35, 0.9);
    let h = (o.h + 137.508 * i as f64).rem_euclid(360.0);
    let rgba = c::ensure_contrast(
        c::from_oklch(c::Oklch {
            l,
            c: 0.14 - 0.01 * niveau.min(4) as f64,
            h,
        }),
        bg,
        2.0,
    );
    super::color(rgba, 1.0)
}

/// Un morceau dessiné : où il est dans l'arbre et sa forme.
#[derive(Debug, Clone, PartialEq)]
pub struct Morceau {
    /// Indices des enfants, de la racine au morceau.
    pub chemin: Vec<usize>,
    pub géo: Géo,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Géo {
    /// Secteur d'anneau : angles (depuis le haut, sens horaire) et rayons.
    Secteur {
        a0: f32,
        a1: f32,
        r0: f32,
        r1: f32,
    },
    Rect(Rectangle),
}

/// Le nœud au bout de `chemin`.
pub fn au_bout<'a>(a: &'a Arbre, chemin: &[usize]) -> Option<&'a Arbre> {
    chemin.iter().try_fold(a, |n, &i| n.enfants.get(i))
}

/// Les noms de `chemin`, de la racine au nœud.
pub fn noms(a: &Arbre, chemin: &[usize]) -> Vec<String> {
    let mut n = a;
    let mut out = Vec::with_capacity(chemin.len());
    for &i in chemin {
        let Some(e) = n.enfants.get(i) else { break };
        out.push(e.name.clone());
        n = e;
    }
    out
}

/// Niveaux de sous-dossiers de l'arbre.
pub fn profondeur(a: &Arbre) -> usize {
    a.enfants
        .iter()
        .map(|e| 1 + profondeur(e))
        .max()
        .unwrap_or(0)
}

// --- Anneaux --------------------------------------------------------------

/// Centre, rayon du trou et secteurs des anneaux dans `taille`.
pub fn anneaux(a: &Arbre, taille: Size) -> (Point, f32, Vec<Morceau>) {
    let centre = Point::new(taille.width / 2.0, taille.height / 2.0);
    let r = (taille.width.min(taille.height) / 2.0 - 4.0).max(0.0);
    let niveaux = profondeur(a).min(ANNEAUX_MAX);
    let trou = r * 0.3;
    let mut out = Vec::new();
    if niveaux == 0 || a.size == 0 {
        return (centre, trou, out);
    }
    let pas = (r - trou) / niveaux as f32;
    fn suite(
        n: &Arbre,
        chemin: &mut Vec<usize>,
        a0: f32,
        a1: f32,
        (niveau, niveaux): (usize, usize),
        (trou, pas): (f32, f32),
        out: &mut Vec<Morceau>,
    ) {
        if n.size == 0 {
            return;
        }
        let mut a = a0;
        for (i, e) in n.enfants.iter().enumerate() {
            let span = (a1 - a0) * e.size as f32 / n.size as f32;
            if span >= ARC_MIN {
                chemin.push(i);
                out.push(Morceau {
                    chemin: chemin.clone(),
                    géo: Géo::Secteur {
                        a0: a,
                        a1: a + span,
                        r0: trou + pas * (niveau - 1) as f32,
                        r1: trou + pas * niveau as f32,
                    },
                });
                if niveau < niveaux {
                    suite(
                        e,
                        chemin,
                        a,
                        a + span,
                        (niveau + 1, niveaux),
                        (trou, pas),
                        out,
                    );
                }
                chemin.pop();
            }
            a += span;
        }
    }
    suite(
        a,
        &mut Vec::new(),
        0.0,
        TAU,
        (1, niveaux),
        (trou, pas),
        &mut out,
    );
    (centre, trou, out)
}

/// Le point à l'angle `a` (depuis le haut, sens horaire) et au rayon `r`.
fn polaire(c: Point, r: f32, a: f32) -> Point {
    Point::new(
        c.x + r * (a - FRAC_PI_2).cos(),
        c.y + r * (a - FRAC_PI_2).sin(),
    )
}

/// L'angle de `p` autour de `c`, depuis le haut, sens horaire, dans [0, 2π[.
fn angle(c: Point, p: Point) -> f32 {
    ((p.y - c.y).atan2(p.x - c.x) + FRAC_PI_2).rem_euclid(TAU)
}

fn secteur(c: Point, a0: f32, a1: f32, r0: f32, r1: f32) -> Path {
    Path::new(|b| {
        let pas = ((a1 - a0) / 0.03).ceil().max(1.0) as usize;
        b.move_to(polaire(c, r1, a0));
        for k in 1..=pas {
            b.line_to(polaire(c, r1, a0 + (a1 - a0) * k as f32 / pas as f32));
        }
        for k in (0..=pas).rev() {
            b.line_to(polaire(c, r0, a0 + (a1 - a0) * k as f32 / pas as f32));
        }
        b.close();
    })
}

// --- Carte ----------------------------------------------------------------

/// Pire rapport des côtés d'une rangée de surfaces `rangée` posée le long
/// d'un côté `côté`.
fn pire(rangée: &[f32], côté: f32) -> f32 {
    let s: f32 = rangée.iter().sum();
    if s <= 0.0 || côté <= 0.0 {
        return f32::INFINITY;
    }
    let (mx, mn) = rangée.iter().fold((0.0f32, f32::INFINITY), |(mx, mn), &x| {
        (mx.max(x), mn.min(x))
    });
    let c2 = côté * côté;
    ((c2 * mx) / (s * s)).max((s * s) / (c2 * mn))
}

/// Dispose des surfaces (proportionnelles à `poids`, du plus grand au plus
/// petit) dans `r`, en rangées « au plus carré » (Bruls, Huizing, van Wijk).
pub fn au_plus_carré(poids: &[f64], r: Rectangle) -> Vec<Rectangle> {
    let total: f64 = poids.iter().sum();
    let mut out = vec![Rectangle::new(r.position(), Size::ZERO); poids.len()];
    if total <= 0.0 || r.width <= 0.0 || r.height <= 0.0 {
        return out;
    }
    let k = (r.width * r.height) as f64 / total;
    let aires: Vec<f32> = poids.iter().map(|p| (p * k) as f32).collect();
    let mut reste = r;
    let mut i = 0;
    while i < aires.len() {
        let côté = reste.width.min(reste.height);
        let mut j = i + 1;
        while j < aires.len() && pire(&aires[i..=j], côté) <= pire(&aires[i..j], côté) {
            j += 1;
        }
        let rangée = &aires[i..j];
        let s: f32 = rangée.iter().sum();
        if reste.width >= reste.height {
            // Rangée verticale à gauche.
            let w = if reste.height > 0.0 {
                s / reste.height
            } else {
                0.0
            };
            let mut y = reste.y;
            for (n, a) in rangée.iter().enumerate() {
                let h = if w > 0.0 { a / w } else { 0.0 };
                out[i + n] = Rectangle::new(Point::new(reste.x, y), Size::new(w, h));
                y += h;
            }
            reste = Rectangle::new(
                Point::new(reste.x + w, reste.y),
                Size::new((reste.width - w).max(0.0), reste.height),
            );
        } else {
            // Rangée horizontale en haut.
            let h = if reste.width > 0.0 {
                s / reste.width
            } else {
                0.0
            };
            let mut x = reste.x;
            for (n, a) in rangée.iter().enumerate() {
                let w = if h > 0.0 { a / h } else { 0.0 };
                out[i + n] = Rectangle::new(Point::new(x, reste.y), Size::new(w, h));
                x += w;
            }
            reste = Rectangle::new(
                Point::new(reste.x, reste.y + h),
                Size::new(reste.width, (reste.height - h).max(0.0)),
            );
        }
        i = j;
    }
    out
}

/// Les rectangles de la carte dans `taille`, les parents avant leurs
/// enfants. Ce que le dossier garde hors de ses enfants (fichiers posés là,
/// petits dossiers) prend sa part de surface, laissée à la couleur du parent.
pub fn carte(a: &Arbre, taille: Size) -> Vec<Morceau> {
    let mut out = Vec::new();
    fn suite(
        n: &Arbre,
        r: Rectangle,
        chemin: &mut Vec<usize>,
        niveau: usize,
        out: &mut Vec<Morceau>,
    ) {
        if n.enfants.is_empty() || r.width < RECT_MIN || r.height < RECT_MIN {
            return;
        }
        let mut poids: Vec<f64> = n.enfants.iter().map(|e| e.size as f64).collect();
        poids.push(n.reste() as f64);
        let rects = au_plus_carré(&poids, r);
        for (i, e) in n.enfants.iter().enumerate() {
            let rr = rects[i];
            if rr.width < 1.0 || rr.height < 1.0 {
                continue;
            }
            chemin.push(i);
            out.push(Morceau {
                chemin: chemin.clone(),
                géo: Géo::Rect(rr),
            });
            if niveau < CARTE_MAX {
                // Un bandeau pour le nom quand il tient, puis une marge.
                let tête = if rr.width > 70.0 && rr.height > 44.0 {
                    16.0
                } else {
                    2.0
                };
                let dedans = Rectangle::new(
                    Point::new(rr.x + 2.0, rr.y + tête),
                    Size::new(rr.width - 4.0, rr.height - tête - 2.0),
                );
                suite(e, dedans, chemin, niveau + 1, out);
            }
            chemin.pop();
        }
    }
    suite(
        a,
        Rectangle::new(Point::ORIGIN, taille),
        &mut Vec::new(),
        1,
        &mut out,
    );
    out
}

// --- Le graphique ---------------------------------------------------------

/// Le graphique d'un arbre, prêt à poser.
pub struct Graphe<M> {
    pub arbre: Arc<Arbre>,
    pub forme: Forme,
    pub accent: Rgba,
    pub bg: Rgba,
    pub fg: Color,
    pub dim: Color,
    pub font: Font,
    /// Le message d'un clic : les noms de la racine au dossier cliqué.
    pub ouvrir: Box<dyn Fn(Vec<String>) -> M>,
}

/// Le morceau survolé, et où est le pointeur.
#[derive(Debug, Default)]
pub struct Survol {
    morceau: Option<usize>,
    pos: Point,
}

impl<M> Graphe<M> {
    fn morceaux(&self, taille: Size) -> (Option<(Point, f32)>, Vec<Morceau>) {
        match self.forme {
            Forme::Anneaux => {
                let (c, trou, m) = anneaux(&self.arbre, taille);
                (Some((c, trou)), m)
            }
            Forme::Carte => (None, carte(&self.arbre, taille)),
        }
    }

    /// Le morceau sous `p` : le plus profond.
    fn sous(&self, taille: Size, p: Point) -> Option<usize> {
        let (centre, m) = self.morceaux(taille);
        m.iter()
            .enumerate()
            .filter(|(_, m)| match m.géo {
                Géo::Secteur { a0, a1, r0, r1 } => {
                    let c = centre.map(|c| c.0).unwrap_or(Point::ORIGIN);
                    let r = c.distance(p);
                    let a = angle(c, p);
                    r >= r0 && r < r1 && a >= a0 && a < a1
                }
                Géo::Rect(r) => r.contains(p),
            })
            .max_by_key(|(_, m)| m.chemin.len())
            .map(|(i, _)| i)
    }

    fn couleur(&self, m: &Morceau) -> Color {
        couleur_branche(m.chemin[0], m.chemin.len(), self.accent, self.bg)
    }
}

/// Étiquettes des anneaux montrées au plus.
const ÉTIQUETTES_MAX: usize = 8;
/// Un sous-dossier direct plus étroit (en radians) n'a pas d'étiquette.
const ÉTIQUETTE_ARC_MIN: f32 = 0.22;

/// Une étiquette des anneaux : le point d'attache sur l'anneau, le côté
/// (droite : vrai) et la hauteur du texte.
#[derive(Debug, Clone, PartialEq)]
pub struct Étiquette {
    pub i: usize,
    pub attache: Point,
    pub droite: bool,
    pub y: f32,
}

/// Les étiquettes des plus gros sous-dossiers directs, sur les côtés des
/// anneaux, écartées pour ne pas se chevaucher (`écart` pixels au moins).
pub fn étiquettes(c: Point, morceaux: &[Morceau], écart: f32, hauteur: f32) -> Vec<Étiquette> {
    let mut v: Vec<Étiquette> = morceaux
        .iter()
        .filter_map(|m| match (m.chemin.as_slice(), m.géo) {
            ([i], Géo::Secteur { a0, a1, r0, r1 }) if a1 - a0 >= ÉTIQUETTE_ARC_MIN => {
                let a = (a0 + a1) / 2.0;
                let p = polaire(c, (r0 + r1) / 2.0, a);
                Some(Étiquette {
                    i: *i,
                    attache: p,
                    droite: a < std::f32::consts::PI,
                    y: p.y,
                })
            }
            _ => None,
        })
        .take(ÉTIQUETTES_MAX)
        .collect();
    // Par côté, de haut en bas, puis poussées vers le bas pour s'écarter,
    // et ramenées dans la hauteur si besoin.
    for droite in [true, false] {
        let mut côté: Vec<&mut Étiquette> = v.iter_mut().filter(|e| e.droite == droite).collect();
        côté.sort_by(|a, b| a.y.total_cmp(&b.y));
        for k in 1..côté.len() {
            let min = côté[k - 1].y + écart;
            if côté[k].y < min {
                côté[k].y = min;
            }
        }
        let bas = hauteur - écart / 2.0;
        for k in (0..côté.len()).rev() {
            let max = if k + 1 < côté.len() {
                côté[k + 1].y - écart
            } else {
                bas
            };
            if côté[k].y > max {
                côté[k].y = max;
            }
        }
    }
    v
}

impl<M> Graphe<M> {
    /// Les étiquettes dessinées : un trait de l'anneau au bord, le nom.
    fn étiquettes(&self, f: &mut Frame, c: Point, morceaux: &[Morceau], taille: Size) {
        let r = taille.width.min(taille.height) / 2.0 - 4.0;
        let marge = (taille.width / 2.0 - r - 12.0).max(0.0);
        if marge < 60.0 {
            return;
        }
        for e in étiquettes(c, morceaux, 18.0, taille.height) {
            let Some(n) = self.arbre.enfants.get(e.i) else {
                continue;
            };
            let sens = if e.droite { 1.0 } else { -1.0 };
            let coude = Point::new(c.x + sens * (r + 10.0), e.y);
            let bout = Point::new(c.x + sens * (r + 24.0), e.y);
            let ligne = Path::new(|b| {
                b.move_to(e.attache);
                b.line_to(coude);
                b.line_to(bout);
            });
            f.stroke(
                &ligne,
                Stroke::default().with_width(1.0).with_color(self.dim),
            );
            f.fill(&Path::circle(e.attache, 2.5), self.fg);
            let place = taille.width / 2.0 - r - 36.0;
            f.fill_text(canvas::Text {
                content: abrégé(&n.name, place, 12.0),
                position: Point::new(bout.x + sens * 4.0, e.y),
                max_width: f32::INFINITY,
                color: self.fg,
                size: 12.0.into(),
                font: self.font,
                align_x: if e.droite {
                    iced::alignment::Horizontal::Left.into()
                } else {
                    iced::alignment::Horizontal::Right.into()
                },
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
        }
    }
}

/// `nom` raccourci d'un « … » pour tenir dans `largeur` pixels à la taille
/// `taille` (largeur moyenne d'un caractère estimée à 0,62 de la taille).
pub fn abrégé(nom: &str, largeur: f32, taille: f32) -> String {
    let max = (largeur / (taille * 0.62)).floor().max(1.0) as usize;
    if nom.chars().count() <= max {
        nom.to_string()
    } else {
        let mut s: String = nom.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

/// Noir ou blanc, le plus lisible sur `c`.
fn encre_sur(c: Color) -> Color {
    let l = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if l > 0.5 {
        Color::from_rgb(0.08, 0.08, 0.1)
    } else {
        Color::WHITE
    }
}

impl<M> canvas::Program<M> for Graphe<M> {
    type State = Survol;

    fn update(
        &self,
        state: &mut Survol,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        match event {
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let p = cursor.position_in(bounds);
                let m = p.and_then(|p| self.sous(bounds.size(), p));
                let bouge = p.is_some_and(|p| p != state.pos) && m.is_some();
                if m != state.morceau || bouge {
                    state.morceau = m;
                    state.pos = p.unwrap_or_default();
                    return Some(canvas::Action::request_redraw());
                }
                None
            }
            canvas::Event::Mouse(mouse::Event::CursorLeft) => {
                state.morceau.take()?;
                Some(canvas::Action::request_redraw())
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let i = self.sous(bounds.size(), p)?;
                let (_, m) = self.morceaux(bounds.size());
                let noms = noms(&self.arbre, &m.get(i)?.chemin);
                Some(canvas::Action::publish((self.ouvrir)(noms)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Survol,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let fond = super::color(self.bg, 1.0);
        let (centre, morceaux) = self.morceaux(bounds.size());
        let survolé = state.morceau.and_then(|i| morceaux.get(i));
        for (i, m) in morceaux.iter().enumerate() {
            let mut c = self.couleur(m);
            if Some(i) == state.morceau {
                c = Color {
                    r: (c.r + 0.18).min(1.0),
                    g: (c.g + 0.18).min(1.0),
                    b: (c.b + 0.18).min(1.0),
                    a: 1.0,
                };
            }
            let path = match m.géo {
                Géo::Secteur { a0, a1, r0, r1 } => {
                    secteur(centre.map(|c| c.0).unwrap_or_default(), a0, a1, r0, r1)
                }
                Géo::Rect(r) => Path::rectangle(r.position(), r.size()),
            };
            f.fill(&path, c);
            f.stroke(&path, Stroke::default().with_width(1.0).with_color(fond));
            // Nom d'un rectangle de la carte quand il tient.
            if let Géo::Rect(r) = m.géo
                && r.width > 70.0
                && r.height > 18.0
                && let Some(n) = au_bout(&self.arbre, &m.chemin)
            {
                f.fill_text(canvas::Text {
                    content: abrégé(&n.name, r.width - 8.0, 11.0),
                    position: Point::new(r.x + 4.0, r.y + 2.0),
                    max_width: f32::INFINITY,
                    color: encre_sur(c),
                    size: 11.0.into(),
                    font: self.font,
                    ..Default::default()
                });
            }
        }
        if let Some((c, _)) = centre {
            self.étiquettes(&mut f, c, &morceaux, bounds.size());
        }
        let survolé_n = survolé.and_then(|m| au_bout(&self.arbre, &m.chemin));
        match (centre, self.forme) {
            (Some((c, trou)), Forme::Anneaux) => {
                // Au centre : le dossier survolé, sinon le total.
                let (nom, taille) = match survolé_n {
                    Some(n) => (n.name.clone(), n.size),
                    None => (crate::i18n::tr("Total").to_string(), self.arbre.size),
                };
                let texte = |content: String, y: f32, size: f32, color: Color| canvas::Text {
                    content,
                    position: Point::new(c.x, c.y + y),
                    max_width: trou * 1.8,
                    color,
                    size: size.into(),
                    font: self.font,
                    align_x: iced::alignment::Horizontal::Center.into(),
                    align_y: iced::alignment::Vertical::Center,
                    ..Default::default()
                };
                f.fill_text(texte(nom, -9.0, 12.0, self.dim));
                f.fill_text(texte(ds::short_size(taille), 9.0, 16.0, self.fg));
            }
            _ => {
                // Carte : une bulle près du pointeur.
                if let Some(n) = survolé_n {
                    let t = format!("{} · {}", n.name, ds::short_size(n.size));
                    let w = (t.chars().count() as f32 * 7.0 + 16.0).min(bounds.width);
                    let mut p = Point::new(state.pos.x + 14.0, state.pos.y + 14.0);
                    p.x = p.x.min(bounds.width - w).max(0.0);
                    p.y = p.y.min(bounds.height - 24.0).max(0.0);
                    let bulle = Path::rounded_rectangle(p, Size::new(w, 24.0), 6.0.into());
                    f.fill(&bulle, Color { a: 0.92, ..fond });
                    f.fill_text(canvas::Text {
                        content: t,
                        position: Point::new(p.x + 8.0, p.y + 12.0),
                        color: self.fg,
                        size: 12.0.into(),
                        font: self.font,
                        align_y: iced::alignment::Vertical::Center,
                        ..Default::default()
                    });
                }
            }
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Survol,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.morceau.is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

/// Le graphique posé à sa hauteur.
pub fn vue<'a, M: 'a>(g: Graphe<M>) -> Element<'a, M> {
    let h = match g.forme {
        Forme::Anneaux => 420.0,
        Forme::Carte => 380.0,
    };
    iced::widget::canvas(g)
        .width(Length::Fill)
        .height(Length::Fixed(h))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arbre() -> Arbre {
        let f = |name: &str, size: u64, enfants: Vec<Arbre>| Arbre {
            name: name.into(),
            size,
            enfants,
        };
        f(
            "/r",
            1000,
            vec![
                f(
                    "a",
                    600,
                    vec![
                        f("a1", 400, vec![f("a11", 100, vec![])]),
                        f("a2", 100, vec![]),
                    ],
                ),
                f("b", 300, vec![]),
            ],
        )
    }

    /// Anneaux : un anneau par niveau, chaque arc à sa part de son parent,
    /// partant du haut.
    #[test]
    fn anneaux_a_leur_part() {
        let a = arbre();
        assert_eq!(profondeur(&a), 3);
        let (c, trou, m) = anneaux(&a, Size::new(208.0, 208.0));
        assert_eq!(c, Point::new(104.0, 104.0));
        assert!((trou - 30.0).abs() < 1e-3);
        let chemins: Vec<Vec<usize>> = m.iter().map(|m| m.chemin.clone()).collect();
        assert_eq!(
            chemins,
            [vec![0], vec![0, 0], vec![0, 0, 0], vec![0, 1], vec![1]]
        );
        let Géo::Secteur { a0, a1, r0, r1 } = m[0].géo else {
            panic!()
        };
        assert!(a0.abs() < 1e-6 && (a1 - 0.6 * TAU).abs() < 1e-4);
        assert!((r0 - 30.0).abs() < 1e-3 && (r1 - (30.0 + 70.0 / 3.0)).abs() < 1e-3);
        let Géo::Secteur { a0, a1, .. } = m[1].géo else {
            panic!()
        };
        assert!(a0.abs() < 1e-6 && (a1 - 0.4 * TAU).abs() < 1e-4);
        assert_eq!(noms(&a, &m[2].chemin), ["a", "a1", "a11"]);
    }

    /// Survol : le morceau sous le pointeur, le trou et le dehors à rien.
    #[test]
    fn survol_des_anneaux() {
        let g = Graphe::<()> {
            arbre: Arc::new(arbre()),
            forme: Forme::Anneaux,
            accent: Rgba(0x7a, 0xa2, 0xf7, 255),
            bg: Rgba(0x1a, 0x1b, 0x26, 255),
            fg: Color::WHITE,
            dim: Color::WHITE,
            font: Font::DEFAULT,
            ouvrir: Box::new(|_| ()),
        };
        let t = Size::new(208.0, 208.0);
        let c = Point::new(104.0, 104.0);
        // Juste à droite du haut, premier anneau : « a ».
        let p = polaire(c, 40.0, 0.1);
        let (_, m) = g.morceaux(t);
        assert_eq!(m[g.sous(t, p).unwrap()].chemin, [0]);
        // Troisième anneau, vers 3 h : « a11 » couvre 0..0,1 tour.
        let p = polaire(c, 90.0, 0.05 * TAU);
        assert_eq!(m[g.sous(t, p).unwrap()].chemin, [0, 0, 0]);
        // À 9 h passé (0,7 tour), premier anneau : « b ».
        let p = polaire(c, 40.0, 0.7 * TAU);
        assert_eq!(m[g.sous(t, p).unwrap()].chemin, [1]);
        assert_eq!(g.sous(t, c), None);
        assert_eq!(g.sous(t, Point::new(1.0, 1.0)), None);
    }

    /// Étiquettes : les sous-dossiers directs assez larges, du bon côté,
    /// jamais à moins de l'écart l'une de l'autre.
    #[test]
    fn etiquettes_ecartees() {
        let a = arbre();
        let (c, _, m) = anneaux(&a, Size::new(208.0, 208.0));
        let e = étiquettes(c, &m, 18.0, 208.0);
        let i: Vec<usize> = e.iter().map(|e| e.i).collect();
        assert_eq!(i, [0, 1]);
        // « a » (0 à 0,6 tour) a son milieu à droite ; « b » à gauche.
        assert!(e[0].droite && !e[1].droite);
        let serrés: Vec<Morceau> = (0..6)
            .map(|k| Morceau {
                chemin: vec![k],
                géo: Géo::Secteur {
                    a0: 1.2 + 0.25 * k as f32,
                    a1: 1.45 + 0.25 * k as f32,
                    r0: 30.0,
                    r1: 50.0,
                },
            })
            .collect();
        let e = étiquettes(c, &serrés, 18.0, 208.0);
        let mut y: Vec<f32> = e.iter().filter(|e| e.droite).map(|e| e.y).collect();
        y.sort_by(f32::total_cmp);
        assert!(y.windows(2).all(|w| w[1] - w[0] >= 17.99), "{y:?}");
        assert!(y.iter().all(|y| *y <= 208.0));
    }

    /// Au plus carré : les surfaces à leur part, dans le rectangle, sans
    /// chevauchement.
    #[test]
    fn carte_au_plus_carre() {
        let r = Rectangle::new(Point::new(10.0, 20.0), Size::new(600.0, 400.0));
        let poids = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let rs = au_plus_carré(&poids, r);
        let total: f64 = poids.iter().sum();
        for (p, q) in poids.iter().zip(&rs) {
            let attendu = (p / total) as f32 * r.width * r.height;
            assert!((q.width * q.height - attendu).abs() < 1.0, "{q:?}");
            assert!(q.x >= r.x - 0.01 && q.y >= r.y - 0.01);
            assert!(q.x + q.width <= r.x + r.width + 0.01);
            assert!(q.y + q.height <= r.y + r.height + 0.01);
        }
        for (i, a) in rs.iter().enumerate() {
            for b in &rs[i + 1..] {
                let x = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
                let y = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
                assert!(x <= 0.01 || y <= 0.01, "{a:?} chevauche {b:?}");
            }
        }
        // Les rectangles restent proches du carré.
        assert!(
            rs.iter()
                .all(|q| q.width.max(q.height) / q.width.min(q.height) < 3.0)
        );
    }

    /// Carte : les parents avant leurs enfants, les enfants dans leur
    /// parent, le reste du dossier laissé de côté.
    #[test]
    fn carte_emboitee() {
        let a = arbre();
        let m = carte(&a, Size::new(600.0, 400.0));
        let chemins: Vec<Vec<usize>> = m.iter().map(|m| m.chemin.clone()).collect();
        assert_eq!(chemins[0], [0]);
        assert!(chemins.contains(&vec![0, 0, 0]) && chemins.contains(&vec![1]));
        let Géo::Rect(ra) = m[0].géo else { panic!() };
        let Géo::Rect(ra1) = m[1].géo else { panic!() };
        assert!(ra.contains(ra1.position()));
        // « a » : 600 sur 1000 de la surface.
        assert!((ra.width * ra.height - 0.6 * 240_000.0).abs() < 2.0);
    }

    #[test]
    fn noms_abreges() {
        assert_eq!(abrégé("Images", 100.0, 12.0), "Images");
        assert_eq!(abrégé("Téléchargements", 76.0, 12.0), "Télécharg…");
        assert_eq!(abrégé("abc", 1.0, 12.0), "…");
    }

    #[test]
    fn couleurs_des_branches() {
        let (accent, bg) = (Rgba(0x7a, 0xa2, 0xf7, 255), Rgba(0x1a, 0x1b, 0x26, 255));
        let a = couleur_branche(0, 1, accent, bg);
        assert_ne!(a, couleur_branche(1, 1, accent, bg));
        assert_ne!(a, couleur_branche(0, 2, accent, bg));
    }
}
