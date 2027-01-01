//! Dessin d'un [`Modèle`] 3D sans carte graphique : un tampon de profondeur,
//! des triangles éclairés point par point, le fond transparent. L'image est
//! découpée en bandes horizontales, une par fil.
//!
//! Le même dessin sert la vignette fixe (panneau d'aperçu, mosaïque) et la
//! visionneuse qu'on tourne à la souris, quel que soit le moteur d'iced.

use crate::modele::{Modèle, Opacité, Pose, Texture, V3, moins, scalaire, unitaire};
use crate::rendu::Pixels;

/// Angle de champ, sur le petit côté de l'image.
const CHAMP: f32 = 35.0_f32.to_radians();
/// Inclinaison la plus forte : juste avant la verticale.
const PENCHE_MAX: f32 = 1.55;
/// Bornes du grossissement.
const LOUPE: (f32, f32) = (0.15, 30.0);
/// Fils de dessin au plus : l'aperçu laisse de la place au reste.
const FILS_MAX: usize = 8;

/// D'où l'on regarde le modèle : on tourne autour de son centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Regard {
    /// Tour autour de la verticale, en radians.
    pub tour: f32,
    /// Au-dessus (positif) ou au-dessous de l'horizon, en radians.
    pub penche: f32,
    /// Grossissement ; 1 : le modèle entier.
    pub loupe: f32,
    /// Glissé de l'image, en parts de son petit côté, avant grossissement.
    pub glisse: [f32; 2],
}

impl Default for Regard {
    /// De trois quarts, un peu au-dessus.
    fn default() -> Self {
        Regard {
            tour: -0.6,
            penche: 0.35,
            loupe: 1.0,
            glisse: [0.0; 2],
        }
    }
}

impl Regard {
    /// Tourne comme la main fait tourner l'objet : `dx`, `dy` en parts du
    /// petit côté de l'image.
    pub fn tourner(&mut self, dx: f32, dy: f32) {
        use std::f32::consts::{PI, TAU};
        self.tour = (self.tour + dx * PI) % TAU;
        self.penche = (self.penche + dy * PI).clamp(-PENCHE_MAX, PENCHE_MAX);
    }

    /// Glisse l'image sous la main.
    pub fn glisser(&mut self, dx: f32, dy: f32) {
        let [x, y] = self.glisse;
        self.glisse = [x + dx / self.loupe, y + dy / self.loupe].map(|v| v.clamp(-1.0, 1.0));
    }

    pub fn grossir(&mut self, facteur: f32) {
        if facteur.is_finite() && facteur > 0.0 {
            self.loupe = (self.loupe * facteur).clamp(LOUPE.0, LOUPE.1);
        }
    }
}

/// La caméra d'un regard, pour une image.
struct Caméra {
    /// Lignes de la rotation scène → caméra.
    r: [V3; 3],
    centre: V3,
    distance: f32,
    /// Pixels par unité à une distance de 1.
    focale: f32,
    milieu: [f32; 2],
}

impl Caméra {
    fn new(m: &Modèle, v: &Regard, l: usize, h: usize) -> Caméra {
        let (s, c) = v.tour.sin_cos();
        let (sp, cp) = v.penche.sin_cos();
        // La focale grossit, la caméra ne bouge pas : elle n'entre jamais
        // dans le modèle, et la perspective reste celle du modèle entier.
        let distance = m.rayon / (CHAMP / 2.0).sin() * 1.03;
        let (l, h) = (l as f32, h as f32);
        let petit = l.min(h);
        // La sphère du modèle tient dans l'image ; mieux, s'il y a la place :
        // le modèle au plus large de son tour, vu du départ.
        let entier = petit / 2.0 / (CHAMP / 2.0).tan();
        let [tour, demi] = m.étendue;
        let (sd, cd) = Regard::default().penche.sin_cos();
        let devant = distance - tour * cd - demi * sd;
        let haut = tour * sd + demi * cd;
        let cadré =
            0.46 * devant * (l / tour.max(1e-6 * m.rayon)).min(h / haut.max(1e-6 * m.rayon));
        Caméra {
            r: [[c, 0.0, s], [sp * s, cp, -sp * c], [-cp * s, sp, cp * c]],
            centre: m.centre,
            distance,
            focale: entier.max(cadré) * v.loupe,
            milieu: [
                l / 2.0 + v.glisse[0] * petit * v.loupe,
                h / 2.0 + v.glisse[1] * petit * v.loupe,
            ],
        }
    }

    fn tourne(&self, v: V3) -> V3 {
        self.r.map(|l| scalaire(l, v))
    }

    /// Un point vu de la caméra : x à droite, y en haut, puis sa distance,
    /// toujours positive.
    fn voit(&self, p: V3) -> V3 {
        let [x, y, z] = self.tourne(moins(p, self.centre));
        [x, y, self.distance - z]
    }
}

/// Un triangle à l'écran.
struct Écran {
    /// Arête i : a·x + b·y + c, positive au-dedans.
    arêtes: [[f64; 3]; 3],
    /// 1 / distance de chaque coin.
    inverses: V3,
    boîte: [i32; 4],
    /// Double de l'aire, en pixels.
    aire: f32,
}

fn écran(c: &Caméra, coins: [V3; 3], l: i32, h: i32, deux_faces: bool) -> Option<Écran> {
    let inverses = coins.map(|v| 1.0 / v[2]);
    let p: [[f64; 2]; 3] = std::array::from_fn(|i| {
        let v = coins[i];
        let k = f64::from(c.focale * inverses[i]);
        [
            f64::from(c.milieu[0]) + f64::from(v[0]) * k,
            f64::from(c.milieu[1]) - f64::from(v[1]) * k,
        ]
    });
    if !p.iter().flatten().all(|x| x.is_finite()) {
        return None;
    }
    // y descend à l'écran : une face vue de devant a une aire négative.
    let aire =
        (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
    if aire == 0.0 || (aire > 0.0 && !deux_faces) {
        return None;
    }
    let arêtes = std::array::from_fn(|i| {
        let (a, b) = (p[(i + 1) % 3], p[(i + 2) % 3]);
        let (x, y) = (a[1] - b[1], b[0] - a[0]);
        [x / aire, y / aire, -(x * a[0] + y * a[1]) / aire]
    });
    let bord = |k: usize, max: i32| {
        let (a, b) = p
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
                (a.min(q[k]), b.max(q[k]))
            });
        // Les pixels dont le centre est dans la boîte.
        (
            (a - 0.5).ceil().clamp(0.0, f64::from(max)) as i32,
            ((b - 0.5).floor() + 1.0).clamp(0.0, f64::from(max)) as i32,
        )
    };
    let ((x0, x1), (y0, y1)) = (bord(0, l), bord(1, h));
    (x0 < x1 && y0 < y1).then_some(Écran {
        arêtes,
        inverses,
        boîte: [x0, y0, x1, y1],
        aire: aire.abs() as f32,
    })
}

/// sRGB → linéaire, pour chaque octet.
fn linéaire() -> &'static [f32; 256] {
    static T: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        std::array::from_fn(|i| {
            let x = i as f32 / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}

/// Linéaire → sRGB, sur 4096 pas.
fn srgb(x: f32) -> u8 {
    static T: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        (0..=4095)
            .map(|i| {
                let x = i as f32 / 4095.0;
                let y = if x <= 0.003_130_8 {
                    x * 12.92
                } else {
                    1.055 * x.powf(1.0 / 2.4) - 0.055
                };
                (y * 255.0).round() as u8
            })
            .collect()
    });
    t[(x.clamp(0.0, 1.0) * 4095.0) as usize]
}

fn posée(p: &Pose, [u, v]: [f32; 2]) -> [f32; 2] {
    let (u, v) = (u * p.échelle[0], v * p.échelle[1]);
    let (s, c) = p.rotation.sin_cos();
    [c * u + s * v + p.décalage[0], c * v - s * u + p.décalage[1]]
}

/// La couleur d'une texture (répétée), linéaire ; l'opacité telle quelle.
/// `niveau` : 0, la plus fine.
fn lue(t: &Texture, [u, v]: [f32; 2], niveau: usize) -> [f32; 4] {
    let n = &t.niveaux[niveau.min(t.niveaux.len() - 1)];
    let (l, h) = (n.largeur as usize, n.hauteur as usize);
    let place = |x: f32, n: usize| {
        let x = if x.is_finite() {
            x.rem_euclid(1.0)
        } else {
            0.0
        };
        let x = x * n as f32 - 0.5;
        let i = x.floor();
        let a = (i as i64).rem_euclid(n as i64) as usize;
        (a, (a + 1) % n, x - i)
    };
    let ((x0, x1, fx), (y0, y1, fy)) = (place(u, l), place(v, h));
    let lin = linéaire();
    let px = |x: usize, y: usize| -> [f32; 4] {
        let i = (y * l + x) * 4;
        let p = &n.rgba[i..i + 4];
        [
            lin[p[0] as usize],
            lin[p[1] as usize],
            lin[p[2] as usize],
            f32::from(p[3]) / 255.0,
        ]
    };
    let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    std::array::from_fn(|k| {
        let haut = a[k] + (b[k] - a[k]) * fx;
        let bas = c[k] + (d[k] - c[k]) * fx;
        haut + (bas - haut) * fy
    })
}

/// Une bande de l'image : couleurs prémultipliées (sRGB), profondeur.
struct Bande {
    y0: i32,
    y1: i32,
    l: i32,
    px: Vec<[u8; 4]>,
    /// 1 / distance du point montré ; 0 : rien.
    z: Vec<f32>,
}

struct Scène<'a> {
    m: &'a Modèle,
    c: Caméra,
    vus: Vec<V3>,
    l: i32,
    h: i32,
    /// Éclairage : d'où vient chaque lumière, dans le repère de la caméra.
    lumières: [(V3, f32); 2],
}

impl Scène<'_> {
    fn triangle(&self, b: &mut Bande, t: usize) {
        let (s, k) = self.m.triangles[t];
        let mat = &self.m.matières[k as usize];
        let coins = s.map(|i| self.vus[i as usize]);
        if let Some(e) = écran(&self.c, coins, self.l, self.h, mat.deux_faces) {
            self.remplir(b, &e, s, k as usize);
        }
    }

    fn remplir(&self, b: &mut Bande, e: &Écran, s: [u32; 3], k: usize) {
        let [x0, y0, x1, y1] = e.boîte;
        let (y0, y1) = (y0.max(b.y0), y1.min(b.y1));
        if y0 >= y1 {
            return;
        }
        let mat = &self.m.matières[k];
        let s = s.map(|i| &self.m.sommets[i as usize]);
        let niveau = |p: &Option<Pose>| {
            p.as_ref().map_or(0, |p| {
                let t = &self.m.textures[p.texture].niveaux[0];
                let uv = s.map(|s| posée(p, s.uv));
                let a = (uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1])
                    - (uv[1][1] - uv[0][1]) * (uv[2][0] - uv[0][0]);
                let texels = a.abs() * t.largeur as f32 * t.hauteur as f32;
                (0.5 * (texels / e.aire).log2()).round().max(0.0) as usize
            })
        };
        let niveaux = [niveau(&mat.texture), niveau(&mat.texture_émission)];
        // Un point posé sur une arête n'est qu'à l'un des deux voisins.
        let bord = e.arêtes.map(|[a, b, _]| a > 0.0 || (a == 0.0 && b > 0.0));
        for y in y0..y1 {
            let fy = f64::from(y) + 0.5;
            let début = e.arêtes.map(|[_, b, c]| b * fy + c);
            let ligne = ((y - b.y0) * b.l) as usize;
            for x in x0..x1 {
                let fx = f64::from(x) + 0.5;
                let w: [f64; 3] = std::array::from_fn(|i| début[i] + e.arêtes[i][0] * fx);
                if (0..3).any(|i| w[i] < 0.0 || (w[i] == 0.0 && !bord[i])) {
                    continue;
                }
                let w: V3 = std::array::from_fn(|i| w[i] as f32 * e.inverses[i]);
                let z = w[0] + w[1] + w[2];
                let i = ligne + x as usize;
                if z <= b.z[i] {
                    continue;
                }
                // La part de chaque sommet, perspective comprise.
                let parts = w.map(|w| w / z);
                let Some([r, v, bl, a]) = self.couleur(mat, s, parts, niveaux) else {
                    continue;
                };
                if mat.opacité == Opacité::Mélange {
                    let dessous = b.px[i];
                    let mêlé = |c: f32, d: u8| {
                        (f32::from(srgb(c)) * a + f32::from(d) * (1.0 - a)).round() as u8
                    };
                    b.px[i] = [
                        mêlé(r, dessous[0]),
                        mêlé(v, dessous[1]),
                        mêlé(bl, dessous[2]),
                        (255.0 * a + f32::from(dessous[3]) * (1.0 - a)).round() as u8,
                    ];
                } else {
                    b.z[i] = z;
                    b.px[i] = [srgb(r), srgb(v), srgb(bl), 255];
                }
            }
        }
    }

    /// Couleur linéaire et opacité d'un point ; `None` : un trou.
    fn couleur(
        &self,
        mat: &crate::modele::Matière,
        s: [&crate::modele::Sommet; 3],
        p: V3,
        niveaux: [usize; 2],
    ) -> Option<[f32; 4]> {
        fn mêle<const N: usize>(a: [[f32; N]; 3], p: V3) -> [f32; N] {
            std::array::from_fn(|k| a[0][k] * p[0] + a[1][k] * p[1] + a[2][k] * p[2])
        }
        let uv = mêle(s.map(|s| s.uv), p);
        let teinte = mêle(s.map(|s| s.couleur), p);
        let mut c: [f32; 4] = std::array::from_fn(|k| mat.couleur[k] * teinte[k]);
        if let Some(t) = &mat.texture {
            let x = lue(&self.m.textures[t.texture], posée(t, uv), niveaux[0]);
            for k in 0..4 {
                c[k] *= x[k];
            }
        }
        match mat.opacité {
            Opacité::Opaque => c[3] = 1.0,
            Opacité::Masque(seuil) if c[3] < seuil => return None,
            Opacité::Masque(_) => c[3] = 1.0,
            Opacité::Mélange => {
                c[3] = c[3].clamp(0.0, 1.0);
                if c[3] == 0.0 {
                    return None;
                }
            }
        }
        if mat.plate {
            return Some(c);
        }
        let monde = mêle(s.map(|s| s.normale), p);
        let mut n = unitaire(self.c.tourne(monde));
        let mut haut = unitaire(monde)[1];
        // De dos, une face éclaire son revers. La perspective en laisse
        // voir un peu passé l'horizon : ce n'est pas un revers.
        if n[2] < -0.3 && mat.deux_faces {
            n = n.map(|x| -x);
            haut = -haut;
        }
        // Le ciel éclaire plus que le sol.
        let ambiante = 0.34 + 0.16 * haut;
        let diffuse: f32 = self
            .lumières
            .iter()
            .map(|(l, force)| scalaire(n, *l).max(0.0) * force)
            .sum();
        // Un reflet, d'autant plus serré que la surface est lisse.
        let lisse = 1.0 - mat.rugosité;
        let demi = unitaire([
            self.lumières[0].0[0],
            self.lumières[0].0[1],
            self.lumières[0].0[2] + 1.0,
        ]);
        let reflet = scalaire(n, demi).max(0.0).powf(8.0 + 120.0 * lisse * lisse)
            * (0.04 + 0.5 * lisse * (0.3 + 0.7 * mat.métal));
        let mut é = mat.émission;
        if let Some(t) = &mat.texture_émission {
            let x = lue(&self.m.textures[t.texture], posée(t, uv), niveaux[1]);
            for k in 0..3 {
                é[k] *= x[k];
            }
        }
        for k in 0..3 {
            let brillant = reflet * (1.0 + (c[k] - 1.0) * mat.métal);
            c[k] = c[k] * (ambiante + diffuse) + brillant + é[k];
        }
        Some(c)
    }
}

/// Dessine le modèle dans une image de `l` × `h` pixels, fond transparent.
/// `finesse` : côté de la grille de points par pixel (1 : vif, 2 : lissé).
/// `None` : abandonné (`garder` est devenu faux), ou image sans surface.
pub fn dessiner(
    m: &Modèle,
    regard: &Regard,
    l: u32,
    h: u32,
    finesse: u32,
    garder: &(dyn Fn() -> bool + Sync),
) -> Option<Pixels> {
    let f = finesse.clamp(1, 4);
    if l == 0 || h == 0 || l > 8192 || h > 8192 {
        return None;
    }
    let (gl, gh) = ((l * f) as i32, (h * f) as i32);
    let fils = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, FILS_MAX);
    let c = Caméra::new(m, regard, gl as usize, gh as usize);
    let mut vus = vec![[0.0; 3]; m.sommets.len()];
    let part = m.sommets.len().div_ceil(fils).max(1024);
    std::thread::scope(|s| {
        for (v, x) in vus.chunks_mut(part).zip(m.sommets.chunks(part)) {
            let c = &c;
            s.spawn(move || {
                for (v, x) in v.iter_mut().zip(x) {
                    *v = c.voit(x.position);
                }
            });
        }
    });
    // Les surfaces translucides après les autres, de la plus lointaine à la
    // plus proche.
    let mêlé = |t: usize| m.matières[m.triangles[t].1 as usize].opacité == Opacité::Mélange;
    let mut translucides: Vec<(f32, usize)> =
        if m.matières.iter().any(|x| x.opacité == Opacité::Mélange) {
            (0..m.triangles.len())
                .filter(|t| mêlé(*t))
                .map(|t| {
                    let z = m.triangles[t].0.map(|i| vus[i as usize][2]);
                    (z[0] + z[1] + z[2], t)
                })
                .collect()
        } else {
            Vec::new()
        };
    translucides.sort_by(|a, b| b.0.total_cmp(&a.0));
    let scène = Scène {
        m,
        c,
        vus,
        l: gl,
        h: gh,
        lumières: [
            (unitaire([-0.45, 0.65, 0.7]), 0.72),
            (unitaire([0.8, 0.1, 0.45]), 0.22),
        ],
    };
    // Des bandes de pixels entiers, plus nombreuses que les fils : le modèle
    // est souvent au milieu.
    let hauteur = h.div_ceil(fils as u32 * 4).max(1);
    let n_bandes = h.div_ceil(hauteur);
    let suivante = std::sync::atomic::AtomicU32::new(0);
    let faites: std::sync::Mutex<Vec<(u32, Vec<u8>)>> = std::sync::Mutex::new(Vec::new());
    let entière = std::thread::scope(|s| {
        let travail = || {
            loop {
                let i = suivante.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= n_bandes {
                    return true;
                }
                if !garder() {
                    return false;
                }
                let (a, z) = (i * hauteur, ((i + 1) * hauteur).min(h));
                let points = ((z - a) * f) as usize * gl as usize;
                let mut b = Bande {
                    y0: (a * f) as i32,
                    y1: (z * f) as i32,
                    l: gl,
                    px: vec![[0; 4]; points],
                    z: vec![0.0; points],
                };
                let opaques =
                    (0..m.triangles.len()).filter(|t| translucides.is_empty() || !mêlé(*t));
                for t in opaques.chain(translucides.iter().map(|(_, t)| *t)) {
                    scène.triangle(&mut b, t);
                }
                let rgba = réunis(&b, f as usize);
                faites
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((i, rgba));
            }
        };
        let fils: Vec<_> = (0..fils).map(|_| s.spawn(travail)).collect();
        // Un fil tombé rend faux : pas d'image à trous.
        fils.into_iter().all(|f| f.join().unwrap_or(false))
    });
    if !entière {
        return None;
    }
    let mut faites = faites.into_inner().unwrap_or_else(|e| e.into_inner());
    faites.sort_by_key(|(i, _)| *i);
    let mut rgba = Vec::with_capacity(l as usize * h as usize * 4);
    for (_, b) in faites {
        rgba.extend(b);
    }
    Some(Pixels::de(l, h, rgba))
}

/// Les points d'une bande réunis par pixel ; couleurs démultipliées.
fn réunis(b: &Bande, f: usize) -> Vec<u8> {
    let l = b.l as usize;
    let mut out = Vec::with_capacity(b.px.len() / (f * f) * 4);
    for lignes in b.px.chunks_exact(l * f) {
        for x in 0..l / f {
            let mut s = [0u32; 4];
            for y in 0..f {
                for p in &lignes[y * l + x * f..][..f] {
                    for k in 0..4 {
                        s[k] += u32::from(p[k]);
                    }
                }
            }
            if s[3] == 0 {
                out.extend([0; 4]);
            } else {
                let c = |k: usize| ((s[k] * 255 + s[3] / 2) / s[3]).min(255) as u8;
                let n = (f * f) as u32;
                out.extend([c(0), c(1), c(2), ((s[3] + n / 2) / n) as u8]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modele::{décoder, essais::carré};

    fn de_face() -> Regard {
        Regard {
            tour: 0.0,
            penche: 0.0,
            ..Default::default()
        }
    }

    fn image(m: &Modèle, r: &Regard, finesse: u32) -> Pixels {
        dessiner(m, r, 100, 60, finesse, &|| true).unwrap()
    }

    fn px(p: &Pixels, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * p.largeur + x) * 4) as usize;
        p.rgba[i..i + 4].try_into().unwrap()
    }

    fn pleins(p: &Pixels) -> usize {
        p.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0)
            .count()
    }

    #[test]
    fn un_carré_rouge_sur_fond_transparent() {
        let m = décoder(&carré("", ""), &|| true).unwrap();
        for f in [1, 2] {
            let p = image(&m, &de_face(), f);
            assert_eq!((p.largeur, p.hauteur, p.rgba.len()), (100, 60, 24_000));
            let [r, v, b, a] = px(&p, 50, 30);
            assert!(r > 150 && v < 80 && b < 80 && a == 255, "{r} {v} {b} {a}");
            assert_eq!(px(&p, 0, 0), [0; 4]);
            // Entier dans l'image, au milieu, sans trou sur la diagonale.
            let n = pleins(&p);
            assert!((1000..2500).contains(&n), "{n}");
            for i in 0..20 {
                assert_eq!(px(&p, 40 + i, 20 + i)[3], 255, "{i}");
            }
        }
    }

    #[test]
    fn le_dos_ne_se_voit_que_d_une_matière_à_deux_faces() {
        let dos = Regard {
            tour: std::f32::consts::PI,
            ..de_face()
        };
        let m = décoder(&carré("", ""), &|| true).unwrap();
        assert_eq!(pleins(&image(&m, &dos, 1)), 0);
        let m = décoder(&carré("", r#","doubleSided":true"#), &|| true).unwrap();
        assert!(pleins(&image(&m, &dos, 1)) > 1000);
    }

    #[test]
    fn la_main_entraîne_le_modèle() {
        // Posé à droite du centre : la scène a deux carrés pour le voir.
        let m = décoder(&carré("", ""), &|| true).unwrap();
        let milieu = |r: &Regard| {
            let p = image(&m, r, 1);
            let (mut sx, mut sy, mut n) = (0, 0, 0);
            for y in 0..60 {
                for x in 0..100 {
                    if px(&p, x, y)[3] > 0 {
                        (sx, sy, n) = (sx + x, sy + y, n + 1);
                    }
                }
            }
            (sx / n, sy / n, n)
        };
        let (x, y, n) = milieu(&de_face());
        let mut r = de_face();
        r.glisser(0.1, 0.1);
        let (gx, gy, _) = milieu(&r);
        // Un dixième du petit côté : 6 pixels, vers la droite et le bas.
        assert!((5..=7).contains(&(gx - x)) && (5..=7).contains(&(gy - y)));
        let mut r = de_face();
        r.grossir(1.5);
        assert!(milieu(&r).2 > n * 2);
        // De côté, le carré s'amincit.
        let mut r = de_face();
        r.tourner(0.4, 0.0);
        assert!(milieu(&r).2 < n / 2);
        r.tourner(0.0, 9.0);
        assert!(r.penche <= PENCHE_MAX);
        r.grossir(f32::NAN);
        r.grossir(1e9);
        assert_eq!(r.loupe, LOUPE.1);
    }

    /// Essai réel (ignoré) : chaque fichier de `HYPRDESK_ESSAI_GLB` (séparés
    /// par « : ») lu et dessiné, son image posée dans
    /// `HYPRDESK_ESSAI_SORTIE`, et le temps que ça prend.
    #[test]
    #[ignore]
    fn modèles_réels() {
        let (Ok(f), Ok(sortie)) = (
            std::env::var("HYPRDESK_ESSAI_GLB"),
            std::env::var("HYPRDESK_ESSAI_SORTIE"),
        ) else {
            return;
        };
        for (i, f) in f.split(':').enumerate() {
            let t = std::time::Instant::now();
            let m = match crate::modele::lire(f.as_ref(), &|| true) {
                Ok(m) => m,
                Err(r) => {
                    println!("{f} : {}", r.note());
                    continue;
                }
            };
            let lu = t.elapsed();
            let t = std::time::Instant::now();
            dessiner(&m, &Default::default(), 784, 444, 1, &|| true).unwrap();
            let vif = t.elapsed();
            let t = std::time::Instant::now();
            let p = dessiner(&m, &Default::default(), 1568, 888, 2, &|| true).unwrap();
            println!(
                "{f} : {m:?}, lu {lu:?}, vif {vif:?}, lissé {:?}",
                t.elapsed()
            );
            image::RgbaImage::from_raw(p.largeur, p.hauteur, p.rgba)
                .unwrap()
                .save(format!("{sortie}/{i}.png"))
                .unwrap();
        }
    }

    #[test]
    fn abandon_et_image_vide() {
        let m = décoder(&carré("", ""), &|| true).unwrap();
        assert!(dessiner(&m, &de_face(), 50, 50, 1, &|| false).is_none());
        assert!(dessiner(&m, &de_face(), 0, 50, 1, &|| true).is_none());
    }

    #[test]
    fn une_surface_translucide_laisse_voir_le_fond() {
        let o = carré("", r#","alphaMode":"BLEND""#);
        // L'opacité de la couleur, à moitié.
        let i = o.windows(9).position(|w| w == b"[1,0,0,1]").unwrap();
        let mut o = o;
        o[i + 1..i + 8].copy_from_slice(b"1,0,0,0");
        let m = décoder(&o, &|| true).unwrap();
        assert_eq!(pleins(&image(&m, &de_face(), 1)), 0, "opacité nulle");
        let mut m = m;
        m.matières[0].couleur[3] = 0.5;
        let a = px(&image(&m, &de_face(), 1), 50, 30)[3];
        assert!((126..=129).contains(&a), "{a}");
    }
}
