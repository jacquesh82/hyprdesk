//! Accord de deux écrans voisins d'après une photo : décalage le long du bord
//! commun, et couleurs (Réglages → Écrans → Accorder deux écrans).
//!
//! Chaque écran affiche, contre le bord commun, la même mire : quatre codes QR
//! qui disent où elle est, et une échelle de gris. La photo montre les deux à
//! la fois, donc sous la même lumière et avec le même traitement d'image :
//!
//! - les QR donnent la perspective de chaque écran ; le bord du second, ramené
//!   dans le plan du premier, dit de combien leurs pixels sont décalés ;
//! - pour chaque gris, on cherche quel gris du second a, sur la photo, la
//!   valeur du premier. L'appareil photo n'a pas à être étalonné : la même
//!   courbe s'applique des deux côtés, elle s'annule.
//!
//! La correction de couleur se loge dans `crate::colors::Adjust` (gain et gamma
//! de chaque canal). Aucun écran ne dépasse son maximum : si le second devait
//! être plus lumineux qu'il ne peut, c'est la référence qui baisse.

pub mod depot;

use crate::colors::Adjust;
use crate::screens::{Screen, Side};

/// Gris de l'échelle, du plus clair au plus sombre. Les foncés comptent : une
/// interface sombre y vit, et c'est là que deux dalles diffèrent le plus.
const GRIS: [u8; 9] = [250, 212, 176, 144, 116, 90, 66, 46, 30];
/// Fond de la mire : neutre, pour ne pas fausser l'exposition de l'appareil.
const FOND: u8 = 104;
/// Côté d'un QR de la mire, marge comprise, en modules (version 1).
const MODULES: i32 = 29;
/// Plus grand côté d'une photo analysée.
const COTE_MAX: u32 = 4096;
/// Taille maximale d'une photo reçue.
pub const PHOTO_MAX: usize = 48 * 1024 * 1024;

/// Un écran dans la disposition, en px logiques.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub nom: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Place {
    fn de(s: &Screen) -> Self {
        let (w, h) = s.logical();
        Place {
            nom: s.name.clone(),
            x: s.x,
            y: s.y,
            w,
            h,
        }
    }
}

/// Deux écrans qui se touchent. La référence ne bouge pas ; l'autre s'accorde.
#[derive(Debug, Clone, PartialEq)]
pub struct Paire {
    pub reference: Place,
    pub autre: Place,
    /// Côté de la référence où se trouve l'autre.
    pub cote: Side,
}

/// Paires d'écrans qui partagent un bord, l'écran principal en référence.
pub fn paires(ecrans: &[Screen], principal: Option<&str>) -> Vec<Paire> {
    let ancre = crate::screens::anchor(ecrans, principal);
    let mut ordre: Vec<usize> = (0..ecrans.len()).filter(|&i| ecrans[i].enabled).collect();
    ordre.sort_by_key(|&i| (Some(i) != ancre, i));
    let mut out: Vec<Paire> = Vec::new();
    for (rang, &i) in ordre.iter().enumerate() {
        for bord in crate::screens::shared_edges(ecrans, &ecrans[i].name) {
            let suivant = ordre[rang + 1..]
                .iter()
                .find(|&&j| ecrans[j].name == bord.neighbor);
            if let Some(&j) = suivant {
                let paire = Paire {
                    reference: Place::de(&ecrans[i]),
                    autre: Place::de(&ecrans[j]),
                    cote: bord.side,
                };
                if paire.mire().is_some() {
                    out.push(paire);
                }
            }
        }
    }
    out
}

/// Rectangle en px logiques de l'écran : x, y, largeur, hauteur.
pub type Rect = (i32, i32, i32, i32);

/// Dimensions de la mire, communes aux deux écrans. `u` s'éloigne du bord
/// commun, `v` le longe.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mire {
    /// Longueur le long du bord, profondeur depuis lui.
    longueur: i32,
    profondeur: i32,
    /// Taille d'un module de QR.
    module: i32,
    /// Début de la mire, en coordonnée globale le long du bord.
    debut: i32,
}

impl Mire {
    fn qr(&self) -> i32 {
        self.module * MODULES
    }

    /// Coin (u, v) des quatre QR.
    fn coins(&self) -> [(i32, i32); 4] {
        let (loin, bout) = (self.profondeur - self.qr(), self.longueur - self.qr());
        [(0, 0), (0, bout), (loin, 0), (loin, bout)]
    }

    /// Gris `i` : (u, v, du, dv), contre le bord, entre les deux QR.
    fn gris(&self, i: usize) -> Rect {
        let marge = self.module;
        let libre = self.longueur - 2 * (self.qr() + marge);
        let pas = libre / GRIS.len() as i32;
        (0, self.qr() + marge + pas * i as i32, self.qr(), pas)
    }
}

impl Paire {
    /// Bord commun vertical (écrans côte à côte).
    pub fn vertical(&self) -> bool {
        matches!(self.cote, Side::Left | Side::Right)
    }

    /// Segment commun, en coordonnées globales le long du bord.
    pub fn commun(&self) -> (i32, i32) {
        let (a, b) = (&self.reference, &self.autre);
        if self.vertical() {
            (a.y.max(b.y), (a.y + a.h).min(b.y + b.h))
        } else {
            (a.x.max(b.x), (a.x + a.w).min(b.x + b.w))
        }
    }

    fn mire(&self) -> Option<Mire> {
        let (a, b) = self.commun();
        let longueur = (b - a).min(1200);
        let profondeur = |p: &Place| if self.vertical() { p.w } else { p.h };
        // La référence garde de la place pour la carte des commandes.
        let profondeur = (profondeur(&self.reference) * 55 / 100)
            .min(profondeur(&self.autre))
            .min(700);
        let module = (longueur * 10 / 42).min(profondeur * 10 / 21) / MODULES;
        (module >= 3).then_some(Mire {
            longueur,
            profondeur,
            module: module.min(9),
            debut: a + (b - a - longueur) / 2,
        })
    }

    pub fn place(&self, autre: bool) -> &Place {
        if autre { &self.autre } else { &self.reference }
    }

    /// Côté du bord commun sur cet écran.
    pub fn bord(&self, autre: bool) -> Side {
        match (self.cote, autre) {
            (c, false) => c,
            (Side::Left, true) => Side::Right,
            (Side::Right, true) => Side::Left,
            (Side::Above, true) => Side::Below,
            (Side::Below, true) => Side::Above,
        }
    }

    /// Point (u, v) de la mire en px de l'écran.
    fn local(&self, m: &Mire, autre: bool, u: f64, v: f64) -> (f64, f64) {
        let p = self.place(autre);
        let v = v + f64::from(m.debut);
        match self.bord(autre) {
            Side::Right => (f64::from(p.w) - u, v - f64::from(p.y)),
            Side::Left => (u, v - f64::from(p.y)),
            Side::Below => (v - f64::from(p.x), f64::from(p.h) - u),
            Side::Above => (v - f64::from(p.x), u),
        }
    }

    fn rect_local(&self, m: &Mire, autre: bool, (u, v, du, dv): Rect) -> Rect {
        let a = self.local(m, autre, f64::from(u), f64::from(v));
        let b = self.local(m, autre, f64::from(u + du), f64::from(v + dv));
        (
            a.0.min(b.0) as i32,
            a.1.min(b.1) as i32,
            (a.0 - b.0).abs() as i32,
            (a.1 - b.1).abs() as i32,
        )
    }

    /// Empreinte de la disposition, écrite dans les QR : une photo prise avant
    /// un déplacement ne doit pas être analysée comme si elle datait d'après.
    fn empreinte(&self) -> u16 {
        let (a, b) = (&self.reference, &self.autre);
        let texte = format!(
            "{} {} {} {} {} {} {} {}",
            a.nom,
            b.nom,
            b.x - a.x,
            b.y - a.y,
            a.w,
            a.h,
            b.w,
            b.h
        );
        let h = texte.bytes().fold(0x811c_9dc5_u32, |h, c| {
            (h ^ u32::from(c)).wrapping_mul(0x0100_0193)
        });
        (h ^ (h >> 16)) as u16
    }

    fn code(&self, autre: bool, coin: usize) -> String {
        format!(
            "KA{}{:04X}",
            usize::from(autre) * 4 + coin,
            self.empreinte()
        )
    }

    /// Mire d'un écran, à sa taille logique.
    pub fn image(&self, autre: bool) -> Option<crate::colors::Rgba> {
        let m = self.mire()?;
        let p = self.place(autre);
        let (w, h) = (p.w.max(1), p.h.max(1));
        let mut px = [FOND, FOND, FOND, 255].repeat((w * h) as usize);
        let mut poser = |x: i32, y: i32, c: [u8; 3]| {
            if (0..w).contains(&x) && (0..h).contains(&y) {
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 3].copy_from_slice(&c);
            }
        };
        for (i, g) in GRIS.iter().enumerate() {
            let (x, y, dx, dy) = self.rect_local(&m, autre, m.gris(i));
            for yy in y..y + dy {
                for xx in x..x + dx {
                    poser(xx, yy, [*g; 3]);
                }
            }
        }
        for (i, (u, v)) in m.coins().into_iter().enumerate() {
            let (x, y, ..) = self.rect_local(&m, autre, (u, v, m.qr(), m.qr()));
            let (cote, _, qr) =
                crate::panorama::cast::qr_rgba(&self.code(autre, i), m.module as u32)?;
            for yy in 0..cote {
                for xx in 0..cote {
                    let k = ((yy * cote + xx) * 4) as usize;
                    poser(x + xx as i32, y + yy as i32, [qr[k], qr[k + 1], qr[k + 2]]);
                }
            }
        }
        Some((w as u32, h as u32, px))
    }

    /// Part de la référence laissée libre par la mire : la carte s'y pose.
    pub fn libre(&self) -> Rect {
        let (w, h) = (self.reference.w, self.reference.h);
        let p = self.mire().map_or(0, |m| m.profondeur);
        match self.cote {
            Side::Right => (0, 0, w - p, h),
            Side::Left => (p, 0, w - p, h),
            Side::Below => (0, 0, w, h - p),
            Side::Above => (0, p, w, h - p),
        }
    }

    /// L'autre écran, déplacé de `d` px le long du bord.
    pub fn deplacee(&self, d: i32) -> Paire {
        let mut p = self.clone();
        if self.vertical() {
            p.autre.y += d;
        } else {
            p.autre.x += d;
        }
        p
    }
}

// ---------------------------------------------------------------------------
// Géométrie
// ---------------------------------------------------------------------------

type Point = (f64, f64);

/// Transformation projective du plan.
#[derive(Debug, Clone, Copy)]
struct Projection([f64; 9]);

impl Projection {
    fn sur(&self, (x, y): Point) -> Point {
        let h = &self.0;
        let w = h[6] * x + h[7] * y + h[8];
        (
            (h[0] * x + h[1] * y + h[2]) / w,
            (h[3] * x + h[4] * y + h[5]) / w,
        )
    }

    /// `self` après `g`.
    fn apres(&self, g: &Projection) -> Projection {
        let mut m = [0.0; 9];
        for (i, c) in m.iter_mut().enumerate() {
            *c = (0..3)
                .map(|k| self.0[i / 3 * 3 + k] * g.0[k * 3 + i % 3])
                .sum();
        }
        Projection(m)
    }

    /// Meilleure projection de `de` sur `vers` (moindres carrés).
    fn ajuster(de: &[Point], vers: &[Point]) -> Option<Projection> {
        if de.len() < 4 || de.len() != vers.len() {
            return None;
        }
        // Coordonnées ramenées autour de zéro : sans cela le système est mal
        // conditionné.
        let norme = |pts: &[Point]| {
            let n = pts.len() as f64;
            let (cx, cy) = (
                pts.iter().map(|p| p.0).sum::<f64>() / n,
                pts.iter().map(|p| p.1).sum::<f64>() / n,
            );
            let e = pts.iter().map(|p| (p.0 - cx).hypot(p.1 - cy)).sum::<f64>() / n;
            (e > 1e-9).then_some((cx, cy, 1.4 / e))
        };
        let (ax, ay, ak) = norme(de)?;
        let (bx, by, bk) = norme(vers)?;
        let mut m = [[0.0f64; 9]; 8];
        for (p, q) in de.iter().zip(vers) {
            let (x, y) = ((p.0 - ax) * ak, (p.1 - ay) * ak);
            let (u, v) = ((q.0 - bx) * bk, (q.1 - by) * bk);
            for l in [
                [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u],
                [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v],
            ] {
                for i in 0..8 {
                    for j in 0..9 {
                        m[i][j] += l[i] * l[j];
                    }
                }
            }
        }
        // Élimination de Gauss, pivot partiel.
        for c in 0..8 {
            let p = (c..8).max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs()))?;
            if m[p][c].abs() < 1e-12 {
                return None;
            }
            m.swap(c, p);
            let pivot = m[c];
            for (i, ligne) in m.iter_mut().enumerate() {
                if i != c {
                    let f = ligne[c] / pivot[c];
                    for j in c..9 {
                        ligne[j] -= f * pivot[j];
                    }
                }
            }
        }
        let mut h = [1.0; 9];
        for i in 0..8 {
            h[i] = m[i][8] / m[i][i];
        }
        let entree = Projection([ak, 0.0, -ax * ak, 0.0, ak, -ay * ak, 0.0, 0.0, 1.0]);
        let sortie = Projection([1.0 / bk, 0.0, bx, 0.0, 1.0 / bk, by, 0.0, 0.0, 1.0]);
        Some(sortie.apres(&Projection(h)).apres(&entree))
    }
}

// ---------------------------------------------------------------------------
// Analyse de la photo
// ---------------------------------------------------------------------------

/// Correction d'un canal : `sortie = gain × entrée ^ exposant`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canal {
    pub gain: f32,
    pub exposant: f32,
}

/// Ce que dit la photo.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesure {
    /// Décalage à donner à l'autre écran le long du bord, en px logiques.
    pub ecart: f64,
    /// De combien ce décalage change d'un bout à l'autre de la mire, en px :
    /// densités différentes, ou écrans qui ne sont pas dans le même plan.
    pub variation: f64,
    /// Erreur moyenne sur la position des repères, en px logiques.
    pub erreur: f64,
    /// Correction de l'autre écran (rouge, vert, bleu), ou pourquoi il n'y en
    /// a pas.
    pub couleurs: Result<[Canal; 3], String>,
}

/// Décode une photo, bornée en taille.
fn decoder(octets: &[u8]) -> Result<image::RgbImage, String> {
    let mut lecteur = image::ImageReader::new(std::io::Cursor::new(octets))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut bornes = image::Limits::default();
    bornes.max_image_width = Some(20_000);
    bornes.max_image_height = Some(20_000);
    bornes.max_alloc = Some(1024 * 1024 * 1024);
    lecteur.limits(bornes);
    let img = lecteur
        .decode()
        .map_err(|e| crate::tr!("photo illisible : {e}", e = e))?;
    let grand = img.width().max(img.height());
    let img = if grand > COTE_MAX {
        img.resize(COTE_MAX, COTE_MAX, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    Ok(img.into_rgb8())
}

/// Coins des QR de la mire trouvés sur la photo, par numéro (0 à 7).
/// `Err(true)` : des QR d'une autre disposition.
fn reperes(gris: &image::GrayImage, paire: &Paire) -> Result<[Option<[Point; 4]>; 8], bool> {
    let codes: Vec<String> = (0..8).map(|i| paire.code(i >= 4, i % 4)).collect();
    let mut trouves = [None; 8];
    let mut etranger = false;
    // Pleine taille d'abord (plus précis), puis réduite : la réduction efface
    // le moiré, qui peut cacher les QR.
    for reduction in [1u32, 2, 3, 4] {
        let (w, h) = (gris.width() / reduction, gris.height() / reduction);
        if trouves.iter().all(Option::is_some) || w.max(h) < 500 {
            break;
        }
        let vue = if reduction == 1 {
            gris.clone()
        } else {
            image::imageops::resize(gris, w, h, image::imageops::FilterType::Triangle)
        };
        let (kx, ky) = (
            f64::from(gris.width()) / f64::from(w),
            f64::from(gris.height()) / f64::from(h),
        );
        for grille in rqrr::PreparedImage::prepare(vue).detect_grids() {
            let Ok((_, texte)) = grille.decode() else {
                continue;
            };
            match codes.iter().position(|c| *c == texte) {
                Some(i) => {
                    trouves[i].get_or_insert(
                        grille
                            .bounds
                            .map(|p| (f64::from(p.x) * kx, f64::from(p.y) * ky)),
                    );
                }
                None => etranger |= texte.len() == 7 && texte.starts_with("KA"),
            }
        }
    }
    if trouves.iter().all(Option::is_none) {
        return Err(etranger);
    }
    Ok(trouves)
}

/// Centres des trois carrés d'un QR sur la photo, au sous-pixel, à partir des
/// coins que donne le décodeur (justes à quelques pixels près). Chaque centre
/// est le barycentre du carré sombre, isolé par son anneau clair.
fn centres(gris: &image::GrayImage, coins: &[Point; 4]) -> Option<[Point; 3]> {
    const COTE: f64 = 21.0;
    let vers_photo =
        Projection::ajuster(&[(0.0, 0.0), (COTE, 0.0), (COTE, COTE), (0.0, COTE)], coins)?;
    let lire = |p: Point| {
        if p.0 < 0.0 || p.1 < 0.0 {
            return None;
        }
        gris.get_pixel_checked(p.0 as u32, p.1 as u32)
            .map(|v| f64::from(v.0[0]))
    };
    let mut out = [(0.0, 0.0); 3];
    for (o, depart) in out
        .iter_mut()
        .zip([(3.5, 3.5), (COTE - 3.5, 3.5), (3.5, COTE - 3.5)])
    {
        let mut c = depart;
        for _ in 0..6 {
            // Fenêtre de ± 2 modules : le carré (± 1,5) et la moitié de son
            // anneau clair. Plus large, elle prendrait l’anneau sombre
            // (± 2,5) quand les coins de départ sont mal placés.
            const N: i32 = 34;
            let mut vus = Vec::with_capacity(((2 * N + 1) * (2 * N + 1)) as usize);
            for j in -N..=N {
                for i in -N..=N {
                    let d = (
                        f64::from(i) * 2.0 / f64::from(N),
                        f64::from(j) * 2.0 / f64::from(N),
                    );
                    vus.push((d, lire(vers_photo.sur((c.0 + d.0, c.1 + d.1)))?));
                }
            }
            let (bas, haut) = vus
                .iter()
                .fold((f64::MAX, f64::MIN), |b, v| (b.0.min(v.1), b.1.max(v.1)));
            if haut - bas < 25.0 {
                return None;
            }
            let seuil = (haut + bas) / 2.0;
            let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
            for (d, v) in &vus {
                let poids = ((seuil - v) / (seuil - bas)).clamp(0.0, 1.0);
                n += poids;
                sx += poids * d.0;
                sy += poids * d.1;
            }
            if n < 1.0 {
                return None;
            }
            c = (c.0 + sx / n, c.1 + sy / n);
        }
        // Parti chez le voisin : le repère n'est pas fiable.
        if (c.0 - depart.0).hypot(c.1 - depart.1) > 1.5 {
            return None;
        }
        *o = vers_photo.sur(c);
    }
    Some(out)
}

/// Analyse une photo des deux mires.
pub fn analyser(octets: &[u8], paire: &Paire) -> Result<Mesure, String> {
    let m = paire
        .mire()
        .ok_or_else(|| crate::i18n::tr("bord commun trop court pour la mire").to_string())?;
    let photo = decoder(octets)?;
    let gris = image::imageops::grayscale(&photo);
    let trouves = reperes(&gris, paire).map_err(|etranger| {
        crate::i18n::tr(if etranger {
            "cette photo montre une autre disposition des écrans : reprenez-la"
        } else {
            "aucun repère trouvé : les deux mires doivent être nettes et entières sur la photo"
        })
        .to_string()
    })?;
    // Coins des repères de chaque écran : px de l'écran, px de la photo.
    let points = |autre: bool| -> Result<(Vec<Point>, Vec<Point>), String> {
        let (mut ecran, mut sur_photo) = (Vec::new(), Vec::new());
        let k = f64::from(m.module);
        // Un code lu à chaque bout du bord : d'un seul côté, le reste serait
        // extrapolé, et le décalage faux sans que rien ne le montre.
        let mut bouts = [false; 2];
        for (i, (u, v)) in m.coins().into_iter().enumerate() {
            let Some(coins) = trouves[usize::from(autre) * 4 + i] else {
                continue;
            };
            let (x, y, ..) = paire.rect_local(&m, autre, (u, v, m.qr(), m.qr()));
            let Some(c) = centres(&gris, &coins) else {
                continue;
            };
            // Marge de 4 modules, puis 3,5 jusqu'au centre d'un carré.
            let (pres, loin) = (7.5 * k, 21.5 * k);
            let (x, y) = (f64::from(x), f64::from(y));
            ecran.extend([
                (x + pres, y + pres),
                (x + loin, y + pres),
                (x + pres, y + loin),
            ]);
            sur_photo.extend(c);
            bouts[i % 2] = true;
        }
        if bouts != [true; 2] {
            return Err(crate::tr!(
                "repères de {m} illisibles : approchez-vous, évitez les reflets et ce qui pourrait les couvrir (notification, fenêtre)",
                m = paire.place(autre).nom
            ));
        }
        Ok((ecran, sur_photo))
    };
    let (ea, pa) = points(false)?;
    let (eb, pb) = points(true)?;
    let illisible = || crate::i18n::tr("perspective de la photo illisible").to_string();
    let photo_vers_a = Projection::ajuster(&pa, &ea).ok_or_else(illisible)?;
    let a_vers_photo = Projection::ajuster(&ea, &pa).ok_or_else(illisible)?;
    let b_vers_photo = Projection::ajuster(&eb, &pb).ok_or_else(illisible)?;
    let photo_vers_b = Projection::ajuster(&pb, &eb).ok_or_else(illisible)?;
    let ecarts = |h: &Projection, de: &[Point], vers: &[Point]| -> f64 {
        de.iter()
            .zip(vers)
            .map(|(p, q)| {
                let r = h.sur(*p);
                (r.0 - q.0).powi(2) + (r.1 - q.1).powi(2)
            })
            .sum()
    };
    let erreur = ((ecarts(&photo_vers_a, &pa, &ea) + ecarts(&photo_vers_b, &pb, &eb))
        / (pa.len() + pb.len()) as f64)
        .sqrt();
    if !erreur.is_finite() || erreur > 5.0 {
        return Err(
            crate::i18n::tr("photo trop floue ou trop de biais : reprenez-la de face").to_string(),
        );
    }

    // Le bord de l'autre écran, vu dans le plan de la référence. Près du bord,
    // un écran tourné vers l'autre reste à la même hauteur : la mesure tient.
    let long = |autre: bool, p: Point| {
        let e = paire.place(autre);
        if paire.vertical() {
            p.1 + f64::from(e.y)
        } else {
            p.0 + f64::from(e.x)
        }
    };
    let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
    const N: usize = 21;
    for i in 0..N {
        let v = f64::from(m.longueur) * i as f64 / (N - 1) as f64;
        let sur_b = paire.local(&m, true, 0.0, v);
        let x = v - f64::from(m.longueur) / 2.0;
        let y = long(false, photo_vers_a.sur(b_vers_photo.sur(sur_b))) - long(true, sur_b);
        sx += x;
        sy += y;
        sxx += x * x;
        sxy += x * y;
    }
    let n = N as f64;
    let pente = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    let ecart = sy / n;
    if !ecart.is_finite() || ecart.abs() > 4000.0 {
        return Err(illisible());
    }
    Ok(Mesure {
        ecart,
        variation: (pente * f64::from(m.longueur)).abs(),
        erreur,
        couleurs: couleurs(&photo, paire, &m, &a_vers_photo, &b_vers_photo),
    })
}

/// Valeur moyenne de chaque gris sur la photo ; `None` : saturé.
fn releve(
    photo: &image::RgbImage,
    paire: &Paire,
    m: &Mire,
    autre: bool,
    vers_photo: &Projection,
) -> [[Option<f64>; GRIS.len()]; 3] {
    const N: usize = 64;
    let mut out = [[None; GRIS.len()]; 3];
    for (i, zone) in (0..GRIS.len()).map(|i| m.gris(i)).enumerate() {
        let (x, y, w, h) = paire.rect_local(m, autre, zone);
        let (mut somme, mut sature, mut vus) = ([0.0f64; 3], [0usize; 3], 0usize);
        for k in 0..N * N {
            // La moitié centrale : ni le voisin, ni le flou du bord.
            let t = |k: usize| 0.25 + 0.5 * (k as f64 + 0.5) / N as f64;
            let p = vers_photo.sur((
                f64::from(x) + f64::from(w) * t(k % N),
                f64::from(y) + f64::from(h) * t(k / N),
            ));
            if p.0 < 0.0 || p.1 < 0.0 {
                continue;
            }
            let Some(c) = photo.get_pixel_checked(p.0 as u32, p.1 as u32) else {
                continue;
            };
            vus += 1;
            for ch in 0..3 {
                somme[ch] += f64::from(c.0[ch]);
                sature[ch] += usize::from(c.0[ch] >= 252);
            }
        }
        for ch in 0..3 {
            if vus > N * N / 2 && sature[ch] * 20 < vus {
                out[ch][i] = Some(somme[ch] / vus as f64);
            }
        }
    }
    out
}

fn couleurs(
    photo: &image::RgbImage,
    paire: &Paire,
    m: &Mire,
    a_vers_photo: &Projection,
    b_vers_photo: &Projection,
) -> Result<[Canal; 3], String> {
    let a = releve(photo, paire, m, false, a_vers_photo);
    let b = releve(photo, paire, m, true, b_vers_photo);
    let mut out = [Canal {
        gain: 1.0,
        exposant: 1.0,
    }; 3];
    for (o, (a, b)) in out.iter_mut().zip(a.iter().zip(&b)) {
        *o = canal(a, b).ok_or_else(|| {
            crate::i18n::tr(
                "gris illisibles : photo trop claire, trop sombre, ou un reflet sur l'échelle",
            )
            .to_string()
        })?;
    }
    Ok(out)
}

/// Correction d'un canal : pour chaque gris, l'entrée de l'autre écran qui
/// rend sur la photo la valeur de la référence, puis la courbe qui y passe.
fn canal(a: &[Option<f64>], b: &[Option<f64>]) -> Option<Canal> {
    // Échelle de l'autre écran, du sombre au clair : (valeur photo, entrée).
    let echelle: Vec<(f64, f64)> = GRIS
        .iter()
        .zip(b)
        .rev()
        .filter_map(|(g, v)| Some(((*v)?, f64::from(*g) / 255.0)))
        .collect();
    if echelle.len() < 4
        || echelle.windows(2).any(|w| w[1].0 - w[0].0 < 1.0)
        || echelle.last()?.0 - echelle.first()?.0 < 40.0
    {
        return None;
    }
    let entree = |v: f64| {
        let i = echelle
            .windows(2)
            .position(|w| v <= w[1].0)
            .unwrap_or(echelle.len() - 2);
        let (p, q) = (echelle[i], echelle[i + 1]);
        p.1 + (v - p.0) * (q.1 - p.1) / (q.0 - p.0)
    };
    let points: Vec<(f64, f64)> = GRIS
        .iter()
        .zip(a)
        .filter_map(|(g, v)| {
            let x = f64::from(*g) / 255.0;
            let y = entree((*v)?);
            (y > 0.02 && y < 1.6).then(|| (x.ln(), y.ln()))
        })
        .collect();
    if points.len() < 4 {
        return None;
    }
    // En logarithme, les foncés pèseraient trop : chaque point compte selon sa
    // clarté.
    let mut t = [0.0f64; 5];
    for (x, y) in &points {
        let p = y.exp();
        for (s, v) in t.iter_mut().zip([1.0, *x, *y, x * x, x * y]) {
            *s += p * v;
        }
    }
    let [n, sx, sy, sxx, sxy] = t;
    let exposant = ((n * sxy - sx * sy) / (n * sxx - sx * sx)).clamp(0.6, 1.6);
    let gain = ((sy - exposant * sx) / n).exp().clamp(0.5, 1.5);
    Some(Canal {
        gain: gain as f32,
        exposant: exposant as f32,
    })
}

// ---------------------------------------------------------------------------
// Corrections
// ---------------------------------------------------------------------------

/// Réglage de l'autre écran pendant la photo : la correction mesurée se
/// compose exactement avec des gains et des gammas, pas avec le reste.
pub fn base(a: &Adjust) -> Adjust {
    Adjust {
        brightness: 0.0,
        contrast: 1.0,
        ..a.clone()
    }
}

/// Réglages (référence, autre) après la correction mesurée ; `autre` est
/// celui que montrait la photo.
pub fn corriger(reference: &Adjust, autre: &Adjust, canaux: &[Canal; 3]) -> (Adjust, Adjust) {
    let (mut r, mut o) = (reference.clone(), base(autre));
    let gains = [o.red, o.green, o.blue];
    let gammas = [o.gamma_red, o.gamma_green, o.gamma_blue].map(|g| g * o.gamma);
    let mut nouveaux = [(1.0f32, 1.0f32); 3];
    for ch in 0..3 {
        // Table actuelle après la correction : g0 × (g × x^e)^e0.
        let e0 = 1.0 / gammas[ch].max(0.05);
        nouveaux[ch] = (
            gains[ch] * canaux[ch].gain.powf(e0),
            gammas[ch] / canaux[ch].exposant,
        );
    }
    let commun = nouveaux.iter().map(|n| n.1).product::<f32>().cbrt();
    o.set("gamma", commun);
    for (ch, couleur) in ["red", "green", "blue"].into_iter().enumerate() {
        o.set(couleur, nouveaux[ch].0);
        o.set(&format!("gamma_{couleur}"), nouveaux[ch].1 / commun);
    }
    equilibrer(&mut r, &mut o);
    (r, o)
}

/// Un gain au-delà de 1 écrête les blancs : les deux écrans baissent ensemble.
fn equilibrer(a: &mut Adjust, b: &mut Adjust) {
    let max = [a.red, a.green, a.blue, b.red, b.green, b.blue]
        .into_iter()
        .fold(1.0f32, f32::max);
    if max > 1.0 {
        for r in [a, b] {
            for c in ["red", "green", "blue"] {
                let v = r.get(c).unwrap_or(1.0) / max;
                r.set(c, v);
            }
        }
    }
}

/// Retouche à l'œil : ce qui change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axe {
    /// Plus clair ou plus sombre.
    Clarte,
    /// Plus chaud (rouge) ou plus froid (bleu).
    Chaleur,
    /// Plus vert ou plus rose.
    Teinte,
}

/// Retouche l'autre écran de `d` (0,01 : un cran). `moyens` : les gris moyens
/// (gammas), sinon les clairs (gains).
pub fn retoucher(reference: &mut Adjust, autre: &mut Adjust, axe: Axe, moyens: bool, d: f32) {
    let cles: &[(&str, f32)] = match (axe, moyens) {
        (Axe::Clarte, false) => &[("red", 1.0), ("green", 1.0), ("blue", 1.0)],
        (Axe::Chaleur, false) => &[("red", 1.0), ("blue", -1.0)],
        (Axe::Teinte, false) => &[("green", 1.0)],
        (Axe::Clarte, true) => &[("gamma", 1.0)],
        (Axe::Chaleur, true) => &[("gamma_red", 1.0), ("gamma_blue", -1.0)],
        (Axe::Teinte, true) => &[("gamma_green", 1.0)],
    };
    for (cle, sens) in cles {
        let v = autre.get(cle).unwrap_or(1.0) * (1.0 + sens * d);
        autre.set(cle, v);
    }
    if !moyens {
        equilibrer(reference, autre);
    }
}

/// Déplace un écran et garde la disposition ; rend celle qui en résulte.
pub fn deplacer(
    nom: &str,
    (dx, dy): (i32, i32),
    principal: Option<&str>,
    fichier: &std::path::Path,
) -> Result<Vec<Screen>, String> {
    let mut l = crate::screens::detect().map_err(|e| e.to_string())?;
    let s = l
        .iter_mut()
        .find(|s| s.name == nom && s.enabled)
        .ok_or_else(|| crate::tr!("{m} n'est plus branché", m = nom))?;
    s.x += dx;
    s.y += dy;
    if crate::screens::overlapping(&l) {
        return Err(
            crate::i18n::tr("les écrans se chevaucheraient — position refusée").to_string(),
        );
    }
    crate::screens::normalize(&mut l, principal);
    crate::screens::apply(&l)?;
    crate::screens::save(fichier, &l).map_err(|e| e.to_string())?;
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(nom: &str, x: i32, y: i32, w: i32, h: i32) -> Place {
        Place {
            nom: nom.into(),
            x,
            y,
            w,
            h,
        }
    }

    /// Deux écrans côte à côte : 2560×1440 à gauche, 1440×2560 debout à droite.
    fn cote_a_cote() -> Paire {
        Paire {
            reference: place("DP-4", 0, 0, 2560, 1440),
            autre: place("DP-5", 2560, -560, 1440, 2560),
            cote: Side::Right,
        }
    }

    /// Un bandeau sous l'écran principal.
    fn dessous() -> Paire {
        Paire {
            reference: place("DP-4", 0, 0, 2560, 1440),
            autre: place("HDMI-A-2", 960, 1440, 1600, 450),
            cote: Side::Below,
        }
    }

    /// Prise de vue simulée.
    struct Vue {
        /// Décalage réel de l'autre écran le long du bord, bordure entre eux.
        ecart: f64,
        bordure: f64,
        /// Angle de l'autre écran autour du bord (radians).
        angle: f64,
        /// L'appareil n'est pas en face : écart latéral, et en hauteur.
        biais: (f64, f64),
        /// Rendu de l'autre écran : gain et exposant de chaque canal.
        rendu: [(f64, f64); 3],
    }

    /// Photo d'un sténopé : chaque pixel est suivi jusqu'à l'écran qu'il voit.
    fn photographier(p: &Paire, vue: &Vue, w: u32, h: u32) -> Vec<u8> {
        let images = [p.image(false).unwrap(), p.image(true).unwrap()];
        // Repère : origine au milieu du bord commun de la référence ; `n`
        // s'éloigne de la référence, `l` longe le bord, `z` s'approche.
        let milieu = f64::from(p.commun().0 + p.commun().1) / 2.0;
        let signe = if matches!(p.cote, Side::Right | Side::Below) {
            1.0
        } else {
            -1.0
        };
        let distance = 2600.0;
        let oeil = [vue.biais.0, vue.biais.1, distance];
        let focale = f64::from(w) * 0.95;
        let echantillon = |autre: bool, n: f64, l: f64| -> Option<[f64; 3]> {
            let e = p.place(autre);
            let (mut x, mut y) = if p.vertical() {
                (
                    if autre == (signe > 0.0) {
                        n * signe
                    } else {
                        f64::from(e.w) + n * signe
                    },
                    l + milieu - f64::from(e.y),
                )
            } else {
                (
                    l + milieu - f64::from(e.x),
                    if autre == (signe > 0.0) {
                        n * signe
                    } else {
                        f64::from(e.h) + n * signe
                    },
                )
            };
            (x, y) = (x.floor(), y.floor());
            if x < 0.0 || y < 0.0 || x >= f64::from(e.w) || y >= f64::from(e.h) {
                return None;
            }
            let i = (y as usize * e.w as usize + x as usize) * 4;
            let px = &images[usize::from(autre)].2;
            let mut c = [0, 1, 2].map(|k| f64::from(px[i + k]) / 255.0);
            if autre {
                for (v, (g, e)) in c.iter_mut().zip(vue.rendu) {
                    *v = g * v.powf(e);
                }
            }
            Some(c)
        };
        let voir = |fx: f64, fy: f64| -> [f64; 3] {
            // Rayon, ramené au repère du bord.
            let (dn, dl) = if p.vertical() {
                (fx * signe, fy)
            } else {
                (fy * signe, fx)
            };
            let d = [dn / focale, dl / focale, -1.0];
            // La référence : plan z = 0, n < 0.
            let t = oeil[2];
            let (n, l) = (oeil[0] + d[0] * t, oeil[1] + d[1] * t);
            if n < 0.0
                && let Some(c) = echantillon(false, n, l)
            {
                return c;
            }
            // L'autre : plan tourné autour de la droite n = bordure.
            let (s, c) = vue.angle.sin_cos();
            // Points (bordure + r·c, l, r·s).
            let den = d[0] * s - d[2] * c;
            let t = (oeil[2] * c - (oeil[0] - vue.bordure) * s) / den;
            let r = (oeil[0] + d[0] * t - vue.bordure) * c + (oeil[2] + d[2] * t) * s;
            let l = oeil[1] + d[1] * t;
            if r >= 0.0
                && let Some(c) = echantillon(true, r, l - vue.ecart)
            {
                return c;
            }
            [0.03; 3]
        };
        let mut img = image::RgbImage::new(w, h);
        for (x, y, px) in img.enumerate_pixels_mut() {
            let mut c = [0.0; 3];
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let v = voir(
                    f64::from(x) + sx - f64::from(w) / 2.0,
                    f64::from(y) + sy - f64::from(h) / 2.0,
                );
                for k in 0..3 {
                    c[k] += v[k] / 4.0;
                }
            }
            // L'appareil a sa propre courbe et sa balance des blancs.
            for (k, blanc) in [0.93, 0.90, 0.84].into_iter().enumerate() {
                let v = (c[k] * blanc).powf(0.85) + 0.01;
                px.0[k] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
            .encode_image(&img)
            .unwrap();
        out.into_inner()
    }

    const NEUTRE: [(f64, f64); 3] = [(1.0, 1.0); 3];

    #[test]
    fn la_photo_donne_le_decalage_entre_deux_ecrans_cote_a_cote() {
        let p = cote_a_cote();
        let vue = Vue {
            ecart: 97.0,
            bordure: 90.0,
            angle: 0.0,
            biais: (-150.0, 80.0),
            rendu: NEUTRE,
        };
        let m = analyser(&photographier(&p, &vue, 3000, 2250), &p).unwrap();
        assert!((m.ecart - 97.0).abs() < 0.7, "{m:?}");
        assert!(m.variation < 12.0, "{m:?}");
        for c in m.couleurs.unwrap() {
            assert!((c.gain - 1.0).abs() < 0.02, "{c:?}");
            assert!((c.exposant - 1.0).abs() < 0.03, "{c:?}");
        }
    }

    #[test]
    fn des_ecrans_tournes_l_un_vers_l_autre_restent_mesurables() {
        let p = cote_a_cote();
        let vue = Vue {
            ecart: -64.0,
            bordure: 80.0,
            angle: 0.35,
            biais: (100.0, -200.0),
            rendu: NEUTRE,
        };
        let m = analyser(&photographier(&p, &vue, 3000, 2250), &p).unwrap();
        assert!((m.ecart + 64.0).abs() < 2.0, "{m:?}");
    }

    #[test]
    fn un_bandeau_dessous_se_mesure_aussi() {
        let p = dessous();
        let vue = Vue {
            ecart: 35.0,
            bordure: 60.0,
            angle: 0.2,
            biais: (0.0, 120.0),
            rendu: NEUTRE,
        };
        let m = analyser(&photographier(&p, &vue, 3000, 2250), &p).unwrap();
        assert!((m.ecart - 35.0).abs() < 2.0, "{m:?}");
        assert!(m.couleurs.is_ok(), "{m:?}");
    }

    /// Un écran plus chaud et plus sombre dans les tons moyens : corrigé, il
    /// rend chaque gris comme la référence.
    #[test]
    fn la_correction_rend_les_gris_de_la_reference() {
        let p = cote_a_cote();
        let rendu = [(1.0, 1.0), (0.93, 1.05), (0.80, 1.12)];
        let vue = Vue {
            ecart: 20.0,
            bordure: 70.0,
            angle: 0.1,
            biais: (0.0, 0.0),
            rendu,
        };
        let m = analyser(&photographier(&p, &vue, 3000, 2250), &p).unwrap();
        let neutre = Adjust::default();
        let (r, o) = corriger(&neutre, &neutre, &m.couleurs.unwrap());
        for a in [&r, &o] {
            for c in ["red", "green", "blue"] {
                assert!(a.get(c).unwrap() <= 1.0001, "{c} écrêté : {a:?}");
            }
        }
        for g in [80, 128, 180, 230] {
            let x = g as f32 / 255.0;
            for (ch, (gain, exposant)) in rendu.into_iter().enumerate() {
                let vu = gain * f64::from(o.curve(ch, x, None)).powf(exposant);
                let voulu = f64::from(r.curve(ch, x, None));
                assert!(
                    (vu - voulu).abs() < 0.02,
                    "gris {g}, canal {ch} : {vu:.3} au lieu de {voulu:.3}"
                );
            }
        }
    }

    #[test]
    fn une_photo_d_avant_un_deplacement_est_refusee() {
        let p = cote_a_cote();
        let vue = Vue {
            ecart: 0.0,
            bordure: 60.0,
            angle: 0.0,
            biais: (0.0, 0.0),
            rendu: NEUTRE,
        };
        let photo = photographier(&p, &vue, 2000, 1500);
        assert!(analyser(&photo, &p).is_ok());
        let e = analyser(&photo, &p.deplacee(40)).unwrap_err();
        assert!(e.contains(crate::i18n::tr(
            "cette photo montre une autre disposition des écrans : reprenez-la"
        )));
        assert!(analyser(b"pas une image", &p).is_err());
    }

    /// Une notification par-dessus deux codes : pas de mesure extrapolée.
    #[test]
    fn des_codes_caches_a_un_bout_sont_refuses() {
        let p = cote_a_cote();
        let vue = Vue {
            ecart: 30.0,
            bordure: 60.0,
            angle: 0.0,
            biais: (0.0, 0.0),
            rendu: NEUTRE,
        };
        let photo = photographier(&p, &vue, 2000, 1500);
        let mut img = image::load_from_memory(&photo).unwrap().to_rgb8();
        // Le haut de la référence, à gauche du bord commun.
        for y in 0..700 {
            for x in 0..1000 {
                img.put_pixel(x, y, image::Rgb([10; 3]));
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        let e = analyser(&out.into_inner(), &p).unwrap_err();
        assert!(e.contains("DP-4"), "{e}");
    }

    #[test]
    fn la_correction_se_compose_avec_les_reglages_en_place() {
        let avant = Adjust {
            red: 0.9,
            gamma: 1.1,
            gamma_blue: 0.95,
            ..Default::default()
        };
        let canaux = [
            Canal {
                gain: 0.95,
                exposant: 1.05,
            },
            Canal {
                gain: 0.9,
                exposant: 0.97,
            },
            Canal {
                gain: 0.85,
                exposant: 1.0,
            },
        ];
        let (_, apres) = corriger(&Adjust::default(), &avant, &canaux);
        for x in [0.2, 0.5, 0.8, 1.0] {
            for (ch, c) in canaux.iter().enumerate() {
                let voulu = avant.curve(ch, c.gain * f32::powf(x, c.exposant), None);
                assert!((apres.curve(ch, x, None) - voulu).abs() < 0.002);
            }
        }
    }

    #[test]
    fn trop_lumineux_la_reference_baisse() {
        let (mut r, mut o) = (Adjust::default(), Adjust::default());
        retoucher(&mut r, &mut o, Axe::Clarte, false, 0.1);
        assert!((o.red - 1.0).abs() < 1e-4 && (r.red - 1.0 / 1.1).abs() < 1e-4);
        retoucher(&mut r, &mut o, Axe::Chaleur, true, 0.02);
        assert!(o.gamma_red > 1.0 && o.gamma_blue < 1.0 && o.gamma_green == 1.0);
    }

    #[test]
    fn la_mire_tient_dans_les_deux_ecrans() {
        for p in [cote_a_cote(), dessous()] {
            let m = p.mire().unwrap();
            for autre in [false, true] {
                let e = p.place(autre);
                let zones = m
                    .coins()
                    .map(|(u, v)| (u, v, m.qr(), m.qr()))
                    .into_iter()
                    .chain((0..GRIS.len()).map(|i| m.gris(i)));
                for z in zones {
                    let (x, y, w, h) = p.rect_local(&m, autre, z);
                    assert!(w > 20 && h > 20, "{z:?}");
                    assert!(x >= 0 && y >= 0 && x + w <= e.w && y + h <= e.h, "{z:?}");
                }
            }
        }
    }
}
