//! Le graphe du mode scientifique : le repère (canvas) et ses fonctions.

use hyprdesk_calc::courbe::{self, Fenetre, Vue};
use hyprdesk_calc::format;
use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input, tooltip};
use iced::{
    Alignment, Color, Element, Event, Fill, Length, Pixels, Point, Rectangle, Renderer, Size,
    Theme, keyboard, mouse,
};

use super::style::Design;
use crate::app::{App, FONCTIONS, Message, champ_fonction};
use crate::langue::{fr, t};

/// Le repère, ses fonctions dessous : la liste défile au-delà d'un tiers de
/// la hauteur.
pub fn vue(app: &App, hauteur: f32) -> Element<'_, Message> {
    let repere = container(
        Canvas::new(Repere {
            app,
            design: app.design,
        })
        .width(Fill)
        .height(Fill),
    )
    .padding(1)
    .height(Fill)
    .style(app.design.carte());
    column![repere, fonctions(app, (hauteur * 0.34).max(96.0))]
        .spacing(10)
        .width(Fill)
        .height(Fill)
        .into()
}

fn fonctions(app: &App, hauteur: f32) -> Element<'_, Message> {
    let d = &app.design;
    let lignes = app.fonctions.iter().enumerate().map(|(i, f)| {
        let c = d.courbe(i);
        // La pastille montre ou cache la courbe.
        let pastille = button(text(if f.visible { "●" } else { "○" }).size(16).color(c))
            .padding([2, 6])
            .style(d.element(false))
            .on_press(Message::BasculerFonction(i));
        let mut col = column![
            row![
                pastille,
                text_input(t("ex. sin(x)"), &f.source)
                    .id(champ_fonction(i))
                    .on_input(move |s| Message::Fonction(i, s))
                    .size(15)
                    .padding([6, 4])
                    .style(d.champ()),
                button(text("×").size(16))
                    .padding([2, 8])
                    .style(d.element(false))
                    .on_press(Message::RetirerFonction(i)),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
        ];
        if let Some(e) = &f.erreur {
            col = col.push(text(e.as_str()).size(12).color(d.danger));
        }
        container(col).padding([2, 6]).style(d.carte()).into()
    });
    let actions = row![
        button(text(t("Ajouter une fonction")).size(13))
            .padding([4, 9])
            .style(d.element(false))
            .on_press_maybe((app.fonctions.len() < FONCTIONS).then_some(Message::AjouterFonction)),
        tooltip(
            button(text(t("Recentrer")).size(13))
                .padding([4, 9])
                .style(d.element(false))
                .on_press(Message::Vue(Vue::default())),
            container(
                text(t(
                    "Glisser pour se déplacer, molette pour zoomer (Maj : axe y seul, Ctrl : axe x seul)."
                ))
                .size(12),
            )
            .padding([6, 10])
            .max_width(320.0)
            .style(d.carte()),
            tooltip::Position::Top,
        ),
        Space::new().width(Fill),
        text(t("x en radians")).size(12).color(d.discret),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    column![
        container(scrollable(column(lignes).spacing(6)).height(Length::Shrink)).max_height(hauteur),
        actions,
    ]
    .spacing(6)
    .into()
}

struct Repere<'a> {
    app: &'a App,
    design: Design,
}

#[derive(Debug, Default)]
struct Geste {
    /// Dernière position du pointeur pendant un glissé.
    prise: Option<Point>,
    touches: keyboard::Modifiers,
}

/// Coordonnée du repère → pixel, bornée : un chemin ne reçoit jamais de
/// valeur infinie.
fn vers_pixel(f: &Fenetre, t: Size, x: f64, y: f64) -> Point {
    let px = (x - f.x0) / f.largeur() * f64::from(t.width);
    let py = (f.y1 - y) / f.hauteur() * f64::from(t.height);
    let h = f64::from(t.height);
    Point::new(px as f32, py.clamp(-4.0 * h, 5.0 * h) as f32)
}

impl Repere<'_> {
    fn fenetre(&self, t: Size) -> Fenetre {
        self.app
            .vue
            .fenetre(f64::from(t.width), f64::from(t.height))
    }

    fn point(&self, t: Size, p: Point) -> (f64, f64) {
        let f = self.fenetre(t);
        (
            f.x0 + f64::from(p.x / t.width) * f.largeur(),
            f.y1 - f64::from(p.y / t.height) * f.hauteur(),
        )
    }

    fn fond(&self, frame: &mut Frame) {
        let t = frame.size();
        let f = self.fenetre(t);
        let d = &self.design;
        let ligne = |frame: &mut Frame, a: Point, b: Point, c: Color, l: f32| {
            frame.stroke(
                &Path::line(a, b),
                Stroke::default().with_color(c).with_width(l),
            );
        };
        let etiquette = |frame: &mut Frame, s: String, p: Point| {
            frame.fill_text(canvas::Text {
                content: s,
                position: p,
                color: d.discret,
                size: Pixels(11.0),
                font: iced::Font::with_name("Mindlog"),
                ..Default::default()
            });
        };
        let zero = vers_pixel(&f, t, 0.0, 0.0);
        // Étiquettes le long des axes, ramenées au bord quand l'axe est hors
        // de vue.
        let axe_x = zero.y.clamp(0.0, t.height - 16.0);
        let axe_y = zero.x.clamp(0.0, t.width - 48.0);
        let px = courbe::graduation(f.largeur(), f64::from(t.width) / 80.0);
        let py = courbe::graduation(f.hauteur(), f64::from(t.height) / 60.0);
        let mut i = (f.x0 / px).ceil();
        while i * px <= f.x1 {
            let p = vers_pixel(&f, t, i * px, 0.0);
            ligne(
                frame,
                Point::new(p.x, 0.0),
                Point::new(p.x, t.height),
                d.trait_,
                1.0,
            );
            if i != 0.0 {
                let s = format::nombre(i * px, fr());
                etiquette(frame, s, Point::new(p.x + 3.0, axe_x + 2.0));
            }
            i += 1.0;
        }
        let mut i = (f.y0 / py).ceil();
        while i * py <= f.y1 {
            let p = vers_pixel(&f, t, 0.0, i * py);
            ligne(
                frame,
                Point::new(0.0, p.y),
                Point::new(t.width, p.y),
                d.trait_,
                1.0,
            );
            if i != 0.0 {
                let s = format::nombre(i * py, fr());
                etiquette(frame, s, Point::new(axe_y + 4.0, p.y - 14.0));
            }
            i += 1.0;
        }
        let axe = Color { a: 0.55, ..d.encre };
        if (0.0..=t.height).contains(&zero.y) {
            let (a, b) = (Point::new(0.0, zero.y), Point::new(t.width, zero.y));
            ligne(frame, a, b, axe, 1.4);
        }
        if (0.0..=t.width).contains(&zero.x) {
            let (a, b) = (Point::new(zero.x, 0.0), Point::new(zero.x, t.height));
            ligne(frame, a, b, axe, 1.4);
        }
        let ctx = self.app.contexte_graphe();
        for (n, fonction) in self.app.fonctions.iter().enumerate() {
            let Some(e) = fonction.expr.as_ref().filter(|_| fonction.visible) else {
                continue;
            };
            // Deux points par pixel.
            for m in courbe::tracer(e, &f, (t.width * 2.0) as usize, &ctx) {
                let chemin = Path::new(|p| {
                    for (i, (x, y)) in m.iter().enumerate() {
                        let q = vers_pixel(&f, t, *x, *y);
                        if i == 0 {
                            p.move_to(q);
                        } else {
                            p.line_to(q);
                        }
                    }
                });
                frame.stroke(
                    &chemin,
                    Stroke::default()
                        .with_color(d.courbe(n))
                        .with_width(2.2)
                        .with_line_join(canvas::LineJoin::Round),
                );
            }
        }
    }

    /// Le point de la courbe la plus proche, à l'abscisse du pointeur.
    fn viseur(&self, frame: &mut Frame, p: Point) {
        let t = frame.size();
        let f = self.fenetre(t);
        let (x, _) = self.point(t, p);
        let ctx = self.app.contexte_graphe();
        let proche = self
            .app
            .fonctions
            .iter()
            .enumerate()
            .filter(|(_, g)| g.visible)
            .filter_map(|(n, g)| Some((n, courbe::en(g.expr.as_ref()?, x, &ctx)?)))
            .map(|(n, y)| (n, y, vers_pixel(&f, t, x, y)))
            .min_by(|a, b| (a.2.y - p.y).abs().total_cmp(&(b.2.y - p.y).abs()));
        let Some((n, y, q)) = proche else { return };
        if !(0.0..=t.height).contains(&q.y) {
            return;
        }
        let d = &self.design;
        frame.fill(&Path::circle(q, 5.0), d.courbe(n));
        // Arrondi au pixel : plus de chiffres ne voudrait rien dire.
        let net = |v: f64, pixel: f64| {
            let n = (1.0 - pixel.log10().floor()).clamp(0.0, 12.0);
            let k = 10f64.powf(n);
            format::nombre((v * k).round() / k, fr())
        };
        let s = format!(
            "x = {}   y = {}",
            net(x, self.app.vue.ux),
            net(y, self.app.vue.uy)
        );
        let l = s.chars().count() as f32 * 7.2 + 16.0;
        let coin = Point::new(
            (q.x + 12.0).min(t.width - l - 6.0).max(6.0),
            if q.y > 40.0 { q.y - 34.0 } else { q.y + 12.0 },
        );
        frame.fill(
            &Path::rounded_rectangle(coin, Size::new(l, 24.0), 6.0.into()),
            d.releve,
        );
        frame.fill_text(canvas::Text {
            content: s,
            position: Point::new(coin.x + 8.0, coin.y + 4.0),
            color: d.encre,
            size: Pixels(13.0),
            font: iced::Font::with_name("Mindlog"),
            ..Default::default()
        });
    }
}

impl canvas::Program<Message> for Repere<'_> {
    type State = Geste;

    fn update(
        &self,
        geste: &mut Geste,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                geste.touches = *m;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                geste.prise = Some(cursor.position_in(bounds)?);
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                geste.prise.take().map(|_| canvas::Action::request_redraw())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let Some(avant) = geste.prise else {
                    return cursor.is_over(bounds).then(canvas::Action::request_redraw);
                };
                // Le glissé continue hors du repère.
                let p = cursor.position_from(bounds.position())?;
                geste.prise = Some(p);
                let v = self
                    .app
                    .vue
                    .glissee(f64::from(p.x - avant.x), f64::from(p.y - avant.y));
                Some(canvas::Action::publish(Message::Vue(v)).and_capture())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let p = cursor.position_in(bounds)?;
                let crans = match delta {
                    // Avec Maj, certains systèmes rendent un défilement horizontal.
                    mouse::ScrollDelta::Lines { x, y } => y + x,
                    mouse::ScrollDelta::Pixels { x, y } => (y + x) / 60.0,
                };
                let k = 0.85f64.powf(f64::from(crans.clamp(-5.0, 5.0)));
                let (x, y) = self.point(bounds.size(), p);
                let (fx, fy) = match (geste.touches.control(), geste.touches.shift()) {
                    (true, false) => (k, 1.0),
                    (false, true) => (1.0, k),
                    _ => (k, k),
                };
                let v = self.app.vue.zoomee(fx, fy, x, y);
                Some(canvas::Action::publish(Message::Vue(v)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        geste: &Geste,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut g = vec![
            self.app
                .dessin
                .draw(renderer, bounds.size(), |frame| self.fond(frame)),
        ];
        if geste.prise.is_none()
            && let Some(p) = cursor.position_in(bounds)
        {
            let mut frame = Frame::new(renderer, bounds.size());
            self.viseur(&mut frame, p);
            g.push(frame.into_geometry());
        }
        g
    }

    fn mouse_interaction(
        &self,
        geste: &Geste,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if geste.prise.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}
