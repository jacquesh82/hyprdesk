//! Sélection à la souris dans du texte mis en forme : l'aperçu Markdown de
//! HyprNote (NOTE.28, MLG-740) et la conversation avec LYRA.
//!
//! iced dessine un texte mis en forme mais ne sait pas y sélectionner. Deux
//! widgets ici : [`Texte`], le `rich_text` d'iced qui montre en plus une
//! étendue choisie, et [`Zone`], autour de tout le contenu, qui tient la
//! sélection d'un texte à l'autre. La zone atteint les textes par une
//! opération de widgets : leur ordre de parcours est celui de la lecture.
//! [`Blocs`] dessine les blocs Markdown avec ces textes.

mod blocs;

pub use blocs::{Appui, Blocs};

use std::any::Any;
use std::sync::Arc;

use iced::widget::markdown::Uri;
use iced::{Renderer, Theme};
use iced_core::text::{self, LineHeight, Paragraph as _, Span, Wrapping};
use iced_core::time::Instant;
use iced_core::widget::operation::{self, Focusable, Operation};
use iced_core::widget::text::{Alignment, Shaping, Style};
use iced_core::widget::{self, Tree, Widget, tree};
use iced_core::{
    Clipboard, Color, Element, Event, Font, Layout, Length, Pixels, Point, Rectangle, Shell, Size,
    Vector, alignment, clipboard, keyboard, layout, mouse, renderer, window,
};

type Paragraphe = <Renderer as text::Renderer>::Paragraph;
type Morceaux = Arc<[Span<'static, Uri, Font>]>;

/// Ce qu'un texte est dans le document : sa place une fois copié.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Texte,
    Cellule,
    /// Puce ou numéro de liste : copié sous cette forme, jamais visé.
    Marque(String),
}

// ---- Texte ----

pub struct Texte {
    morceaux: Morceaux,
    taille: Pixels,
    police: Option<Font>,
    retour: Wrapping,
    largeur: Length,
    align: Alignment,
    role: Role,
    bloc: usize,
    fond: Color,
}

impl Texte {
    /// Le texte du bloc `bloc` ; `fond` : la couleur de la sélection.
    pub fn new(morceaux: Morceaux, taille: Pixels, bloc: usize, fond: Color) -> Self {
        Self {
            morceaux,
            taille,
            police: None,
            retour: Wrapping::default(),
            largeur: Length::Shrink,
            align: Alignment::Default,
            role: Role::Texte,
            bloc,
            fond,
        }
    }

    pub fn police(mut self, f: Font) -> Self {
        self.police = Some(f);
        self
    }

    pub fn role(mut self, r: Role) -> Self {
        self.role = r;
        self
    }

    pub fn a_droite(mut self, largeur: Pixels) -> Self {
        self.largeur = Length::Fixed(largeur.0);
        self.align = Alignment::Right;
        self
    }
}

/// L'état d'un texte, que la zone lit et marque.
struct EtatTexte {
    morceaux: Morceaux,
    paragraphe: Paragraphe,
    role: Role,
    bloc: usize,
    /// Étendue choisie, en octets de [`EtatTexte::contenu`].
    choix: Option<(usize, usize)>,
    lien: Option<usize>,
}

impl EtatTexte {
    /// Le texte affiché, d'après le tampon : les octets d'une position y
    /// tombent toujours juste.
    fn contenu(&self) -> String {
        let l: Vec<&str> = self
            .paragraphe
            .buffer()
            .lines
            .iter()
            .map(|l| l.text())
            .collect();
        l.join("\n")
    }

    fn longueur(&self) -> usize {
        let l = &self.paragraphe.buffer().lines;
        l.iter().map(|l| l.text().len()).sum::<usize>() + l.len().saturating_sub(1)
    }

    fn debut_de(&self, ligne: usize) -> usize {
        let l = &self.paragraphe.buffer().lines;
        l.iter().take(ligne).map(|l| l.text().len() + 1).sum()
    }

    /// Octet sous un point du texte ; au-dessus, le début, en dessous la fin.
    fn toucher(&self, p: Point, hauteur: f32) -> usize {
        if p.y < 0.0 {
            return 0;
        }
        if p.y > hauteur {
            return self.longueur();
        }
        self.paragraphe
            .buffer()
            .hit(p.x.max(0.0), p.y)
            .map_or(0, |c| self.debut_de(c.line) + c.index)
    }

    fn lien_sous(&self, p: Point) -> Option<usize> {
        let i = self.paragraphe.hit_span(p)?;
        self.morceaux.get(i)?.link.as_ref().map(|_| i)
    }

    /// Rectangles de l'étendue choisie, un par rangée.
    fn rectangles(&self) -> Vec<Rectangle> {
        let Some((a, b)) = self.choix.filter(|(a, b)| a < b) else {
            return Vec::new();
        };
        if matches!(self.role, Role::Marque(_)) {
            return Vec::new();
        }
        let mut v = Vec::new();
        let lignes = &self.paragraphe.buffer().lines;
        let (mut ligne, mut debut) = (0, 0);
        for run in self.paragraphe.buffer().layout_runs() {
            while ligne < run.line_i {
                debut += lignes[ligne].text().len() + 1;
                ligne += 1;
            }
            let choisi = |o: usize| (a..b).contains(&(debut + o));
            let (mut x1, mut x2) = (f32::MAX, f32::MIN);
            for g in run.glyphs.iter().filter(|g| choisi(g.start)) {
                x1 = x1.min(g.x);
                x2 = x2.max(g.x + g.w);
            }
            if x1 < x2 {
                v.push(Rectangle {
                    x: x1,
                    y: run.line_top,
                    width: x2 - x1,
                    height: run.line_height,
                });
            }
        }
        v
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Texte {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<EtatTexte>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(EtatTexte {
            morceaux: Arc::from([]),
            paragraphe: Paragraphe::default(),
            role: self.role.clone(),
            bloc: self.bloc,
            choix: None,
            lien: None,
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let e = tree.state.downcast_mut::<EtatTexte>();
        e.role = self.role.clone();
        e.bloc = self.bloc;
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.largeur, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        use iced_core::text::Renderer as _;
        let e = tree.state.downcast_mut::<EtatTexte>();
        layout::sized(limits, self.largeur, Length::Shrink, |limits| {
            let police = self.police.unwrap_or_else(|| renderer.default_font());
            fn decrire<C>(t: &Texte, content: C, bounds: Size, font: Font) -> text::Text<C, Font> {
                text::Text {
                    content,
                    bounds,
                    size: t.taille,
                    line_height: LineHeight::default(),
                    font,
                    align_x: t.align,
                    align_y: alignment::Vertical::Top,
                    shaping: Shaping::Advanced,
                    wrapping: t.retour,
                }
            }
            let place = limits.max();
            let pareil = Arc::ptr_eq(&e.morceaux, &self.morceaux) || e.morceaux == self.morceaux;
            let ecart = if pareil {
                e.paragraphe.compare(decrire(self, (), place, police))
            } else {
                text::Difference::Shape
            };
            match ecart {
                text::Difference::None => {}
                text::Difference::Bounds => e.paragraphe.resize(place),
                text::Difference::Shape => {
                    e.paragraphe =
                        Paragraphe::with_spans(decrire(self, &self.morceaux[..], place, police));
                }
            }
            if !pareil {
                e.lien = None;
            }
            e.morceaux = self.morceaux.clone();
            e.paragraphe.min_bounds()
        })
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(
            None,
            layout.bounds(),
            tree.state.downcast_mut::<EtatTexte>(),
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if !matches!(event, Event::Mouse(_)) {
            return;
        }
        let e = tree.state.downcast_mut::<EtatTexte>();
        let lien = cursor
            .position_in(layout.bounds())
            .and_then(|p| e.lien_sous(p));
        if lien != e.lien {
            e.lien = lien;
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<EtatTexte>().lien.is_some() {
            mouse::Interaction::Pointer
        } else if cursor.is_over(layout.bounds()) && !matches!(self.role, Role::Marque(_)) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced_core::Renderer as _;
        if !layout.bounds().intersects(viewport) {
            return;
        }
        let e = tree.state.downcast_ref::<EtatTexte>();
        let place = layout.position() - Point::ORIGIN;
        let mut quad = |bounds: Rectangle, border, fond| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bounds + place,
                    border,
                    ..Default::default()
                },
                fond,
            );
        };
        // Fonds, barrés et soulignés : comme le `rich_text` d'iced.
        let hauteur = LineHeight::default().to_absolute(self.taille).0;
        let pied = self.taille.0 + (hauteur - self.taille.0) / 2.0;
        for (i, m) in self.morceaux.iter().enumerate() {
            let souligne = m.underline || e.lien == Some(i);
            if m.highlight.is_none() && !souligne && !m.strikethrough {
                continue;
            }
            let couleur = m.color.unwrap_or(defaults.text_color);
            for r in e.paragraphe.span_bounds(i) {
                if let Some(h) = m.highlight {
                    let r = Rectangle::new(
                        r.position() - Vector::new(m.padding.left, m.padding.top),
                        r.size() + Size::new(m.padding.x(), m.padding.y()),
                    );
                    quad(r, h.border, h.background);
                }
                let mut trait_ = |y: f32| {
                    let r = Rectangle::new(Point::new(r.x, r.y + y), Size::new(r.width, 1.0));
                    quad(r, Default::default(), couleur.into());
                };
                if souligne {
                    trait_(pied - self.taille.0 * 0.08);
                }
                if m.strikethrough {
                    trait_(pied - self.taille.0 / 2.0);
                }
            }
        }
        for r in e.rectangles() {
            quad(r, Default::default(), self.fond.into());
        }
        widget::text::draw(
            renderer,
            defaults,
            layout.bounds(),
            &e.paragraphe,
            Style::default(),
            viewport,
        );
    }
}

impl<'a, Message: 'a> From<Texte> for Element<'a, Message, Theme, Renderer> {
    fn from(t: Texte) -> Self {
        Element::new(t)
    }
}

// ---- Parcours ----

/// Une étape du parcours : un texte, ou une cellule de tableau sans texte
/// (à compter, sinon les colonnes copiées se décalent).
enum Etape<'a> {
    Texte(usize, &'a mut EtatTexte),
    CelluleVide(usize),
}

/// Passe tous les textes en revue, avec leur place à l'écran de la zone
/// (défilement de côté du code et des tableaux compris).
struct Parcours<F> {
    f: F,
    rang: usize,
    decalage: Vector,
    /// Défilement de la zone dont le contenu vient ensuite.
    entree: Option<Vector>,
    profondeur: usize,
    /// Profondeur des enfants directs d'une zone défilante : là, un
    /// conteneur est une cellule de tableau (ou le cadre d'un code).
    cellules: Option<usize>,
    cellule: Option<Rectangle>,
}

impl<F: FnMut(Etape<'_>, Rectangle) + Send> Parcours<F> {
    fn new(f: F) -> Self {
        Self {
            f,
            rang: 0,
            decalage: Vector::ZERO,
            entree: None,
            profondeur: 0,
            cellules: None,
            cellule: None,
        }
    }

    fn solder(&mut self) {
        if let Some(r) = self.cellule.take() {
            (self.f)(Etape::CelluleVide(self.rang), r - self.decalage);
        }
    }
}

impl<F: FnMut(Etape<'_>, Rectangle) + Send> Operation for Parcours<F> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        self.profondeur += 1;
        match self.entree.take() {
            Some(d) => {
                let avant = (self.decalage, self.cellules);
                self.decalage += d;
                self.cellules = Some(self.profondeur);
                operate(self);
                self.solder();
                (self.decalage, self.cellules) = avant;
            }
            None => operate(self),
        }
        self.profondeur -= 1;
    }

    fn container(&mut self, _id: Option<&widget::Id>, bounds: Rectangle) {
        if self.cellules == Some(self.profondeur) {
            self.solder();
            self.cellule = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&widget::Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn operation::Scrollable,
    ) {
        self.entree = Some(translation);
    }

    fn custom(&mut self, _id: Option<&widget::Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(e) = state.downcast_mut::<EtatTexte>() {
            self.cellule = None;
            (self.f)(Etape::Texte(self.rang, e), bounds - self.decalage);
            self.rang += 1;
        }
    }
}

// ---- Copie ----

/// Un texte pris dans la sélection.
#[derive(Debug, Clone)]
struct Pris {
    texte: String,
    role: Role,
    bloc: usize,
    haut: f32,
    bas: f32,
}

/// Le texte copié : une ligne par texte, une ligne vide entre deux blocs,
/// une tabulation entre deux cellules d'une même rangée.
fn assembler(pris: &[Pris]) -> String {
    let mut s = String::new();
    for (i, p) in pris.iter().enumerate() {
        if let Some(avant) = i.checked_sub(1).map(|j| &pris[j]) {
            let rangee = p.haut <= avant.bas && avant.haut <= p.bas;
            s.push_str(match (&avant.role, &p.role) {
                (Role::Marque(_), _) => " ",
                _ if avant.bloc != p.bloc => "\n\n",
                (Role::Cellule, Role::Cellule) if rangee => "\t",
                _ => "\n",
            });
        }
        match &p.role {
            Role::Marque(m) => s.push_str(m),
            _ => s.push_str(&p.texte),
        }
    }
    s
}

/// Le mot (ou le signe seul) autour d'un octet.
fn mot(texte: &str, o: usize) -> (usize, usize) {
    let lettre = |c: char| c.is_alphanumeric() || c == '_';
    let gauche = |o: usize| {
        texte[..o]
            .char_indices()
            .rev()
            .take_while(|(_, c)| lettre(*c))
            .last()
            .map_or(o, |(i, _)| i)
    };
    let droite = |o: usize| {
        texte[o..]
            .char_indices()
            .find(|(_, c)| !lettre(*c))
            .map_or(texte.len(), |(i, _)| o + i)
    };
    let (a, b) = (gauche(o), droite(o));
    if a < b {
        return (a, b);
    }
    texte[o..].chars().next().map_or((o, o), |c| {
        if c == '\n' {
            (o, o)
        } else {
            (o, o + c.len_utf8())
        }
    })
}

// ---- Zone ----

/// Ce que l'application demande à la zone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ordre {
    /// Plus rien de choisi.
    #[default]
    Effacer,
    ToutChoisir,
    /// Amener ce bloc en haut de la vue.
    Montrer(usize),
}

/// Ce que la zone dit à l'application.
#[derive(Debug, Clone)]
pub enum Geste {
    /// Le texte choisi, une fois le bouton relâché.
    Choix(Option<String>),
    /// Ctrl+C.
    Copier,
    /// Clic droit : point de la fenêtre, bloc sous le pointeur.
    Menu(Point, Option<usize>),
    Lien(Uri),
    /// Défilement relatif (glisser au-delà du bord), et absolu.
    Defiler(f32),
    Placer(f32),
    /// Premier et dernier blocs à l'écran.
    Vus(usize, usize),
}

/// Une position : rang du texte, octet dans ce texte.
type Lieu = (usize, usize);

pub struct Zone<'a, Message> {
    id: widget::Id,
    contenu: Element<'a, Message, Theme, Renderer>,
    /// Bloc de chaque enfant de la colonne.
    blocs: Vec<usize>,
    version: u64,
    ordre: (u64, Ordre),
    copie_directe: bool,
    dire: Box<dyn Fn(Geste) -> Message + 'a>,
}

#[derive(Default)]
struct EtatZone {
    foyer: bool,
    /// Où la sélection a commencé, et où elle va.
    choix: Option<(Lieu, Lieu)>,
    glisse: bool,
    /// Appui sans mouvement : un lien s'ouvre au relâchement.
    immobile: bool,
    clic: Option<mouse::Click>,
    maj: bool,
    /// Le pointeur en coordonnées de la fenêtre.
    pointeur: Point,
    version: u64,
    /// Le texte a changé : les textes portent peut-être une vieille marque.
    a_nettoyer: bool,
    ordre: u64,
    vus: Option<(usize, usize)>,
    /// Zone neuve : l'application tient peut-être un choix d'avant.
    connue: bool,
    /// Dernière image du défilement automatique.
    defile: Option<Instant>,
}

impl EtatZone {
    fn bornes(&self) -> Option<(Lieu, Lieu)> {
        self.choix.map(|(a, b)| (a.min(b), a.max(b)))
    }

    fn vide(&self) -> bool {
        self.choix.is_none_or(|(a, b)| a == b)
    }
}

impl Focusable for EtatZone {
    fn is_focused(&self) -> bool {
        self.foyer
    }

    fn focus(&mut self) {
        self.foyer = true;
    }

    fn unfocus(&mut self) {
        self.foyer = false;
    }
}

impl<'a, Message> Zone<'a, Message> {
    /// `contenu` : une colonne d'un enfant par bloc (`blocs` dit lesquels).
    /// `version` change avec le texte ; `ordre` s'exécute quand son numéro
    /// change.
    pub fn new(
        id: impl Into<widget::Id>,
        contenu: impl Into<Element<'a, Message, Theme, Renderer>>,
        blocs: Vec<usize>,
        version: u64,
        ordre: (u64, Ordre),
        dire: impl Fn(Geste) -> Message + 'a,
    ) -> Self {
        Self {
            id: id.into(),
            contenu: contenu.into(),
            blocs,
            version,
            ordre,
            copie_directe: false,
            dire: Box::new(dire),
        }
    }

    /// Ctrl+C écrit lui-même le texte choisi au presse-papiers, comme un
    /// champ de saisie, au lieu de le demander par [`Geste::Copier`].
    pub fn copie_directe(mut self) -> Self {
        self.copie_directe = true;
        self
    }

    fn parcourir(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        f: impl FnMut(Etape<'_>, Rectangle) + Send,
    ) {
        self.contenu.as_widget_mut().operate(
            &mut tree.children[0],
            layout,
            renderer,
            &mut Parcours::new(f),
        );
    }

    /// Le texte le plus proche du point, et l'octet touché.
    fn viser(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        p: Point,
    ) -> Option<Lieu> {
        let mut mieux: Option<((f32, f32), Lieu)> = None;
        self.parcourir(tree, layout, renderer, |etape, r| {
            let Etape::Texte(rang, e) = etape else {
                return;
            };
            if matches!(e.role, Role::Marque(_)) {
                return;
            }
            let ecart = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
            let d = (
                ecart(p.y, r.y, r.y + r.height),
                ecart(p.x, r.x, r.x + r.width),
            );
            if mieux.is_none_or(|(m, _)| d < m) {
                let local = Point::new(p.x - r.x, p.y - r.y);
                mieux = Some((d, (rang, e.toucher(local, r.height))));
            }
        });
        mieux.map(|(_, l)| l)
    }

    /// Marque dans chaque texte ce que la sélection en prend.
    fn marquer(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) {
        let bornes = tree.state.downcast_ref::<EtatZone>().bornes();
        self.parcourir(tree, layout, renderer, |etape, _| {
            if let Etape::Texte(rang, e) = etape {
                e.choix = part(bornes, rang, e.longueur());
            }
        });
    }

    fn texte_choisi(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
    ) -> Option<String> {
        let etat = tree.state.downcast_ref::<EtatZone>();
        if etat.vide() {
            return None;
        }
        let bornes = etat.bornes();
        let (de, a) = bornes?;
        let mut pris: Vec<Pris> = Vec::new();
        self.parcourir(tree, layout, renderer, |etape, r| {
            let (texte, role, bloc) = match etape {
                Etape::Texte(rang, e) => {
                    let n = e.longueur();
                    let Some((x, y)) = part(bornes, rang, n) else {
                        return;
                    };
                    // Une puce ne vient qu'avec le texte qui la suit.
                    if matches!(e.role, Role::Marque(_)) && rang == a.0 {
                        return;
                    }
                    let t = e.contenu();
                    (
                        t.get(x..y).unwrap_or_default().to_owned(),
                        e.role.clone(),
                        e.bloc,
                    )
                }
                Etape::CelluleVide(suivant) => {
                    let Some(bloc) = pris.last().map(|p| p.bloc) else {
                        return;
                    };
                    if suivant <= de.0 || suivant > a.0 {
                        return;
                    }
                    (String::new(), Role::Cellule, bloc)
                }
            };
            pris.push(Pris {
                texte,
                role,
                bloc,
                haut: r.y,
                bas: r.y + r.height,
            });
        });
        Some(assembler(&pris)).filter(|s| !s.is_empty())
    }

    fn tout_choisir(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) {
        let mut fin = None;
        self.parcourir(tree, layout, renderer, |etape, _| {
            if let Etape::Texte(rang, e) = etape {
                fin = Some((rang, e.longueur()));
            }
        });
        tree.state.downcast_mut::<EtatZone>().choix = fin.map(|f| ((0, 0), f));
    }

    /// Marque, prévient l'application et redessine.
    fn annoncer(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        self.marquer(tree, layout, renderer);
        let texte = self.texte_choisi(tree, layout, renderer);
        shell.publish((self.dire)(Geste::Choix(texte)));
        shell.request_redraw();
    }

    /// Place de chaque bloc : les enfants de la colonne.
    fn places<'b>(&'b self, layout: Layout<'b>) -> impl Iterator<Item = (usize, Rectangle)> + 'b {
        self.blocs
            .iter()
            .copied()
            .zip(layout.children().map(|l| l.bounds()))
    }

    /// Le bouton est tenu et le pointeur a bougé (ou la vue a défilé).
    fn etendre(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        p: Point,
    ) {
        let Some(l) = self.viser(tree, layout, renderer, p) else {
            return;
        };
        let e = tree.state.downcast_mut::<EtatZone>();
        if let Some((_, tete)) = &mut e.choix
            && *tete != l
        {
            *tete = l;
            self.marquer(tree, layout, renderer);
            shell.request_redraw();
        }
    }

    /// Clic simple, double (mot) ou triple (paragraphe), Maj pour étendre.
    fn appuyer(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, p: Point) {
        let lieu = self.viser(tree, layout, renderer, p);
        let e = tree.state.downcast_mut::<EtatZone>();
        let clic = mouse::Click::new(e.pointeur, mouse::Button::Left, e.clic);
        e.clic = Some(clic);
        e.foyer = true;
        e.glisse = true;
        e.immobile = true;
        let Some(l) = lieu else {
            e.choix = None;
            return;
        };
        if e.maj
            && let Some((_, tete)) = &mut e.choix
        {
            *tete = l;
            e.immobile = false;
            return;
        }
        let genre = clic.kind();
        if genre == mouse::click::Kind::Single {
            e.choix = Some((l, l));
            return;
        }
        let mut etendue = (l.1, l.1);
        self.parcourir(tree, layout, renderer, |etape, _| {
            if let Etape::Texte(rang, e) = etape
                && rang == l.0
            {
                let t = e.contenu();
                etendue = if genre == mouse::click::Kind::Double {
                    mot(&t, l.1)
                } else {
                    (0, t.len())
                };
            }
        });
        tree.state.downcast_mut::<EtatZone>().choix = Some(((l.0, etendue.0), (l.0, etendue.1)));
    }

    fn lien_sous(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        p: Point,
    ) -> Option<Uri> {
        let mut lien = None;
        self.parcourir(tree, layout, renderer, |etape, r| {
            if let Etape::Texte(_, e) = etape
                && r.contains(p)
                && let Some(i) = e.lien_sous(Point::new(p.x - r.x, p.y - r.y))
            {
                lien = e.morceaux[i].link.clone();
            }
        });
        lien
    }
}

/// Ce qu'une sélection prend d'un texte de longueur `n`.
fn part(bornes: Option<(Lieu, Lieu)>, rang: usize, n: usize) -> Option<(usize, usize)> {
    let (de, a) = bornes?;
    if rang < de.0 || rang > a.0 {
        return None;
    }
    let x = if rang == de.0 { de.1.min(n) } else { 0 };
    let y = if rang == a.0 { a.1.min(n) } else { n };
    Some((x, y))
}

impl<Message> Widget<Message, Theme, Renderer> for Zone<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<EtatZone>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(EtatZone {
            version: self.version,
            // Un ordre d'avant l'affichage de la zone ne la concerne pas.
            ordre: self.ordre.0,
            ..Default::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.contenu)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.contenu));
        let e = tree.state.downcast_mut::<EtatZone>();
        if e.version != self.version {
            e.version = self.version;
            e.choix = None;
            e.glisse = false;
            e.a_nettoyer = true;
            e.vus = None;
        }
    }

    fn size(&self) -> Size<Length> {
        self.contenu.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let n = self
            .contenu
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let e = tree.state.downcast_mut::<EtatZone>();
        if std::mem::take(&mut e.a_nettoyer) {
            self.marquer(tree, Layout::new(&n), renderer);
        }
        n
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.focusable(
            Some(&self.id),
            layout.bounds(),
            tree.state.downcast_mut::<EtatZone>(),
        );
        self.contenu
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                tree.state.downcast_mut::<EtatZone>().pointeur = *position;
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                tree.state.downcast_mut::<EtatZone>().maj = m.shift();
            }
            _ => {}
        }
        self.contenu.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        // Sur le texte ou la marge vide en dessous ; pas sur la barre de
        // défilement (le curseur y est « en l'air »).
        let dedans = cursor.position().filter(|p| viewport.contains(*p));
        let partout = cursor.land().position();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => match dedans {
                Some(p) => {
                    self.appuyer(tree, layout, renderer, p);
                    self.marquer(tree, layout, renderer);
                    shell.request_redraw();
                    shell.capture_event();
                }
                None if partout.is_none_or(|p| !viewport.contains(p)) => {
                    tree.state.downcast_mut::<EtatZone>().foyer = false;
                }
                None => {}
            },
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let e = tree.state.downcast_ref::<EtatZone>();
                if e.glisse
                    && let Some(p) = partout
                {
                    self.etendre(tree, layout, renderer, shell, p);
                    if !(viewport.y..=viewport.y + viewport.height).contains(&p.y) {
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let e = tree.state.downcast_mut::<EtatZone>();
                if !std::mem::take(&mut e.glisse) {
                    return;
                }
                let lien = (e.immobile && e.vide()).then_some(partout).flatten();
                if let Some(u) = lien.and_then(|p| self.lien_sous(tree, layout, renderer, p)) {
                    shell.publish((self.dire)(Geste::Lien(u)));
                }
                self.annoncer(tree, layout, renderer, shell);
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(p) = dedans {
                    let bloc = self
                        .places(layout)
                        .take_while(|(_, r)| r.y <= p.y)
                        .last()
                        .map(|(b, _)| b);
                    let e = tree.state.downcast_mut::<EtatZone>();
                    e.foyer = true;
                    shell.publish((self.dire)(Geste::Menu(e.pointeur, bloc)));
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) if modifiers.command() && !modifiers.alt() && !modifiers.shift() => {
                if !tree.state.downcast_ref::<EtatZone>().foyer {
                    return;
                }
                match key.to_latin(*physical_key) {
                    Some('c') if self.copie_directe => {
                        if let Some(t) = self.texte_choisi(tree, layout, renderer) {
                            clipboard.write(clipboard::Kind::Standard, t);
                            shell.capture_event();
                        }
                    }
                    Some('c') => {
                        shell.publish((self.dire)(Geste::Copier));
                        shell.capture_event();
                    }
                    Some('a') => {
                        self.tout_choisir(tree, layout, renderer);
                        self.annoncer(tree, layout, renderer, shell);
                        shell.capture_event();
                    }
                    _ => {}
                }
            }
            Event::Window(window::Event::RedrawRequested(maintenant)) => {
                let e = tree.state.downcast_mut::<EtatZone>();
                if !std::mem::replace(&mut e.connue, true) {
                    shell.publish((self.dire)(Geste::Choix(None)));
                }
                if e.ordre != self.ordre.0 {
                    e.ordre = self.ordre.0;
                    match self.ordre.1 {
                        Ordre::Effacer => {
                            e.choix = None;
                            self.annoncer(tree, layout, renderer, shell);
                        }
                        Ordre::ToutChoisir => {
                            e.foyer = true;
                            self.tout_choisir(tree, layout, renderer);
                            self.annoncer(tree, layout, renderer, shell);
                        }
                        Ordre::Montrer(b) => {
                            let y = self.places(layout).find(|(i, _)| *i >= b).map(|(_, r)| r.y);
                            if let Some(y) = y {
                                let y = (y - layout.bounds().y - 6.0).max(0.0);
                                shell.publish((self.dire)(Geste::Placer(y)));
                            }
                        }
                    }
                }
                // Le glisser au-delà du bord fait défiler, d'autant plus
                // vite qu'on s'en éloigne (en points par seconde).
                let e = tree.state.downcast_mut::<EtatZone>();
                let avant = e.defile.take();
                if e.glisse
                    && let Some(p) = partout
                {
                    let bas = viewport.y + viewport.height;
                    let hors = (p.y - bas).max(0.0) + (p.y - viewport.y).min(0.0);
                    if hors != 0.0 {
                        e.defile = Some(*maintenant);
                        let duree = avant.map_or(0.0, |t| {
                            maintenant.saturating_duration_since(t).as_secs_f32()
                        });
                        let pas = (hors * 12.0).clamp(-1600.0, 1600.0) * duree.min(0.05);
                        if pas != 0.0 {
                            shell.publish((self.dire)(Geste::Defiler(pas)));
                        }
                        self.etendre(tree, layout, renderer, shell, p);
                        shell.request_redraw();
                    }
                }
                let mut vus = None;
                for (b, r) in self.places(layout) {
                    // Un bloc dont il ne reste qu'un filet ne compte plus.
                    if r.y + r.height > viewport.y + 8.0 && r.y < viewport.y + viewport.height {
                        vus = Some(vus.map_or((b, b), |(a, _)| (a, b)));
                    }
                }
                let e = tree.state.downcast_mut::<EtatZone>();
                if let Some((a, b)) = vus
                    && e.vus != vus
                {
                    e.vus = vus;
                    shell.publish((self.dire)(Geste::Vus(a, b)));
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<EtatZone>().glisse {
            return mouse::Interaction::Text;
        }
        self.contenu.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.contenu.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced_core::overlay::Element<'b, Message, Theme, Renderer>> {
        self.contenu.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Zone<'a, Message>> for Element<'a, Message, Theme, Renderer> {
    fn from(z: Zone<'a, Message>) -> Self {
        Element::new(z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pris(texte: &str, role: Role, bloc: usize, haut: f32) -> Pris {
        Pris {
            texte: texte.into(),
            role,
            bloc,
            haut,
            bas: haut + 10.0,
        }
    }

    #[test]
    fn copie_assemblee() {
        let marque = |s: &str| Role::Marque(s.into());
        let v = [
            pris("Titre", Role::Texte, 0, 0.0),
            pris("•", marque("-"), 1, 20.0),
            pris("un", Role::Texte, 1, 20.0),
            pris("•", marque("  -"), 1, 40.0),
            pris("deux", Role::Texte, 1, 40.0),
            pris("a", Role::Cellule, 2, 60.0),
            pris("", Role::Cellule, 2, 60.0),
            pris("c", Role::Cellule, 2, 60.0),
            pris("d", Role::Cellule, 2, 80.0),
        ];
        assert_eq!(assembler(&v), "Titre\n\n- un\n  - deux\n\na\t\tc\nd");
        assert_eq!(assembler(&[]), "");
    }

    #[test]
    fn mots() {
        let t = "l'été_2 (fin)\nb";
        assert_eq!(&t[mot(t, 4).0..mot(t, 4).1], "été_2");
        assert_eq!(mot(t, 0), (0, 1));
        // Au bord droit d'un mot, ce mot ; ailleurs, le signe seul.
        assert_eq!(mot(t, 1), (0, 1));
        let o = t.find('(').unwrap();
        assert_eq!(mot(t, o), (o, o + 1));
        assert_eq!(mot(t, t.len()), (t.len() - 1, t.len()));
        assert_eq!(mot("", 0), (0, 0));
        assert_eq!(mot("\n", 0), (0, 0));
    }

    #[test]
    fn parts() {
        let b = Some(((1, 2), (3, 4)));
        assert_eq!(part(b, 0, 9), None);
        assert_eq!(part(b, 1, 9), Some((2, 9)));
        assert_eq!(part(b, 2, 9), Some((0, 9)));
        assert_eq!(part(b, 3, 9), Some((0, 4)));
        assert_eq!(part(b, 3, 2), Some((0, 2)));
        assert_eq!(part(b, 4, 9), None);
        assert_eq!(part(None, 0, 9), None);
    }
}
