//! Scènes vectorielles 2.5D ; le backend iced choisit wgpu ou le repli CPU.
use iced::widget::canvas::{self, Frame, Path, Stroke};
use iced::{Color, Point, Rectangle, Size, mouse};
use std::f32::consts::TAU;

use super::Msg;
use hyprdesk_screensaver::{Kind, Scene};

pub struct Art<'a> {
    pub scene: &'a Scene,
    pub t: f32,
    pub daylight: f32,
    pub reduced: bool,
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}
fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}
fn mix(a: Color, b: Color, k: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * k,
        a.g + (b.g - a.g) * k,
        a.b + (b.b - a.b) * k,
    )
}
fn hash(n: u32) -> f32 {
    let n = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let n = ((n >> ((n >> 28) + 4)) ^ n).wrapping_mul(277_803_737);
    ((n >> 22) ^ n) as f32 / u32::MAX as f32
}

/// Un repère fixe 1600×900, adapté par recadrage centré ; la composition
/// garde le personnage au milieu même en portrait.
struct Paint<'a> {
    f: &'a mut Frame,
    scale: f32,
    x: f32,
    y: f32,
}
impl Paint<'_> {
    fn pt(&self, x: f32, y: f32) -> Point {
        Point::new(self.x + x * self.scale, self.y + y * self.scale)
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let origin = self.pt(x, y);
        self.f
            .fill_rectangle(origin, Size::new(w * self.scale, h * self.scale), c);
    }
    fn circle(&mut self, x: f32, y: f32, r: f32, c: Color) {
        let center = self.pt(x, y);
        self.f.fill(&Path::circle(center, r * self.scale), c);
    }
    fn polygon(&mut self, pts: &[(f32, f32)], c: Color) {
        let path = Path::new(|p| {
            if let Some((&(x, y), rest)) = pts.split_first() {
                p.move_to(self.pt(x, y));
                for &(x, y) in rest {
                    p.line_to(self.pt(x, y));
                }
                p.close();
            }
        });
        self.f.fill(&path, c);
    }
    fn ellipse(&mut self, x: f32, y: f32, rx: f32, ry: f32, c: Color) {
        let pts: Vec<_> = (0..40)
            .map(|i| {
                let a = i as f32 / 40.0 * TAU;
                (x + a.cos() * rx, y + a.sin() * ry)
            })
            .collect();
        self.polygon(&pts, c);
    }
    fn stroke(&mut self, pts: &[(f32, f32)], width: f32, color: Color) {
        let path = Path::new(|p| {
            if let Some((&(x, y), rest)) = pts.split_first() {
                p.move_to(self.pt(x, y));
                for &(x, y) in rest {
                    p.line_to(self.pt(x, y));
                }
            }
        });
        self.f.stroke(
            &path,
            Stroke::default()
                .with_width(width * self.scale)
                .with_color(color),
        );
    }
}

impl canvas::Program<Msg> for Art<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let scale = (bounds.width / 1600.0).max(bounds.height / 900.0);
        let mut p = Paint {
            f: &mut frame,
            scale,
            x: (bounds.width - 1600.0 * scale) / 2.0,
            y: (bounds.height - 900.0 * scale) / 2.0,
        };
        let [r, g, b] = self.scene.accent;
        let accent = rgb(r, g, b);
        let t = if self.reduced { 0.0 } else { self.t };
        match self.scene.kind {
            Kind::Dream => dream(&mut p, t, self.daylight, accent, self.scene.rain),
            Kind::Flow => flow(&mut p, t, accent),
        }
        vec![frame.into_geometry()]
    }
}

fn flow(p: &mut Paint<'_>, t: f32, accent: Color) {
    p.rect(0.0, 0.0, 1600.0, 900.0, rgb(5, 12, 24));
    for n in 0..6 {
        let phase = n as f32 * 0.54;
        let pts: Vec<_> = (0..=96)
            .map(|i| {
                let x = i as f32 / 96.0 * 1600.0;
                let y = 450.0
                    + (x * 0.004 + phase + t * 0.17).sin() * 145.0
                    + (x * 0.009 - t * 0.11 + phase).cos() * 54.0
                    + (n as f32 - 2.5) * 32.0;
                (x, y)
            })
            .collect();
        let c = mix(accent, rgb(105, 91, 220), n as f32 / 8.0);
        for (width, a) in [(34.0, 0.025), (16.0, 0.07), (6.0, 0.25), (1.8, 0.85)] {
            p.stroke(&pts, width, alpha(c, a));
        }
    }
    for i in 0..55 {
        let x = (hash(i + 100) * 1600.0 + t * (3.0 + hash(i) * 7.0)).rem_euclid(1600.0);
        let y = hash(i + 200) * 900.0 + (t * 0.3 + i as f32).sin() * 18.0;
        p.circle(x, y, 0.8 + hash(i + 300) * 1.8, alpha(accent, 0.35));
    }
}

fn dream(p: &mut Paint<'_>, t: f32, day: f32, accent: Color, rain: bool) {
    let sky_top = mix(rgb(9, 18, 45), rgb(73, 135, 174), day);
    let sky_bottom = mix(rgb(32, 54, 91), rgb(232, 173, 137), day);
    for i in 0..36 {
        p.rect(
            0.0,
            i as f32 * 25.0,
            1600.0,
            26.0,
            mix(sky_top, sky_bottom, i as f32 / 35.0),
        );
    }
    let moon_x = 1100.0 + (t * 0.01).sin() * 45.0;
    for (r, a) in [(88.0, 0.035), (63.0, 0.07), (41.0, 0.95)] {
        p.circle(
            moon_x,
            145.0,
            r,
            alpha(mix(rgb(197, 226, 242), rgb(255, 232, 174), day), a),
        );
    }
    for i in 0..65 {
        let a = (0.25 + 0.25 * (t * 0.5 + i as f32).sin()) * (1.0 - day);
        p.circle(
            hash(i) * 1600.0,
            hash(i + 70) * 370.0,
            1.4,
            alpha(Color::WHITE, a),
        );
    }
    // Trois profondeurs de skyline ; les lumières s'allument au crépuscule.
    for layer in 0..3 {
        for i in 0..22 {
            let seed = i + layer * 27;
            let x = i as f32 * 80.0 - 30.0 + (t * 0.025).sin() * layer as f32 * 13.0;
            let h = 75.0 + hash(seed + 500) * (120.0 + layer as f32 * 70.0);
            let y = 620.0 - h;
            let w = 43.0 + hash(seed + 100) * 48.0;
            let c = mix(rgb(35, 60, 90), rgb(12, 24, 42), layer as f32 / 2.0);
            p.rect(x, y, w, h + 40.0, c);
            for j in 0..5 {
                for k in 0..5 {
                    let wx = x + 7.0 + k as f32 * 10.0;
                    let wy = y + 13.0 + j as f32 * 22.0;
                    if wx + 5.0 < x + w && wy + 8.0 < 620.0 && hash(seed * 31 + j * 7 + k) > 0.45 {
                        p.rect(
                            wx,
                            wy,
                            4.0,
                            8.0,
                            alpha(rgb(243, 197, 133), 0.68 * (1.0 - day)),
                        );
                    }
                }
            }
        }
    }
    // Fenêtre : pluie et reflets en avant-plan du paysage.
    if rain {
        for i in 0..100 {
            let x = (hash(i + 900) * 1600.0 - t * 22.0).rem_euclid(1600.0);
            let y = (hash(i + 1000) * 650.0 + t * (90.0 + hash(i) * 75.0)).rem_euclid(650.0);
            p.stroke(
                &[(x, y), (x - 11.0, y + 35.0)],
                1.7,
                alpha(rgb(162, 220, 244), 0.20),
            );
        }
    }
    let frame = rgb(12, 22, 38);
    p.rect(0.0, 0.0, 1600.0, 22.0, frame);
    p.rect(0.0, 610.0, 1600.0, 26.0, frame);
    for x in [340.0, 1260.0] {
        p.rect(x, 0.0, 17.0, 630.0, frame);
        p.rect(x + 17.0, 0.0, 3.0, 630.0, alpha(accent, 0.16));
    }
    p.rect(0.0, 636.0, 1600.0, 264.0, rgb(15, 23, 40));
    // Lueur ambiante sur les meubles.
    p.ellipse(800.0, 730.0, 460.0, 96.0, alpha(accent, 0.055));
    p.rect(165.0, 745.0, 1270.0, 24.0, rgb(63, 66, 83));
    p.rect(165.0, 769.0, 1270.0, 12.0, rgb(27, 35, 50));
    p.rect(240.0, 781.0, 19.0, 119.0, frame);
    p.rect(1345.0, 781.0, 19.0, 119.0, frame);

    // Silhouette originale, cheveux turquoise. Respiration, mèches et clignement.
    let breath = (t * 1.35).sin() * 3.0;
    let sway = (t * 1.1).sin() * 9.0;
    let hair = mix(accent, rgb(23, 81, 139), 0.45);
    let skin = rgb(232, 190, 173);
    p.ellipse(795.0, 720.0, 159.0, 75.0, rgb(10, 18, 32));
    p.polygon(
        &[
            (660.0, 744.0),
            (682.0, 630.0 + breath),
            (755.0, 599.0 + breath),
            (838.0, 599.0 + breath),
            (920.0, 641.0 + breath),
            (945.0, 744.0),
        ],
        rgb(41, 58, 83),
    );
    p.polygon(
        &[
            (751.0, 622.0 + breath),
            (772.0, 575.0 + breath),
            (819.0, 575.0 + breath),
            (842.0, 622.0 + breath),
            (798.0, 658.0 + breath),
        ],
        skin,
    );
    p.ellipse(799.0, 486.0 + breath, 114.0, 136.0, hair);
    p.polygon(
        &[
            (700.0, 464.0),
            (666.0, 570.0),
            (684.0 + sway, 674.0),
            (723.0, 632.0),
            (745.0, 506.0),
        ],
        hair,
    );
    p.polygon(
        &[
            (880.0, 459.0),
            (928.0, 558.0),
            (907.0 + sway, 686.0),
            (862.0, 622.0),
            (853.0, 506.0),
        ],
        hair,
    );
    p.ellipse(799.0, 504.0 + breath, 80.0, 100.0, skin);
    p.ellipse(775.0, 413.0 + breath, 83.0, 55.0, accent);
    p.polygon(
        &[
            (699.0, 452.0),
            (725.0, 389.0),
            (802.0, 380.0),
            (873.0, 407.0),
            (899.0, 465.0),
            (842.0, 441.0),
            (796.0, 479.0),
            (808.0, 423.0),
            (747.0, 475.0),
            (758.0, 433.0),
        ],
        accent,
    );
    p.stroke(
        &[(721.0, 440.0), (739.0, 415.0), (778.0, 397.0)],
        5.0,
        alpha(Color::WHITE, 0.22),
    );
    // Casque et visage.
    p.stroke(
        &[
            (697.0, 501.0),
            (699.0, 425.0),
            (741.0, 365.0),
            (797.0, 348.0),
            (858.0, 365.0),
            (901.0, 425.0),
            (902.0, 501.0),
        ],
        12.0,
        rgb(20, 31, 51),
    );
    for x in [698.0, 900.0] {
        p.ellipse(x, 510.0 + breath, 21.0, 42.0, rgb(24, 35, 56));
        p.ellipse(x, 510.0 + breath, 12.0, 27.0, mix(accent, hair, 0.3));
    }
    let blink = if t.rem_euclid(6.7) > 6.46 { 1.8 } else { 8.0 };
    for x in [769.0, 829.0] {
        p.ellipse(x, 505.0 + breath, 14.0, blink, rgb(37, 46, 61));
        if blink > 2.0 {
            p.circle(x, 506.0 + breath, 5.0, accent);
            p.circle(x + 2.0, 502.0 + breath, 2.2, Color::WHITE);
        }
    }
    p.stroke(
        &[
            (791.0, 551.0 + breath),
            (798.0, 554.0 + breath),
            (807.0, 551.0 + breath),
        ],
        2.5,
        rgb(147, 90, 90),
    );
    p.ellipse(
        753.0,
        530.0 + breath,
        14.0,
        6.0,
        alpha(rgb(230, 120, 132), 0.23),
    );
    p.ellipse(
        844.0,
        530.0 + breath,
        14.0,
        6.0,
        alpha(rgb(230, 120, 132), 0.23),
    );

    // Laptop, éclairage indirect, tasse et vapeur.
    p.polygon(
        &[
            (673.0, 615.0),
            (922.0, 615.0),
            (895.0, 747.0),
            (695.0, 747.0),
        ],
        rgb(27, 39, 58),
    );
    p.polygon(
        &[
            (680.0, 621.0),
            (915.0, 621.0),
            (891.0, 739.0),
            (701.0, 739.0),
        ],
        rgb(40, 62, 82),
    );
    p.circle(798.0, 682.0, 15.0, alpha(accent, 0.6));
    p.rect(680.0, 745.0, 236.0, 8.0, rgb(95, 119, 130));
    p.ellipse(1028.0, 745.0, 47.0, 8.0, rgb(8, 18, 30));
    p.rect(1000.0, 696.0, 50.0, 43.0, rgb(162, 191, 201));
    p.ellipse(1025.0, 696.0, 25.0, 7.0, rgb(65, 48, 47));
    p.ellipse(1058.0, 717.0, 12.0, 14.0, rgb(162, 191, 201));
    p.ellipse(1058.0, 717.0, 7.0, 9.0, rgb(15, 23, 40));
    for i in 0..3 {
        let pts: Vec<_> = (0..18)
            .map(|j| {
                let f = j as f32 / 17.0;
                (
                    1012.0 + i as f32 * 13.0 + (t + f * 5.0 + i as f32).sin() * 8.0 * f,
                    685.0 - f * 70.0,
                )
            })
            .collect();
        p.stroke(&pts, 2.0, alpha(rgb(200, 230, 241), 0.13));
    }
    // Vignette basse, sans texte fixe pour limiter les marques OLED.
    for i in 0..12 {
        p.rect(
            0.0,
            780.0 + i as f32 * 10.0,
            1600.0,
            10.0,
            alpha(Color::BLACK, i as f32 * 0.025),
        );
    }
}

/// Lumière circadienne continue, 0 la nuit et 1 à midi.
pub fn daylight(hour: f32) -> f32 {
    ((hour - 6.0) / 24.0 * TAU).sin().max(0.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn day_cycle() {
        assert_eq!(super::daylight(0.0), 0.0);
        assert!((super::daylight(12.0) - 1.0).abs() < 0.001);
        assert!(super::daylight(18.0) < 0.001);
    }
}
