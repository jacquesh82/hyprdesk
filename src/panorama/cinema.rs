//! Mode Cinéma du lecteur Vidéo : le lecteur prend toute la hauteur du
//! Panorama au format réel de l'image (2,39:1 d'un film en Scope…), les
//! colonnes autour s'effacent. Le format se mesure sur l'image affichée :
//! les bandes noires que le lecteur 16:9 ajoute autour du film disparaissent,
//! sans rien rogner ni agrandir la fenêtre au-delà du bandeau (elle
//! déborderait sur l'écran voisin).

use super::layout::Rect;

/// Marge laissée de chaque côté du cadre : on y touche pour quitter le mode.
pub const MARGIN: f32 = 48.0;

/// Formats d'image courants : une mesure proche s'y range.
const RATIOS: &[f32] = &[4.0 / 3.0, 16.0 / 9.0, 1.85, 2.0, 2.2, 2.35, 2.39, 2.76];

/// Valeur d'un canal en deçà de laquelle un pixel compte pour noir.
const DARK: u8 = 28;

/// Cadre du lecteur en Mode Cinéma sur une surface `w`×`h` : toute la
/// hauteur (paysage) ou toute la largeur (portrait) au format `aspect`,
/// centré, en gardant `MARGIN` de part et d'autre.
pub fn rect(w: f32, h: f32, aspect: f32) -> Rect {
    let aspect = aspect.clamp(0.5, 4.0);
    let (cw, ch) = if w >= h {
        let room = (w - 2.0 * MARGIN).max(1.0);
        if h * aspect <= room {
            (h * aspect, h)
        } else {
            (room, room / aspect)
        }
    } else {
        let room = (h - 2.0 * MARGIN).max(1.0);
        if w / aspect <= room {
            (w, w / aspect)
        } else {
            (room * aspect, room)
        }
    };
    Rect {
        x: (w - cw) / 2.0,
        y: (h - ch) / 2.0,
        w: cw,
        h: ch,
    }
}

/// Image RGB décodée d'un PPM binaire (`grim -t ppm`).
struct Rgb<'a> {
    w: usize,
    h: usize,
    px: &'a [u8],
}

impl Rgb<'_> {
    fn dark(&self, x: usize, y: usize) -> bool {
        let i = (y * self.w + x) * 3;
        self.px[i] <= DARK && self.px[i + 1] <= DARK && self.px[i + 2] <= DARK
    }
}

fn parse_ppm(data: &[u8]) -> Option<Rgb<'_>> {
    // En-tête : P6, largeur, hauteur, valeur max, séparés de blancs
    // (commentaires `#` possibles), puis un blanc et les pixels.
    let mut fields = Vec::with_capacity(4);
    let mut i = 0;
    while fields.len() < 4 {
        while i < data.len() && (data[i].is_ascii_whitespace() || data[i] == b'#') {
            if data[i] == b'#' {
                while i < data.len() && data[i] != b'\n' {
                    i += 1;
                }
            }
            i += 1;
        }
        let start = i;
        while i < data.len() && !data[i].is_ascii_whitespace() {
            i += 1;
        }
        if start == i {
            return None;
        }
        fields.push(std::str::from_utf8(&data[start..i]).ok()?);
    }
    if fields[0] != "P6" || fields[3] != "255" {
        return None;
    }
    let (w, h): (usize, usize) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let px = data.get(i + 1..i + 1 + w * h * 3)?;
    (w > 0 && h > 0).then_some(Rgb { w, h, px })
}

/// Format de l'image dans une capture PPM : la partie qui n'est pas noire
/// (bandes du haut, du bas et des côtés écartées). `None` : image noire,
/// ou à peu près (fondu, générique), donc rien de sûr.
pub fn measure(ppm: &[u8]) -> Option<f32> {
    let img = parse_ppm(ppm)?;
    // Une ligne (colonne) est une bande si presque tous ses pixels sont
    // noirs : un sous-titre posé dans la bande la laisse sombre à 97 %.
    let row_dark = |y: usize| {
        let n = (0..img.w).step_by(2).filter(|&x| img.dark(x, y)).count();
        n as f32 >= 0.97 * img.w.div_ceil(2) as f32
    };
    let col_dark = |x: usize| {
        let n = (0..img.h).step_by(2).filter(|&y| img.dark(x, y)).count();
        n as f32 >= 0.97 * img.h.div_ceil(2) as f32
    };
    let top = (0..img.h).find(|&y| !row_dark(y))?;
    let bottom = (0..img.h).rev().find(|&y| !row_dark(y))?;
    let left = (0..img.w).find(|&x| !col_dark(x))?;
    let right = (0..img.w).rev().find(|&x| !col_dark(x))?;
    let (cw, ch) = ((right - left + 1) as f32, (bottom - top + 1) as f32);
    if cw < 0.25 * img.w as f32 || ch < 0.25 * img.h as f32 {
        return None;
    }
    let frame = img.w as f32 / img.h as f32;
    let a = cw / ch;
    // Pas de bande : le format du cadre, tel quel.
    if (a - frame).abs() / frame < 0.02 {
        return Some(frame);
    }
    let near = RATIOS
        .iter()
        .copied()
        .min_by(|p, q| ((a - p).abs() / p).total_cmp(&((a - q).abs() / q)))?;
    Some(if (a - near).abs() / near < 0.015 {
        near
    } else {
        a
    })
}

/// Médiane des mesures valables (un sous-titre ou une scène sombre faussent
/// une capture, rarement trois).
pub fn median(mut v: Vec<f32>) -> Option<f32> {
    v.retain(|a| a.is_finite() && *a > 0.0);
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Mesure le format de l'image affichée dans `zone` (coordonnées globales) :
/// trois captures à 300 ms d'écart, la médiane. Bloquant (~1 s).
pub fn measure_zone(zone: (i32, i32, i32, i32)) -> Option<f32> {
    let (x, y, w, h) = zone;
    let mut found = Vec::new();
    for i in 0..3 {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        let out = std::process::Command::new("grim")
            .args(["-t", "ppm", "-g", &format!("{x},{y} {w}x{h}"), "-"])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        found.extend(measure(&out.stdout));
    }
    median(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Image `w`×`h` noire, avec un rectangle clair `(x, y, cw, ch)`.
    fn ppm(w: usize, h: usize, content: (usize, usize, usize, usize)) -> Vec<u8> {
        let mut v = format!("P6\n# grim\n{w} {h}\n255\n").into_bytes();
        let (cx, cy, cw, ch) = content;
        for y in 0..h {
            for x in 0..w {
                let on = (cx..cx + cw).contains(&x) && (cy..cy + ch).contains(&y);
                // Contenu sombre par endroits : seules des bandes entières comptent.
                let lum = if on {
                    if (x + y) % 7 == 0 { 10 } else { 140 }
                } else {
                    4
                };
                v.extend([lum, lum, lum]);
            }
        }
        v
    }

    #[test]
    fn film_scope_dans_un_lecteur_16_9() {
        // 1280×720 : film 2,39:1 = 1280×536, bandes de 92 px.
        let a = measure(&ppm(1280, 720, (0, 92, 1280, 536))).unwrap();
        assert_eq!(a, 2.39);
        // Sans bande : le format du cadre.
        let a = measure(&ppm(1280, 720, (0, 0, 1280, 720))).unwrap();
        assert!((a - 16.0 / 9.0).abs() < 1e-3);
        // 4:3 entre deux bandes verticales.
        let a = measure(&ppm(1280, 720, (160, 0, 960, 720))).unwrap();
        assert!((a - 4.0 / 3.0).abs() < 1e-3);
        // Hors des formats courants : la mesure telle quelle.
        let a = measure(&ppm(1000, 500, (0, 100, 1000, 300))).unwrap();
        assert!((a - 1000.0 / 300.0).abs() < 1e-3);
    }

    #[test]
    fn sous_titre_dans_la_bande_et_image_noire() {
        let mut img = ppm(640, 360, (0, 46, 640, 268));
        // Un sous-titre de 12 px de large dans la bande du bas.
        let hdr = "P6\n# grim\n640 360\n255\n".len();
        for x in 300..312 {
            let i = hdr + (340 * 640 + x) * 3;
            img[i..i + 3].copy_from_slice(&[230, 230, 230]);
        }
        assert_eq!(measure(&img), Some(2.39));
        assert_eq!(measure(&ppm(640, 360, (0, 0, 0, 0))), None);
        assert_eq!(measure(b"P5\n2 2\n255\n...."), None);
        assert_eq!(measure(b"P6\n2 2\n255\n.."), None);
    }

    #[test]
    fn cadre_sur_le_bandeau() {
        // Bandeau 1600×450 : un film Scope prend 1076×450, centré.
        let r = rect(1600.0, 450.0, 2.39);
        assert!((r.w - 1075.5).abs() < 0.1 && r.h == 450.0 && r.y == 0.0);
        assert!((r.x - (1600.0 - r.w) / 2.0).abs() < 0.01);
        // Format trop large : la marge reste, la hauteur suit.
        let r = rect(1600.0, 450.0, 4.0);
        assert_eq!(r.w, 1600.0 - 2.0 * MARGIN);
        assert!((r.h - r.w / 4.0).abs() < 0.01);
        // Portrait : toute la largeur.
        let r = rect(450.0, 1600.0, 2.39);
        assert_eq!(r.w, 450.0);
        assert!((r.h - 450.0 / 2.39).abs() < 0.01);
        assert_eq!(median(vec![2.39, f32::NAN, 1.78, 2.4]), Some(2.39));
        assert_eq!(median(vec![]), None);
    }
}
