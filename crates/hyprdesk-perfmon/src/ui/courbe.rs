//! Courbe d'un historique (canvas) : aire remplie sous une ligne, grille
//! légère, échelle fixe (pourcentages) ou suivant le maximum (débits).

use iced::widget::canvas::{self, Frame, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Theme, mouse};

use hyprdesk_perfmon::historique::Anneau;

pub struct Courbe<'a> {
    pub series: Vec<(&'a Anneau, Color)>,
    /// Valeur du haut ; `None` : le maximum des séries.
    pub echelle: Option<f32>,
    pub grille: Color,
}

impl<Message> canvas::Program<Message> for Courbe<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, b.size());
        let (w, h) = (b.width, b.height);
        for i in 1..4 {
            let y = h * i as f32 / 4.0;
            f.stroke(
                &Path::line(Point::new(0.0, y), Point::new(w, y)),
                Stroke::default().with_color(self.grille).with_width(1.0),
            );
        }
        let haut = self
            .echelle
            .unwrap_or_else(|| {
                self.series
                    .iter()
                    .map(|(a, _)| a.maximum())
                    .fold(0.0, f32::max)
                    * 1.15
            })
            .max(f32::EPSILON);
        for (a, c) in &self.series {
            let n = a.capacite().max(2);
            let pas = w / (n - 1) as f32;
            let debut = n - a.valeurs().len();
            let pts: Vec<Point> = a
                .valeurs()
                .enumerate()
                .map(|(i, v)| {
                    Point::new(
                        (debut + i) as f32 * pas,
                        h - (v / haut).clamp(0.0, 1.0) * (h - 2.0) - 1.0,
                    )
                })
                .collect();
            if pts.len() < 2 {
                continue;
            }
            let ligne = Path::new(|p| {
                p.move_to(pts[0]);
                for q in &pts[1..] {
                    p.line_to(*q);
                }
            });
            let aire = Path::new(|p| {
                p.move_to(Point::new(pts[0].x, h));
                for q in &pts {
                    p.line_to(*q);
                }
                p.line_to(Point::new(pts[pts.len() - 1].x, h));
                p.close();
            });
            f.fill(&aire, Color { a: 0.18, ..*c });
            f.stroke(&ligne, Stroke::default().with_color(*c).with_width(1.6));
        }
        vec![f.into_geometry()]
    }
}
