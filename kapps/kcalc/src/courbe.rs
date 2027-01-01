//! Courbe d'une fonction de x : des morceaux de points, coupés là où la
//! fonction n'est pas définie ou saute (`1/x`, `tan(x)`, `floor(x)`).

use crate::analyse::Expr;
use crate::calcul::Contexte;

/// Fenêtre du graphe, en unités du repère.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fenetre {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

impl Fenetre {
    pub fn largeur(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn hauteur(&self) -> f64 {
        self.y1 - self.y0
    }
}

/// Ce que le graphe regarde : un centre, et la taille d'un pixel sur chaque
/// axe. Agrandir la fenêtre montre plus, sans déformer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vue {
    pub cx: f64,
    pub cy: f64,
    pub ux: f64,
    pub uy: f64,
}

impl Default for Vue {
    fn default() -> Self {
        Self {
            cx: 0.0,
            cy: 0.0,
            ux: 0.025,
            uy: 0.025,
        }
    }
}

/// Tailles de pixel permises.
const PIXEL: std::ops::RangeInclusive<f64> = 1e-12..=1e9;

impl Vue {
    pub fn fenetre(&self, largeur: f64, hauteur: f64) -> Fenetre {
        let (dx, dy) = (self.ux * largeur / 2.0, self.uy * hauteur / 2.0);
        Fenetre {
            x0: self.cx - dx,
            x1: self.cx + dx,
            y0: self.cy - dy,
            y1: self.cy + dy,
        }
    }

    /// Déplacée de (dx, dy) pixels (y vers le bas).
    pub fn glissee(self, dx: f64, dy: f64) -> Self {
        Self {
            cx: self.cx - dx * self.ux,
            cy: self.cy + dy * self.uy,
            ..self
        }
    }

    /// Agrandie ou réduite, axe par axe, autour de (x, y) qui ne bouge pas.
    /// Inchangée si un pixel devenait trop petit ou trop grand, ou passait
    /// sous la précision des coordonnées.
    pub fn zoomee(self, fx: f64, fy: f64, x: f64, y: f64) -> Self {
        let v = Self {
            cx: x + (self.cx - x) * fx,
            cy: y + (self.cy - y) * fy,
            ux: self.ux * fx,
            uy: self.uy * fy,
        };
        let net = |u: f64, c: f64| PIXEL.contains(&u) && u > c.abs() * 1e-13;
        if net(v.ux, v.cx) && net(v.uy, v.cy) {
            v
        } else {
            self
        }
    }
}

/// Valeur en x, `None` hors du domaine.
pub fn en(e: &Expr, x: f64, ctx: &Contexte) -> Option<f64> {
    e.valeur(&Contexte { x: Some(x), ..*ctx }).ok()
}

/// Morceaux de la courbe sur `points` abscisses régulières.
pub fn tracer(e: &Expr, f: &Fenetre, points: usize, ctx: &Contexte) -> Vec<Vec<(f64, f64)>> {
    let points = points.clamp(2, 10_000);
    let pas = f.largeur() / (points - 1) as f64;
    let mut morceaux: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut courant: Vec<(f64, f64)> = Vec::new();
    for i in 0..points {
        let x = f.x0 + pas * i as f64;
        let Some(y) = en(e, x, ctx) else {
            morceaux.extend((!courant.is_empty()).then(|| std::mem::take(&mut courant)));
            continue;
        };
        if let Some(&p) = courant.last()
            && saute(e, p, (x, y), f.hauteur(), ctx)
        {
            morceaux.push(std::mem::take(&mut courant));
        }
        courant.push((x, y));
    }
    morceaux.extend((!courant.is_empty()).then_some(courant));
    morceaux
}

/// Saut entre deux points voisins : en resserrant l'intervalle du côté du
/// plus grand écart, une fonction continue voit cet écart fondre ; un saut
/// le garde.
fn saute(e: &Expr, mut a: (f64, f64), mut b: (f64, f64), hauteur: f64, ctx: &Contexte) -> bool {
    let ecart = (b.1 - a.1).abs();
    if ecart < hauteur / 50.0 {
        return false;
    }
    for _ in 0..24 {
        let x = (a.0 + b.0) / 2.0;
        if x <= a.0 || x >= b.0 {
            break;
        }
        let Some(y) = en(e, x, ctx) else {
            return true;
        };
        if (y - a.1).abs() > (b.1 - y).abs() {
            b = (x, y);
        } else {
            a = (x, y);
        }
    }
    (b.1 - a.1).abs() > ecart / 4.0
}

/// Pas d'une graduation : 1, 2 ou 5 fois une puissance de dix, pour environ
/// `nombre` graduations sur l'étendue.
pub fn graduation(etendue: f64, nombre: f64) -> f64 {
    let brut = etendue / nombre.max(1.0);
    let base = 10f64.powf(brut.log10().floor());
    let m = brut / base;
    base * if m < 1.5 {
        1.0
    } else if m < 3.5 {
        2.0
    } else if m < 7.5 {
        5.0
    } else {
        10.0
    }
}
