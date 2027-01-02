//! La visionneuse d'un modèle 3D, pour iced : glisser le fait tourner,
//! le bouton droit ou du milieu (ou deux doigts) le déplace, la molette (ou
//! l'écart des doigts) le grossit, un double clic revient au départ.
//!
//! Le widget se suffit : ni message, ni état chez l'hôte. Le dessin se fait
//! dans un fil à part, un à la fois, vers le regard du moment ; vif pendant
//! le geste, lissé une fois la main arrêtée.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use iced_core::image::{self, FilterMethod, Handle, Image};
use iced_core::widget::{Tree, Widget, tree};
use iced_core::{
    Bytes, Clipboard, Element, Event, Layout, Length, Point, Rectangle, Shell, Size, Vector,
    layout, mouse, renderer, touch, window,
};

use crate::modele::Modèle;
use crate::rendu::Pixels;
use crate::rendu3d::{self, Regard};

/// iced_wgpu dessine tout de suite une image plus petite ; au-delà, elle
/// arrive en retard et l'animation clignote. L'image est coupée en bandes.
const BANDE_OCTETS: usize = 2 * 1024 * 1024;
/// Après un cran de molette, l'image reste vive ce temps-là.
const REPOS: Duration = Duration::from_millis(140);
/// Entre deux regards sur le fil de dessin.
const ATTENTE: Duration = Duration::from_millis(4);
/// Pixels de l'image lissée au plus, et points calculés par pixel d'écran.
const PIXELS_MAX: f32 = 6_000_000.0;

/// Le modèle, à la taille de la place donnée.
pub struct Visionneuse {
    modèle: Arc<Modèle>,
    opacité: f32,
    attente: Option<Handle>,
}

pub fn visionneuse(modèle: Arc<Modèle>) -> Visionneuse {
    Visionneuse {
        modèle,
        opacité: 1.0,
        attente: None,
    }
}

impl Visionneuse {
    pub fn opacité(mut self, a: f32) -> Self {
        self.opacité = a;
        self
    }

    /// Une image (en pixels) du modèle vu au départ : elle tient la place
    /// jusqu'au premier dessin.
    pub fn attente(mut self, image: Handle) -> Self {
        self.attente = Some(image);
        self
    }
}

/// Ce qu'une image montre : si rien n'a changé, elle reste.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Demande {
    regard: Regard,
    l: u32,
    h: u32,
    finesse: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Main {
    Tourne(Point),
    Glisse(Point),
}

/// Un dessin dans son fil ; oublié, il s'arrête.
struct Dessin {
    demande: Demande,
    début: Instant,
    rendu: mpsc::Receiver<Option<Pixels>>,
    garder: Arc<AtomicBool>,
}

impl Drop for Dessin {
    fn drop(&mut self) {
        self.garder.store(false, Ordering::Relaxed);
    }
}

struct État {
    modèle: Arc<Modèle>,
    regard: Regard,
    main: Option<Main>,
    doigts: Vec<(touch::Finger, Point)>,
    dernier_clic: Option<mouse::Click>,
    /// Dernier cran de molette.
    molette: Option<Instant>,
    /// L'image montrée, de haut en bas : bandes et nombre de lignes.
    bandes: Vec<(Handle, u32)>,
    montrée: Option<Demande>,
    dessin: Option<Dessin>,
    /// Pixels de l'image vive par point : moins sur une machine lente.
    densité: f32,
    /// Le dessin a échoué : on ne recommence pas sans fin.
    échec: Option<Demande>,
}

impl État {
    fn new(modèle: &Arc<Modèle>) -> État {
        État {
            modèle: modèle.clone(),
            regard: Regard::default(),
            main: None,
            doigts: Vec::new(),
            dernier_clic: None,
            molette: None,
            bandes: Vec::new(),
            montrée: None,
            dessin: None,
            densité: 1.0,
            échec: None,
        }
    }

    fn bouge(&self, now: Instant) -> bool {
        self.main.is_some()
            || !self.doigts.is_empty()
            || self
                .molette
                .is_some_and(|t| now.saturating_duration_since(t) < REPOS)
    }

    /// L'image qu'il faudrait maintenant dans cette place.
    fn voulue(&self, place: Size, now: Instant) -> Demande {
        let (densité, finesse) = if self.bouge(now) {
            (self.densité, 1)
        } else {
            (2.0, 2)
        };
        let plafond = (PIXELS_MAX / (place.width * place.height).max(1.0)).sqrt();
        let d = densité.min(plafond);
        Demande {
            regard: self.regard,
            l: ((place.width * d) as u32).clamp(1, 8192),
            h: ((place.height * d) as u32).clamp(1, 8192),
            finesse,
        }
    }

    /// Reprend le dessin fini, et lance le suivant s'il en faut un. Rend
    /// quand regarder de nouveau.
    fn avancer(&mut self, place: Size, now: Instant) -> Option<Instant> {
        // Un lissage est long : si la vue a changé, il ne retient pas le geste.
        // Une image vive va au bout, sinon un geste continu ne montrerait rien.
        if self
            .dessin
            .as_ref()
            .is_some_and(|d| d.demande.finesse > 1 && d.demande.regard != self.regard)
        {
            self.dessin = None;
        }
        if let Some(Dessin {
            demande: d,
            début,
            rendu,
            ..
        }) = &self.dessin
        {
            match rendu.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return Some(now + ATTENTE),
                Ok(Some(p)) => {
                    if d.finesse == 1 {
                        let ms = début.elapsed().as_secs_f32() * 1000.0;
                        if ms > 24.0 {
                            self.densité = (self.densité * 0.8).max(0.4);
                        } else if ms < 9.0 {
                            self.densité = (self.densité * 1.15).min(2.0);
                        }
                    }
                    self.montrée = Some(*d);
                    self.bandes = bandes(p);
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.échec = Some(*d),
            }
            self.dessin = None;
        }
        let d = self.voulue(place, now);
        // Après la molette, rien d'autre ne réveille : il reste à lisser.
        let repos = self.molette.map(|t| t + REPOS).filter(|t| *t > now);
        if self.montrée == Some(d) || self.échec == Some(d) {
            return repos;
        }
        // La main ne bouge plus mais tient encore : la même vue suffit, même
        // si la densité a changé entre-temps.
        if self.bouge(now)
            && self
                .montrée
                .is_some_and(|m| m.regard == d.regard && m.finesse >= d.finesse)
        {
            return repos;
        }
        let (tx, rendu) = mpsc::channel();
        let garder = Arc::new(AtomicBool::new(true));
        let (m, g) = (self.modèle.clone(), garder.clone());
        std::thread::spawn(move || {
            let _ = tx.send(rendu3d::dessiner(
                &m,
                &d.regard,
                d.l,
                d.h,
                d.finesse,
                &|| g.load(Ordering::Relaxed),
            ));
        });
        self.dessin = Some(Dessin {
            demande: d,
            début: now,
            rendu,
            garder,
        });
        Some(now + ATTENTE)
    }

    /// Un doigt tourne ; deux grossissent et déplacent.
    fn doigt(&mut self, id: touch::Finger, vers: Point, côté: f32) {
        let Some(i) = self.doigts.iter().position(|(d, _)| *d == id) else {
            return;
        };
        let avant = self.doigts[i].1;
        self.doigts[i].1 = vers;
        let (dx, dy) = ((vers.x - avant.x) / côté, (vers.y - avant.y) / côté);
        match self.doigts.len() {
            1 => self.regard.tourner(dx, dy),
            2 => {
                let autre = self.doigts[1 - i].1;
                let écart = avant.distance(autre);
                if écart > 1.0 {
                    self.regard.grossir(vers.distance(autre) / écart);
                }
                // Le milieu des deux doigts n'a fait que la moitié du chemin.
                self.regard.glisser(dx / 2.0, dy / 2.0);
            }
            _ => {}
        }
    }
}

/// Une image coupée en bandes, sans recopie.
fn bandes(p: Pixels) -> Vec<(Handle, u32)> {
    let ligne = p.largeur.max(1) as usize * 4;
    let bande = ((BANDE_OCTETS - 1) / ligne).max(1) * ligne;
    let o = Bytes::from(p.rgba);
    (0..o.len())
        .step_by(bande)
        .map(|i| {
            let b = o.slice(i..(i + bande).min(o.len()));
            let lignes = (b.len() / ligne) as u32;
            (Handle::from_rgba(p.largeur, lignes, b), lignes)
        })
        .collect()
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Visionneuse
where
    Renderer: image::Renderer<Handle = Handle>,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<État>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(État::new(&self.modèle))
    }

    fn diff(&self, tree: &mut Tree) {
        let e = tree.state.downcast_mut::<État>();
        // Un autre modèle : on le regarde d'en face, comme le premier.
        if !Arc::ptr_eq(&e.modèle, &self.modèle) {
            *e = État::new(&self.modèle);
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let e = tree.state.downcast_mut::<État>();
        let place = layout.bounds();
        let côté = place.width.min(place.height).max(1.0);
        let dessus = cursor.position_over(place);
        let pris = match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                if place.width >= 1.0
                    && place.height >= 1.0
                    && let Some(t) = e.avancer(place.size(), *now)
                {
                    shell.request_redraw_at(t);
                }
                return;
            }
            Event::Mouse(mouse::Event::ButtonPressed(b)) => match (dessus, b) {
                (Some(p), mouse::Button::Left) => {
                    let clic = mouse::Click::new(p, mouse::Button::Left, e.dernier_clic);
                    e.dernier_clic = Some(clic);
                    if clic.kind() == mouse::click::Kind::Double {
                        e.regard = Regard::default();
                    } else {
                        e.main = Some(Main::Tourne(p));
                    }
                    true
                }
                (Some(p), mouse::Button::Right | mouse::Button::Middle) => {
                    e.main = Some(Main::Glisse(p));
                    true
                }
                _ => false,
            },
            Event::Mouse(mouse::Event::ButtonReleased(_)) => e.main.take().is_some(),
            // Le geste continue hors de la place.
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                match (e.main, cursor.land().position()) {
                    (Some(Main::Tourne(a)), Some(p)) => {
                        e.regard.tourner((p.x - a.x) / côté, (p.y - a.y) / côté);
                        e.main = Some(Main::Tourne(p));
                        true
                    }
                    (Some(Main::Glisse(a)), Some(p)) => {
                        e.regard.glisser((p.x - a.x) / côté, (p.y - a.y) / côté);
                        e.main = Some(Main::Glisse(p));
                        true
                    }
                    _ => false,
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if dessus.is_some() => {
                let crans = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
                };
                e.regard.grossir(1.15f32.powf(crans.clamp(-10.0, 10.0)));
                e.molette = Some(Instant::now());
                true
            }
            Event::Touch(touch::Event::FingerPressed { id, position })
                if place.contains(*position) =>
            {
                e.doigts.push((*id, *position));
                true
            }
            Event::Touch(touch::Event::FingerMoved { id, position })
                if e.doigts.iter().any(|(d, _)| d == id) =>
            {
                e.doigt(*id, *position, côté);
                true
            }
            Event::Touch(
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
            ) => {
                let n = e.doigts.len();
                e.doigts.retain(|(d, _)| d != id);
                e.doigts.len() < n
            }
            _ => false,
        };
        if pris {
            shell.capture_event();
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let e = tree.state.downcast_ref::<État>();
        let place = layout.bounds();
        let (bandes, l, h) = match (e.montrée, &self.attente) {
            (Some(d), _) => (e.bandes.as_slice(), d.l, d.h),
            (None, Some(image @ Handle::Rgba { width, height, .. })) => {
                (&[(image.clone(), *height)][..], *width, *height)
            }
            (None, _) => return,
        };
        let Some(vu) = place.intersection(viewport) else {
            return;
        };
        // La place a pu changer depuis : l'image garde ses proportions.
        let k = (place.width / l as f32).min(place.height / h as f32);
        let taille = Size::new(l as f32 * k, h as f32 * k);
        let coin = place.position()
            + Vector::new(
                (place.width - taille.width) / 2.0,
                (place.height - taille.height) / 2.0,
            );
        let mut y = coin.y;
        for (b, lignes) in bandes {
            let h = *lignes as f32 * k;
            renderer.draw_image(
                Image::new(b.clone())
                    .filter_method(FilterMethod::Linear)
                    .opacity(self.opacité),
                Rectangle::new(Point::new(coin.x, y), Size::new(taille.width, h)),
                vu,
            );
            y += h;
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<État>().main.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::None
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Visionneuse> for Element<'a, Message, Theme, Renderer>
where
    Renderer: image::Renderer<Handle = Handle> + 'a,
    Message: 'a,
    Theme: 'a,
{
    fn from(v: Visionneuse) -> Self {
        Element::new(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modele::{décoder, essais::carré};

    fn état() -> État {
        État::new(&Arc::new(décoder(&carré("", ""), &|| true).unwrap()))
    }

    /// Laisse finir le dessin en cours, puis avance.
    fn jusqu_au_repos(e: &mut État, place: Size, now: Instant) {
        for _ in 0..2000 {
            if e.avancer(place, now).is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("le dessin ne finit pas");
    }

    #[test]
    fn vif_pendant_le_geste_puis_lissé() {
        let (mut e, place, now) = (état(), Size::new(80.0, 50.0), Instant::now());
        jusqu_au_repos(&mut e, place, now);
        let d = e.montrée.unwrap();
        assert_eq!((d.l, d.h, d.finesse), (160, 100, 2));
        assert_eq!(e.bandes.iter().map(|(_, n)| n).sum::<u32>(), 100);
        // Le geste : une image vive du nouveau regard.
        e.main = Some(Main::Tourne(Point::ORIGIN));
        e.regard.tourner(0.1, 0.0);
        jusqu_au_repos(&mut e, place, now);
        let d = e.montrée.unwrap();
        assert_eq!((d.regard, d.finesse), (e.regard, 1));
        // La main lâchée : lissée de nouveau, puis plus rien à faire.
        e.main = None;
        jusqu_au_repos(&mut e, place, now);
        assert_eq!(e.montrée.unwrap().finesse, 2);
        assert!(e.dessin.is_none());
    }

    #[test]
    fn la_molette_laisse_lisser_après_un_repos() {
        let (mut e, place, now) = (état(), Size::new(40.0, 40.0), Instant::now());
        jusqu_au_repos(&mut e, place, now);
        e.regard.grossir(1.5);
        e.molette = Some(now);
        // Le réveil demandé tombe à la fin du repos, pas avant.
        let réveil = loop {
            match e.avancer(place, now) {
                Some(t) if t == now + REPOS => break t,
                Some(_) => std::thread::sleep(Duration::from_millis(1)),
                None => panic!("resterait vive"),
            }
        };
        assert_eq!(e.montrée.unwrap().finesse, 1);
        jusqu_au_repos(&mut e, place, réveil);
        assert_eq!(e.montrée.unwrap().finesse, 2);
    }

    /// La densité tenue : la dernière image vive est déjà la bonne, et il
    /// faut quand même se réveiller pour lisser.
    #[test]
    fn la_molette_réveille_même_sans_autre_image() {
        let (mut e, place, now) = (état(), Size::new(40.0, 40.0), Instant::now());
        e.molette = Some(now);
        e.montrée = Some(e.voulue(place, now));
        assert_eq!(e.avancer(place, now), Some(now + REPOS));
        jusqu_au_repos(&mut e, place, now + REPOS);
        assert_eq!(e.montrée.unwrap().finesse, 2);
        assert_eq!(e.avancer(place, now + REPOS), None);
    }

    /// Un geste n'attend pas la fin d'un lissage ; une image vive, elle, finit.
    #[test]
    fn le_geste_abandonne_le_lissage() {
        let (mut e, place, now) = (état(), Size::new(80.0, 50.0), Instant::now());
        e.avancer(place, now);
        let lissage = e.dessin.as_ref().unwrap().garder.clone();
        e.main = Some(Main::Tourne(Point::ORIGIN));
        e.regard.tourner(0.1, 0.0);
        e.avancer(place, now);
        assert!(!lissage.load(Ordering::Relaxed));
        let d = e.dessin.as_ref().unwrap();
        assert_eq!((d.demande.finesse, d.demande.regard), (1, e.regard));
        let vive = d.garder.clone();
        e.regard.tourner(0.1, 0.0);
        e.avancer(place, now);
        // Encore en cours, ou finie et montrée : jamais abandonnée.
        assert!(vive.load(Ordering::Relaxed) || e.montrée.is_some());
        // Le widget parti, son dessin s'arrête.
        let reste = e.dessin.as_ref().unwrap().garder.clone();
        drop(e);
        assert!(!reste.load(Ordering::Relaxed));
    }

    /// De vrais événements, comme d'une fenêtre.
    #[test]
    fn souris() {
        let m = état().modèle;
        let mut v = visionneuse(m);
        let w: &mut dyn Widget<(), (), ()> = &mut v;
        let mut tree = Tree {
            tag: w.tag(),
            state: w.state(),
            children: Vec::new(),
        };
        let node = layout::Node::new(Size::new(200.0, 100.0));
        let vue = Rectangle::with_size(Size::new(200.0, 100.0));
        let mut envoie = |ev: mouse::Event, p: Point| {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            w.update(
                &mut tree,
                &Event::Mouse(ev),
                Layout::new(&node),
                mouse::Cursor::Available(p),
                &(),
                &mut iced_core::clipboard::Null,
                &mut shell,
                &vue,
            );
            let pris = shell.is_event_captured();
            (tree.state.downcast_ref::<État>().regard, pris)
        };
        let appui = mouse::Event::ButtonPressed(mouse::Button::Left);
        let lâche = mouse::Event::ButtonReleased(mouse::Button::Left);
        let va = |position| mouse::Event::CursorMoved { position };
        let (a, loin) = (Point::new(50.0, 50.0), Point::new(260.0, 50.0));
        // Sans appui, le pointeur passe sans rien tourner.
        assert_eq!(envoie(va(a), a), (Regard::default(), false));
        envoie(appui, a);
        let (tourné, pris) = envoie(va(loin), loin);
        assert!(pris && tourné.tour != Regard::default().tour);
        envoie(lâche, loin);
        let delta = mouse::ScrollDelta::Lines { x: 0.0, y: 2.0 };
        let (gros, _) = envoie(mouse::Event::WheelScrolled { delta }, a);
        assert!(gros.loupe > 1.0);
        // Dehors, la molette et l'appui sont aux autres.
        assert_eq!(
            envoie(mouse::Event::WheelScrolled { delta }, loin),
            (gros, false)
        );
        assert_eq!(envoie(appui, loin), (gros, false));
        // Un double clic : retour au départ.
        let b = Point::new(120.0, 40.0);
        assert_eq!(envoie(appui, b).0, gros);
        envoie(lâche, b);
        assert_eq!(envoie(appui, b).0, Regard::default());
    }

    #[test]
    fn doigts() {
        let mut e = état();
        let (a, b) = (touch::Finger(1), touch::Finger(2));
        e.doigts = vec![(a, Point::new(40.0, 50.0))];
        e.doigt(a, Point::new(50.0, 50.0), 100.0);
        assert!(e.regard.tour > Regard::default().tour && e.regard.loupe == 1.0);
        e.doigts.push((b, Point::new(70.0, 50.0)));
        e.doigt(b, Point::new(90.0, 50.0), 100.0);
        assert!((e.regard.loupe - 2.0).abs() < 1e-4);
        assert!(e.regard.glisse[0] > 0.0);
        // Un doigt inconnu ne fait rien.
        let avant = e.regard;
        e.doigt(touch::Finger(9), Point::ORIGIN, 100.0);
        assert_eq!(e.regard, avant);
    }

    #[test]
    fn bandes_assez_petites() {
        let (l, h) = (1568, 888);
        let b = bandes(Pixels::de(l, h, vec![0; (l * h * 4) as usize]));
        assert_eq!(b.iter().map(|(_, n)| n).sum::<u32>(), h);
        assert!(b.iter().all(|(_, n)| ((l * n * 4) as usize) < BANDE_OCTETS));
    }
}
