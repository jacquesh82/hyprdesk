//! Tuile StreamDeck : le pavé de touches (`crate::panorama::modules::streamdeck`).
//!
//! Une page de 15 cases — 5 colonnes × 3 rangées sur une tuile large,
//! l'inverse sur une tuile haute —, des touches carrées sur un bloc noir,
//! comme l'appareil. Un appui lance la commande de la touche ; un appui long
//! la règle (le panneau de la bande). Plusieurs pages : on glisse de côté.
//!
//! La commande part au relâcher d'un appui court : un doigt qui reste posé
//! ouvre les réglages de la touche sans rien lancer (`hold`).

use std::time::{Duration, Instant};

use iced::widget::{Space, button, column, container, row, scrollable, stack, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Size, Task};

use super::super::drag::drag_scroll;
use super::super::swipe::{Axis, swipe};
use super::super::{App, Msg, PMsg, fx, hold, tap, wrap};
use super::settings::{field_id, field_style, pill_style};
use crate::panorama::modules::streamdeck::{self, Key};

/// Plus grand côté d'une touche : celui de l'appareil sur un bandeau de
/// 14,5″ (environ 20 mm).
const MAX_SIDE: f32 = 148.0;
/// Écart entre deux touches.
const GAP: f32 = 8.0;
/// Marge du bloc autour des touches.
const BEZEL: f32 = 10.0;
/// Rang des points de page (plusieurs pages).
const DOTS: f32 = super::super::touch::PAGER;
/// Touche lourde armée (éteindre, redémarrer) : un second appui lance.
const ARMED: Duration = Duration::from_secs(4);
/// Avis d'un lancement manqué.
const NOTICE: Duration = Duration::from_secs(5);

/// Les encres du bloc, comme l'appareil : un corps noir, des traits clairs —
/// quelle que soit la couleur du Panorama autour.
const BODY: Color = Color {
    r: 0.04,
    g: 0.04,
    b: 0.05,
    a: 1.0,
};
const INK: Color = Color {
    r: 0.95,
    g: 0.95,
    b: 0.96,
    a: 1.0,
};

/// Le bloc dans une tuile : ses colonnes, ses rangées, le côté d'une touche
/// et la taille du bloc (marge et points de page compris).
struct Deck {
    cols: usize,
    rows: usize,
    side: f32,
    w: f32,
    h: f32,
}

/// Un pavé de `pages` pages dans une tuile de `size` : 5 colonnes × 3 rangées
/// sur une tuile large, l'inverse sur une tuile haute ; des touches carrées
/// (40 à 148 px de côté), le bloc centré dans la tuile.
fn deck(size: Size, pages: usize) -> Deck {
    let landscape = size.width >= size.height;
    let (cols, rows) = if landscape {
        (streamdeck::COLUMNS, streamdeck::ROWS)
    } else {
        (streamdeck::ROWS, streamdeck::COLUMNS)
    };
    let dots = if pages > 1 { DOTS + BEZEL } else { 0.0 };
    let w = (size.width - 2.0 * BEZEL - GAP * (cols - 1) as f32) / cols as f32;
    let h = (size.height - 2.0 * BEZEL - dots - GAP * (rows - 1) as f32) / rows as f32;
    let side = w.min(h).floor().clamp(40.0, MAX_SIDE);
    let (gw, gh) = (
        cols as f32 * (side + GAP) - GAP,
        rows as f32 * (side + GAP) - GAP,
    );
    Deck {
        cols,
        rows,
        side,
        w: gw + 2.0 * BEZEL,
        h: gh + dots + 2.0 * BEZEL,
    }
}

/// Plus petit côté d'une touche qui montre le nom sous son icône ; en
/// dessous (le pavé du panneau), l'icône seule.
const NAMED: f32 = 72.0;

/// Le nom d'une touche, sous son icône : deux lignes au plus (abrégé
/// au-delà — un mot de plus serait rogné), dans un cadre haut de deux
/// lignes : d'une touche à l'autre, l'icône reste à la même hauteur.
fn label(name: &str, width: f32, size: f32, font: iced::Font) -> Element<'static, Msg> {
    let per_line = ((width / (size * 0.58)).floor() as usize).max(4);
    let max = per_line * 2;
    let shown = if name.chars().count() > max {
        format!("{}…", name.chars().take(max - 1).collect::<String>())
    } else {
        name.to_string()
    };
    container(
        text(shown)
            .size(size)
            .font(font)
            .color(INK)
            .wrapping(text::Wrapping::Word)
            .width(width),
    )
    .width(width)
    .height(size * 2.65)
    .clip(true)
    .align_y(iced::alignment::Vertical::Center)
    .into()
}

/// Fond d'une case : le corps nu (case libre), la touche — plus claire sous
/// le doigt — ; armée (éteindre, redémarrer), l'accent du thème, comme la
/// case choisie au panneau (`picked`).
fn key_style(
    occupied: bool,
    armed: bool,
    picked: bool,
    accent: Color,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, st| {
        let hot = matches!(st, button::Status::Hovered | button::Status::Pressed);
        let pressed = matches!(st, button::Status::Pressed);
        let base = match (occupied, hot) {
            (true, true) if pressed => 0.27,
            (true, true) => 0.2,
            (true, false) => 0.14,
            _ => 0.045,
        };
        let c = Color {
            r: base,
            g: base,
            b: base + 0.012,
            a: 1.0,
        };
        button::Style {
            background: Some(if armed { fx::mix(c, accent, 0.6) } else { c }.into()),
            border: Border {
                radius: 12.into(),
                width: if picked { 2.0 } else { 1.0 },
                color: if armed || picked {
                    accent
                } else {
                    Color {
                        a: if occupied { 0.12 } else { 0.05 },
                        ..INK
                    }
                },
            },
            text_color: INK,
            ..Default::default()
        }
    }
}

impl App {
    /// Le pavé a plusieurs pages : un glisser sur lui les change, et les
    /// gestes qui l'entourent (pages du Panorama, préréglages de la zone
    /// d'accueil) lui cèdent.
    pub(in crate::ui::plugins::panorama::surface) fn streamdeck_paged(&self) -> bool {
        streamdeck::pages(streamdeck::keys(&self.cfg).len()) > 1
    }

    pub(in crate::ui::plugins::panorama::surface) fn panorama_streamdeck_update(
        &mut self,
        m: PMsg,
    ) -> Task<Msg> {
        match m {
            PMsg::StreamDeckPress(slot) => {
                self.panorama.last_press = Some(Instant::now());
                let keys = streamdeck::keys(&self.cfg);
                let Some(k) = streamdeck::at(&keys, slot) else {
                    return Task::none();
                };
                let command = k.command.clone();
                drop(keys);
                // Éteindre, redémarrer : le premier appui arme, le second lance.
                let armed = self
                    .panorama
                    .streamdeck_confirm
                    .is_some_and(|(s, at)| s == slot && at.elapsed() < ARMED);
                if crate::panorama::design::needs_confirm(&command) && !armed {
                    self.panorama.streamdeck_confirm = Some((slot, Instant::now()));
                    return Task::none();
                }
                self.panorama.streamdeck_confirm = None;
                self.panorama.streamdeck_notice = None;
                // Côte à côte : sans passer par la ligne de commande.
                if command.trim() == "hyprdesk panorama split" {
                    return self.panorama_side_update(PMsg::Side("toggle"));
                }
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::hypr::exec(&command).map_err(|e| e.to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| wrap(PMsg::StreamDeckRun(r)),
                )
            }
            PMsg::StreamDeckRun(r) => {
                self.panorama.streamdeck_notice = r.err().map(|e| {
                    (
                        crate::tr!("Lancement impossible : {e}", e = e),
                        Instant::now(),
                    )
                });
                Task::none()
            }
            PMsg::StreamDeckPage(d) => {
                self.panorama.last_press = Some(Instant::now());
                self.panorama.streamdeck_confirm = None;
                let pages = streamdeck::pages(streamdeck::keys(&self.cfg).len()) as i32;
                self.panorama.streamdeck_page =
                    (self.panorama.streamdeck_page as i32 + d).rem_euclid(pages) as usize;
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Tuile StreamDeck : une page du pavé, le bloc centré dans la tuile.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_streamdeck<'a>(
        &'a self,
        screen: &str,
        size: Size,
    ) -> Element<'a, Msg> {
        let keys = streamdeck::keys(&self.cfg);
        let pages = streamdeck::pages(keys.len());
        let page = self.panorama.streamdeck_page.min(pages - 1);
        let d = deck(size, pages);
        let accent = self.panorama_palette().2;
        let mut grid = column![].spacing(GAP);
        for r in 0..d.rows {
            let mut line = row![].spacing(GAP);
            for c in 0..d.cols {
                let slot = page * streamdeck::PAGE + r * d.cols + c;
                line = line.push(self.streamdeck_key(
                    screen,
                    streamdeck::at(&keys, slot),
                    slot,
                    d.side,
                    accent,
                ));
            }
            grid = grid.push(line);
        }
        let mut body = column![grid]
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .spacing(BEZEL);
        if pages > 1 {
            body = body.push(Self::panorama_pager(pages, page, INK, accent, move |i| {
                wrap(PMsg::StreamDeckPage(i as i32 - page as i32))
            }));
        }
        let block = container(body)
            .width(d.w)
            .height(d.h)
            .padding(BEZEL)
            .style(move |_| container::Style {
                background: Some(BODY.into()),
                border: Border {
                    radius: 18.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
        let centered = container(block)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill);
        // Un avis par-dessus : un lancement manqué, ou par où commencer.
        let overlay = self.streamdeck_notice(&keys);
        let shown: Element<'a, Msg> = match overlay {
            Some(notice) => stack![centered, notice]
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            None => centered.into(),
        };
        if pages > 1 {
            swipe(shown, Axis::Horizontal, |d| wrap(PMsg::StreamDeckPage(d)))
                .motion(self.panorama_motion())
                .into()
        } else {
            shown
        }
    }

    /// Ce que le pavé montre par-dessus ses cases : l'avis d'un lancement
    /// manqué (un temps), ou, sur un pavé vide, par où commencer.
    fn streamdeck_notice<'a>(&'a self, keys: &[Key]) -> Option<Element<'a, Msg>> {
        let t = self.cfg.general.panorama.design.text_scale;
        let (msg, ink) = match &self.panorama.streamdeck_notice {
            Some((msg, at)) if at.elapsed() < NOTICE => (msg.clone(), crate::ui::tone::warning()),
            _ if keys.is_empty() => (
                crate::i18n::tr("Aucune touche : un appui long sur une case en ajoute une.")
                    .to_string(),
                INK,
            ),
            _ => return None,
        };
        let card = container(
            text(msg)
                .size(15.0 * t)
                .font(self.panorama_font())
                .color(ink)
                .wrapping(text::Wrapping::Word),
        )
        .padding([14, 20])
        .style(move |_| container::Style {
            background: Some(Color { a: 0.92, ..BODY }.into()),
            border: Border {
                radius: 14.into(),
                ..Default::default()
            },
            ..Default::default()
        });
        Some(
            container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into(),
        )
    }

    /// Une case du pavé : le corps nu (case libre), ou la touche qui l'occupe.
    /// Un appui lance sa commande ; un appui long règle la touche — ou en
    /// pose une sur une case libre.
    fn streamdeck_key<'a>(
        &'a self,
        screen: &str,
        key: Option<&Key>,
        slot: usize,
        side: f32,
        accent: Color,
    ) -> Element<'a, Msg> {
        // Éteindre, redémarrer : armée, la touche demande un second appui.
        let armed = self
            .panorama
            .streamdeck_confirm
            .is_some_and(|(s, at)| s == slot && at.elapsed() < ARMED);
        let (shown, armed) = match (key, armed) {
            (Some(k), true) => (
                Some(Key {
                    name: crate::i18n::tr("Confirmer ?").to_string(),
                    icon: k.icon.clone(),
                    command: k.command.clone(),
                }),
                true,
            ),
            (k, _) => (k.cloned(), false),
        };
        let face = container(self.streamdeck_face(shown.as_ref(), side))
            .width(side)
            .height(side)
            .padding(side * 0.05);
        let b = button(face)
            .width(side)
            .height(side)
            .on_press_maybe(key.map(|_| wrap(PMsg::StreamDeckPress(slot))))
            .style(key_style(key.is_some(), armed, false, accent));
        hold::hold(
            self.panorama_feedback(b),
            wrap(PMsg::StreamDeckEdit(screen.to_string(), slot)),
        )
        .into()
    }

    /// Le dessin d'une touche : son icône — un fichier (SVG, image) ou un nom
    /// du jeu de hyprdesk et du thème d'icônes, teinté clair comme l'appareil.
    fn streamdeck_glyph<'a>(&'a self, icon: &str, size: f32) -> Option<Element<'a, Msg>> {
        let p = std::path::Path::new(icon);
        if p.is_absolute() && icon.ends_with(".svg") {
            return Some(
                iced::widget::svg(iced::widget::svg::Handle::from_path(p))
                    .width(size)
                    .height(size)
                    .into(),
            );
        }
        if p.is_absolute() {
            return Some(
                iced::widget::image(iced::widget::image::Handle::from_path(p))
                    .width(size)
                    .height(size)
                    .into(),
            );
        }
        self.icon_named(icon, size, INK)
    }

    /// Ce que montre une touche : son icône (grande, seule quand elle n'a pas
    /// de nom), son nom dessous ; sans icône connue, son nom en toutes lettres.
    pub(in crate::ui::plugins::panorama::surface) fn streamdeck_face<'a>(
        &'a self,
        key: Option<&Key>,
        side: f32,
    ) -> Element<'a, Msg> {
        let Some(k) = key else {
            return Space::new().into();
        };
        let name = k.name.trim();
        // Trop petite pour un nom : l'icône seule.
        let name = if side < NAMED { "" } else { name };
        let glyph = self.streamdeck_glyph(k.icon(), side * if name.is_empty() { 0.5 } else { 0.4 });
        match (glyph, name) {
            (Some(glyph), "") => container(glyph)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into(),
            (Some(glyph), name) => {
                let size = (side * 0.125).clamp(9.0, 15.0);
                column![glyph, label(name, side * 0.84, size, self.panorama_font())]
                    .spacing(side * 0.04)
                    .align_x(Alignment::Center)
                    .into()
            }
            (None, "") => Space::new().into(),
            (None, name) => container(
                text(name.to_string())
                    .size((side * 0.2).clamp(12.0, 22.0))
                    .font(self.panorama_font())
                    .color(INK)
                    .wrapping(text::Wrapping::Word)
                    .width(side * 0.84),
            )
            .width(side * 0.84)
            .height(side * 0.6)
            .clip(true)
            .align_y(iced::alignment::Vertical::Center)
            .into(),
        }
    }

    /// La touche en cours de réglage au panneau : ses champs tels qu'ils sont
    /// saisis (une touche posée les a préremplis).
    pub(in crate::ui::plugins::panorama::surface) fn streamdeck_key_draft(&self) -> Key {
        let field = |k: &str| {
            self.panorama
                .module_sheet_drafts
                .get(&format!("{}.{k}", streamdeck::ID))
                .cloned()
                .unwrap_or_default()
        };
        Key {
            name: field(streamdeck::NAME),
            icon: field(streamdeck::ICON),
            command: field(streamdeck::COMMAND),
        }
    }

    /// Panneau du Stream Deck : une page du pavé (une case la règle ; la case
    /// réglée, marquée, montre la touche en cours), puis ses champs — nom,
    /// icône, commande —, les touches prêtes de la bibliothèque, enregistrer,
    /// libérer la case. `inner` : la largeur utile de la carte.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_streamdeck_sheet<'a>(
        &'a self,
        inner: f32,
        t: f32,
        fg: Color,
        accent: Color,
    ) -> Element<'a, Msg> {
        let font = self.panorama_font();
        let dim = fx::alpha(fg, 0.65);
        let keys = streamdeck::keys(&self.cfg);
        let pages = streamdeck::pages(keys.len());
        let shown = self.panorama.streamdeck_page.min(pages - 1);
        let slot = self.panorama.streamdeck_edit;
        let page = slot.map_or(shown, |s| s / streamdeck::PAGE);
        let draft = slot.map(|_| self.streamdeck_key_draft());

        // La page du pavé.
        let side = 44.0 * t;
        let mut grid = column![].spacing(6.0 * t);
        for r in 0..streamdeck::ROWS {
            let mut line = row![].spacing(6.0 * t);
            for c in 0..streamdeck::COLUMNS {
                let i = page * streamdeck::PAGE + r * streamdeck::COLUMNS + c;
                let chosen = slot == Some(i);
                let key = streamdeck::at(&keys, i);
                let face = container(
                    self.streamdeck_face(draft.as_ref().filter(|_| chosen).or(key), side),
                )
                .width(side)
                .height(side)
                .padding(side * 0.06);
                line = line.push(
                    self.panorama_feedback(
                        button(face)
                            .width(side)
                            .height(side)
                            .on_press(wrap(PMsg::StreamDeckPick(Some(i))))
                            .style(key_style(key.is_some() || chosen, false, chosen, accent)),
                    ),
                );
            }
            grid = grid.push(line);
        }
        let mut left = column![grid]
            .width(5.0 * side + 24.0 * t)
            .spacing(4.0 * t)
            .align_x(Alignment::Center);
        // Sans case choisie, les points changent la page montrée.
        if slot.is_none() && pages > 1 {
            left = left.push(Self::panorama_pager(pages, page, fg, accent, move |i| {
                wrap(PMsg::StreamDeckPage(i as i32 - page as i32))
            }));
        }

        let right: Element<'a, Msg> = match slot {
            None => container(
                text(crate::i18n::tr("Touchez une case pour régler sa touche."))
                    .size(13.0 * t)
                    .color(dim),
            )
            .padding([0, 4])
            .into(),
            Some(i) => {
                let field =
                    |n: usize, key: &'static str, label: &'static str| -> Element<'a, Msg> {
                        let shown = self
                            .panorama
                            .module_sheet_drafts
                            .get(&format!("{}.{key}", streamdeck::ID))
                            .cloned()
                            .unwrap_or_default();
                        // Toucher le champ : le clavier revient s'il a été rendu.
                        let input: Element<'a, Msg> = tap::tap(
                            text_input("", &shown)
                                .id(field_id(streamdeck::ID, key))
                                .font(font)
                                .size(15.0 * t)
                                .padding([11, 14])
                                .width(Length::Fill)
                                .on_input(move |v| wrap(PMsg::StreamDeckDraft(n, v)))
                                .on_submit(wrap(PMsg::StreamDeckSave))
                                .style(field_style(fg, accent, dim)),
                            wrap(PMsg::ModuleSheetTouched),
                        )
                        .into();
                        column![
                            text(crate::i18n::tr(label)).size(12.0 * t).color(dim),
                            input,
                        ]
                        .spacing(4.0 * t)
                        .width(Length::Fill)
                        .into()
                    };
                // L'icône telle qu'elle se résout (du jeu, du thème ; rien : inconnue).
                let icon = draft.as_ref().map(|d| d.icon.clone()).unwrap_or_default();
                let icon = if icon.is_empty() {
                    streamdeck::DEFAULT_ICON.to_string()
                } else {
                    icon
                };
                let glyph: Element<'a, Msg> = self
                    .icon_named(&icon, 22.0 * t, fg)
                    .unwrap_or_else(|| text("?").size(15.0 * t).color(dim).into());
                let preview = container(glyph)
                    .width(46.0 * t)
                    .height(46.0 * t)
                    .center_x(Length::Fixed(46.0 * t))
                    .center_y(Length::Fixed(46.0 * t))
                    .style(move |_| container::Style {
                        border: Border {
                            radius: 12.into(),
                            width: 1.0,
                            color: fx::alpha(fg, 0.3),
                        },
                        ..Default::default()
                    });
                let occupied = streamdeck::at(&keys, i).is_some();
                let save = self.panorama_feedback(
                    button(
                        text(crate::i18n::tr("Enregistrer"))
                            .size(13.0 * t)
                            .color(fg),
                    )
                    .padding([10, 16])
                    .height(46.0 * t)
                    .on_press(wrap(PMsg::StreamDeckSave))
                    .style(pill_style(true, fg, accent)),
                );
                let mut buttons = row![save].spacing(8).align_y(Alignment::Center);
                if occupied {
                    buttons = buttons.push(
                        self.panorama_feedback(
                            button(
                                text(crate::i18n::tr("Libérer la case"))
                                    .size(13.0 * t)
                                    .color(dim),
                            )
                            .padding([10, 8])
                            .height(46.0 * t)
                            .on_press(wrap(PMsg::StreamDeckClear))
                            .style(button::text),
                        ),
                    );
                }
                column![
                    text(crate::i18n::tr(
                        "Nom et icône sont facultatifs : une touche peut n'avoir que son icône. \
                         La commande part comme celle d'un raccourci du Panorama.",
                    ))
                    .size(12.0 * t)
                    .color(dim),
                    field(0, streamdeck::NAME, "Nom"),
                    row![field(1, streamdeck::ICON, "Icône"), preview]
                        .spacing(8)
                        .align_y(Alignment::End),
                    field(2, streamdeck::COMMAND, "Commande"),
                    buttons,
                ]
                .spacing(8.0 * t)
                .width(Length::Fill)
                .into()
            }
        };
        // Le pavé et la touche côte à côte sur une carte large, l'un sous
        // l'autre sur une carte étroite.
        let mut body = column![].spacing(10.0 * t).width(Length::Fill);
        let laid: Element<'a, Msg> = if inner >= 560.0 {
            row![left, right]
                .spacing(16.0 * t)
                .align_y(Alignment::Start)
                .width(Length::Fill)
                .into()
        } else {
            column![left, right]
                .spacing(10.0 * t)
                .width(Length::Fill)
                .into()
        };
        body = body.push(laid);
        // Les touches prêtes : une rangée qui défile de côté, au doigt.
        if slot.is_some() {
            let mut chips = row![].spacing(8).padding(1);
            for (i, (name, icon, _)) in streamdeck::GALLERY.iter().enumerate() {
                let glyph: Element<'a, Msg> = self
                    .icon_named(icon, 18.0 * t, fg)
                    .unwrap_or_else(|| Space::new().into());
                chips = chips.push(
                    self.panorama_feedback(
                        button(
                            row![glyph, text(crate::i18n::tr(name)).size(12.0 * t).color(fg)]
                                .spacing(6)
                                .align_y(Alignment::Center),
                        )
                        .padding([8, 12])
                        .on_press(wrap(PMsg::StreamDeckPreset(i)))
                        .style(pill_style(false, fg, accent)),
                    ),
                );
            }
            body = body
                .push(
                    text(crate::i18n::tr("Ou une touche prête :"))
                        .size(12.0 * t)
                        .color(dim),
                )
                .push(drag_scroll(
                    scrollable(chips)
                        .width(Length::Fill)
                        .height(46.0 * t)
                        .direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::new()
                                .width(4)
                                .scroller_width(4)
                                .spacing(0),
                        )),
                ));
        }
        body.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panorama::modules::with_option;
    use crate::ui::plugins::panorama::surface::{PREVIEW, Preview};
    use iced::window::Id;

    fn key(command: &str) -> Key {
        Key {
            name: "Lecture".into(),
            icon: "media-playback-start".into(),
            command: command.into(),
        }
    }

    /// Des touches réglées : trois en tête de page, une en dix-huitième case
    /// (seconde page).
    fn app() -> App {
        let (mut app, _) = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-streamdeck-test.lua"),
            true,
        );
        let mut keys = Vec::new();
        streamdeck::put(&mut keys, 0, key("hyprdesk lock"));
        streamdeck::put(&mut keys, 1, key("hyprdesk media play-pause"));
        streamdeck::put(&mut keys, 2, key("hyprdesk power poweroff"));
        streamdeck::put(&mut keys, 17, key("hyprdesk files"));
        std::sync::Arc::make_mut(&mut app.cfg)
            .general
            .plugin_options = with_option(
            Default::default(),
            streamdeck::ID,
            streamdeck::KEYS,
            &streamdeck::encode(&keys),
        );
        app
    }

    /// Le pavé tient dans sa tuile : 5 × 3 en largeur, 3 × 5 en hauteur, des
    /// touches carrées jamais plus grandes que l'appareil ni trop petites
    /// pour un doigt.
    #[test]
    fn le_pave_tient_dans_sa_tuile() {
        // La zone d'accueil d'un bandeau 2560×720 : la touche de l'appareil.
        let d = deck(Size::new(1254.0, 680.0), 1);
        assert_eq!((d.cols, d.rows), (5, 3));
        assert_eq!(d.side, MAX_SIDE);
        assert!(d.w <= 1254.0 && d.h <= 680.0, "{}×{}", d.w, d.h);
        // Quatre modules dans la zone : la hauteur décide, les points prennent leur rang.
        let one = deck(Size::new(619.0, 332.0), 1);
        let two = deck(Size::new(619.0, 332.0), 2);
        assert!(
            one.side > two.side && two.side >= 64.0,
            "{} {}",
            one.side,
            two.side
        );
        assert!(two.w <= 619.0 && two.h <= 332.0, "{}×{}", two.w, two.h);
        // Une tuile haute (bandeau vertical) : 3 colonnes, 5 rangées.
        let tall = deck(Size::new(640.0, 900.0), 1);
        assert_eq!((tall.cols, tall.rows), (3, 5));
        assert!(tall.w <= 640.0 && tall.h <= 900.0, "{}×{}", tall.w, tall.h);
        // Une tuile trop petite : la plus petite touche praticable, pas moins.
        assert_eq!(deck(Size::new(200.0, 120.0), 1).side, 40.0);
    }

    /// Un appui sur une touche demande sa commande ; une case libre ne fait
    /// rien. Éteindre : le premier appui arme, le second lance ; une autre
    /// touche, pendant ce temps, désarme.
    #[test]
    fn un_appui_une_commande() {
        let mut app = app();
        assert_eq!(app.panorama_update(PMsg::StreamDeckPress(1)).units(), 1);
        assert!(app.panorama.streamdeck_notice.is_none());
        // Case libre, ou hors du pavé.
        assert_eq!(app.panorama_update(PMsg::StreamDeckPress(5)).units(), 0);
        assert_eq!(app.panorama_update(PMsg::StreamDeckPress(99)).units(), 0);
        // Éteindre : armé, rien ne part.
        assert_eq!(app.panorama_update(PMsg::StreamDeckPress(2)).units(), 0);
        assert_eq!(app.panorama.streamdeck_confirm.map(|(s, _)| s), Some(2));
        // Une autre touche, pendant ce temps : la sienne part, l'armement tombe.
        assert_eq!(app.panorama_update(PMsg::StreamDeckPress(0)).units(), 1);
        assert_eq!(app.panorama.streamdeck_confirm, None);
        let _ = app.panorama_update(PMsg::StreamDeckPress(2));
        assert_eq!(
            app.panorama_update(PMsg::StreamDeckPress(2)).units(),
            1,
            "le second appui lance"
        );
        assert_eq!(app.panorama.streamdeck_confirm, None);
        // L'armement expire : il faut armer de nouveau.
        let _ = app.panorama_update(PMsg::StreamDeckPress(2));
        app.panorama.streamdeck_confirm = Some((2, Instant::now() - ARMED));
        assert_eq!(app.panorama_update(PMsg::StreamDeckPress(2)).units(), 0);
        assert_eq!(app.panorama.streamdeck_confirm.map(|(s, _)| s), Some(2));
    }

    /// Un lancement manqué le dit sur le pavé, un temps ; la page suit le
    /// glisser et revient en boucle.
    #[test]
    fn avis_et_pages() {
        let mut app = app();
        let keys = streamdeck::keys(&app.cfg);
        assert_eq!(streamdeck::pages(keys.len()), 2);
        assert!(app.streamdeck_notice(&keys).is_none(), "rien à dire");
        let _ = app.panorama_update(PMsg::StreamDeckRun(Err("refusé".into())));
        assert!(app.streamdeck_notice(&keys).is_some(), "l'échec se dit");
        assert!(
            app.panorama
                .streamdeck_notice
                .as_ref()
                .is_some_and(|(m, _)| m.contains("refusé")),
            "l'avis dit pourquoi"
        );
        app.panorama.streamdeck_notice = Some(("vieil avis".into(), Instant::now() - NOTICE));
        assert!(
            app.streamdeck_notice(&keys).is_none(),
            "un avis périmé ne se montre plus"
        );
        let _ = app.panorama_update(PMsg::StreamDeckPage(1));
        assert_eq!(app.panorama.streamdeck_page, 1);
        let _ = app.panorama_update(PMsg::StreamDeckPage(1));
        assert_eq!(app.panorama.streamdeck_page, 0, "en boucle");
        let _ = app.panorama_update(PMsg::StreamDeckPage(-1));
        assert_eq!(app.panorama.streamdeck_page, 1);
        // Une touche qui part efface l'avis.
        let _ = app.panorama_update(PMsg::StreamDeckPress(1));
        assert!(app.panorama.streamdeck_notice.is_none());
    }

    /// Sur un pavé vide, l'appui long sur une case ouvre le panneau sur
    /// cette case, le clavier emprunté ; la touche posée, il se referme et
    /// la case garde sa place.
    #[test]
    fn appui_long_ouvre_la_case() {
        let (mut app, _) = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-streamdeck-vide.lua"),
            true,
        );
        let win = Id::unique();
        app.panorama.preview = Some(Preview {
            win,
            virtual_size: (2560, 720),
            scale: 1.0,
        });
        let screen = PREVIEW.to_string();
        assert!(streamdeck::keys(&app.cfg).is_empty());
        let _ = app.panorama_update(PMsg::StreamDeckEdit(screen.clone(), 7));
        assert_eq!(
            app.panorama
                .module_sheet
                .as_ref()
                .map(|(s, m)| (s.as_str(), m.as_str())),
            Some((PREVIEW, streamdeck::ID))
        );
        assert_eq!(app.panorama.streamdeck_edit, Some(7));
        assert_eq!(
            app.panorama.module_sheet_keyboard,
            Some(win),
            "un champ à saisir"
        );
        let _ = app.panorama_update(PMsg::StreamDeckDraft(2, "hyprdesk lock".into()));
        let _ = app.panorama_update(PMsg::StreamDeckSave);
        let keys = streamdeck::keys(&app.cfg);
        assert_eq!(keys.len(), 8, "la huitième case est celle de la touche");
        assert_eq!(keys[7].command, "hyprdesk lock");
        assert!(
            app.panorama.module_sheet.is_none(),
            "posée : le panneau se referme"
        );
        assert_eq!(
            app.panorama.module_sheet_keyboard, None,
            "et rend le clavier"
        );
        assert_eq!(
            crate::panorama::modules::option(&app.cfg, streamdeck::ID, streamdeck::KEYS),
            "||\n||\n||\n||\n||\n||\n||\n||hyprdesk lock"
        );
        // Sans commande, rien ne se pose.
        let _ = app.panorama_update(PMsg::StreamDeckEdit(screen, 9));
        let _ = app.panorama_update(PMsg::StreamDeckSave);
        assert_eq!(streamdeck::keys(&app.cfg).len(), 8, "la case reste libre");
        assert!(
            app.panorama.module_sheet.is_some(),
            "le panneau reste, pour corriger"
        );
        assert!(
            app.panorama
                .module_sheet_status
                .as_ref()
                .is_some_and(|r| r.is_err())
        );
    }
}
