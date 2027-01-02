//! Les îlots (`hyprdesk islands`, MLG-894) : des fenêtres qui vont ensemble
//! sous un nom et une couleur. Une carte à clavier exclusif sur le calque
//! overlay, comme celle de « Forcer à quitter » : elle nomme et colore l'îlot
//! de la fenêtre active, ou en fait un nouveau, et liste ceux de l'écran pour
//! y aller ou y entrer.
//!
//! Kinesis les tient (`kinesis.dsp.island`) ; Hyprland n'en a pas.

use crate::ui::tokens::Shown as _;
use hyprpanel_core::ipc;
use iced::widget::{Space, button, checkbox, column, container, mouse_area, row, text, text_input};
use iced::window::Id;
use iced::{Alignment, Border, Color, Element, Length, Shadow, Task, Vector};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::{App, Msg, color};

pub const NAMESPACE: &str = "hyprdesk-islands";
const INPUT_ID: &str = "hyprdesk-island-name";
const WIDTH: f32 = 420.0;
const ROW: f32 = 40.0;
/// Îlots montrés au plus ; au-delà, la liste défile.
const SHOWN: usize = 6;
const SHADOW: f32 = 16.0;
/// Lettres d'un nom : il se lit d'un coup d'œil sur le cadre de l'îlot.
const NAME_MAX: usize = 32;

/// La palette de Kinesis (`ilots.rs`), dans le même ordre : sans choix, un
/// nouvel îlot prend la première couleur libre.
pub const COLORS: [(&str, &str); 8] = [
    ("#4f8ff7", "Bleu"),
    ("#2fb67c", "Vert"),
    ("#f2a33a", "Orange"),
    ("#e5566d", "Rouge"),
    ("#9b6cf2", "Violet"),
    ("#22b8cf", "Cyan"),
    ("#d65db1", "Rose"),
    ("#a3b13b", "Olive"),
];

/// Un îlot de l'écran actif, tel que Kinesis le dit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Island {
    pub name: String,
    #[serde(default)]
    pub color: String,
    /// La fenêtre active en est.
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub windows: Vec<String>,
}

pub struct Islands {
    pub win: Id,
    pub list: Vec<Island>,
    /// L'îlot que l'on nomme ; aucun : on en fait un.
    pub editing: Option<String>,
    pub name: String,
    pub color: String,
    /// Un nouvel îlot prend toutes les fenêtres en vue, et non la seule
    /// active avec celles qui lui sont collées.
    pub all_seen: bool,
    /// Ce que Kinesis a refusé.
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum IslMsg {
    /// Les îlots de l'écran, et celui qu'on veut nommer.
    Loaded(Result<Vec<Island>, String>, Option<String>),
    /// La surface de la carte est là : avant elle, aucun champ à qui donner
    /// le curseur.
    Shown(Id),
    Name(String),
    Color(&'static str),
    AllSeen(bool),
    /// Entrée, ou le bouton : crée, ou enregistre.
    Submit,
    Dissolve,
    Go(String),
    Join(String),
    Done(Result<(), String>),
    Cancel,
}

pub fn parse(text: &str) -> Result<Vec<Island>, String> {
    serde_json::from_str(text).map_err(|_| text.trim().to_string())
}

/// Lit les îlots de l'écran actif. Un Kinesis trop ancien, ou Hyprland, ne
/// connaît pas la demande.
fn read() -> Result<Vec<Island>, String> {
    let v = ipc::query_json("islands")
        .map_err(|_| crate::i18n::tr("Les îlots demandent un Kinesis à jour.").to_string())?;
    parse(&v.to_string())
}

/// Les commandes qui font ce que la carte demande, dans l'ordre.
fn orders(i: &Islands) -> Vec<String> {
    let q = |s: &str| format!("\"{}\"", ipc::lua_escape(s));
    let name = i.name.trim();
    match &i.editing {
        None => {
            let from = if i.all_seen { "visible" } else { "snapped" };
            let named = if name.is_empty() {
                String::new()
            } else {
                format!("name = {}, ", q(name))
            };
            vec![format!(
                "kinesis.dsp.island.create({{ {named}color = {}, from = \"{from}\" }})",
                q(&i.color)
            )]
        }
        Some(old) => {
            let mut v = Vec::new();
            let before = i.list.iter().find(|l| l.name == *old);
            if before.is_none_or(|b| b.color != i.color) {
                v.push(format!(
                    "kinesis.dsp.island.color({{ name = {}, color = {} }})",
                    q(old),
                    q(&i.color)
                ));
            }
            if !name.is_empty() && name != old {
                v.push(format!(
                    "kinesis.dsp.island.rename({{ name = {}, to = {} }})",
                    q(old),
                    q(name)
                ));
            }
            v
        }
    }
}

/// Joue ces commandes ; la première refusée arrête tout et dit pourquoi.
fn play(orders: Vec<String>) -> Task<Msg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                for o in orders {
                    let said = crate::hypr::dispatch_kinesis(&o).map_err(|e| e.to_string())?;
                    if said.trim() != "ok" {
                        return Err(reason(&said));
                    }
                }
                Ok(())
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        },
        |r| Msg::Islands(IslMsg::Done(r)),
    )
}

/// Le clavier au nom, le nom choisi en entier : on écrit par-dessus.
fn focus_name() -> Task<Msg> {
    Task::batch([
        iced::widget::operation::focus(INPUT_ID),
        iced::widget::operation::select_all(INPUT_ID),
    ])
}

/// Le refus de Kinesis, en mots de la carte : les deux qu'on rencontre
/// vraiment, sinon le sien.
fn reason(said: &str) -> String {
    if said.contains("plan libre") {
        crate::i18n::tr(
            "Les îlots vivent là où les fenêtres flottent : plan infini, ou disposition libre.",
        )
        .to_string()
    } else if said.contains("porte déjà ce nom") {
        crate::i18n::tr("Un îlot porte déjà ce nom.").to_string()
    } else if said.contains("aucune fenêtre") {
        crate::i18n::tr("Aucune fenêtre à réunir ici.").to_string()
    } else {
        said.trim().to_string()
    }
}

/// La première couleur qu'aucun îlot n'a.
fn free_color(list: &[Island]) -> &'static str {
    COLORS
        .iter()
        .map(|(c, _)| *c)
        .find(|c| list.iter().all(|i| i.color != *c))
        .unwrap_or(COLORS[list.len() % COLORS.len()].0)
}

fn parsed(hex: &str) -> Option<Color> {
    hex.parse().ok()
}

fn windows_label(n: usize) -> String {
    if n == 1 {
        crate::tr!("1 fenêtre").to_string()
    } else {
        crate::tr!("{n} fenêtres", n = n)
    }
}

fn surface_height() -> f32 {
    SHOWN as f32 * (ROW + 4.0) + 330.0 + 2.0 * SHADOW
}

impl Islands {
    /// La carte sur ces îlots : celui nommé, sinon celui de la fenêtre
    /// active, sinon un nouveau.
    fn on(win: Id, list: Vec<Island>, wanted: Option<&str>) -> Self {
        let edited = list
            .iter()
            .find(|i| Some(i.name.as_str()) == wanted)
            .or_else(|| list.iter().find(|i| i.active));
        let (editing, name, color) = match edited {
            Some(i) => (Some(i.name.clone()), i.name.clone(), i.color.clone()),
            None => (None, String::new(), free_color(&list).to_string()),
        };
        Self {
            win,
            list,
            editing,
            name,
            color,
            all_seen: false,
            error: None,
        }
    }

    /// Les scènes de l'aperçu : trois îlots, l'active hors de tous ou dans
    /// le deuxième.
    pub(in crate::ui) fn demo(known: bool) -> Self {
        let island = |k: usize, name: &str, n: usize| Island {
            name: name.into(),
            color: COLORS[k].0.into(),
            active: known && k == 1,
            windows: vec![String::new(); n],
        };
        let list = vec![
            island(0, "Développement", 4),
            island(1, "Musique", 1),
            island(3, "Veille", 3),
        ];
        let mut i = Self::on(Id::unique(), list, None);
        if known {
            i.error = Some(reason("îlot : un îlot porte déjà ce nom"));
        }
        i
    }
}

impl App {
    /// `hyprdesk islands` : ouvre la carte, ou la referme.
    pub(super) fn islands_toggle(&mut self) -> Task<Msg> {
        if self.islands.is_some() {
            return self.close_islands();
        }
        Self::islands_open(None)
    }

    /// Ouvre la carte sur cet îlot : Kinesis l'a demandé, par un clic droit
    /// sur son nom.
    pub(super) fn islands_open(wanted: Option<String>) -> Task<Msg> {
        Task::perform(
            async move {
                let r = tokio::task::spawn_blocking(read)
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
                (r, wanted)
            },
            |(r, wanted)| Msg::Islands(IslMsg::Loaded(r, wanted)),
        )
    }

    pub(super) fn close_islands(&mut self) -> Task<Msg> {
        match self.islands.take() {
            Some(i) => iced::window::close(i.win),
            None => Task::none(),
        }
    }

    pub(super) fn islands_update(&mut self, m: IslMsg) -> Task<Msg> {
        if let IslMsg::Loaded(read, wanted) = m {
            let (list, error) = match read {
                Ok(l) => (l, None),
                Err(e) => (Vec::new(), Some(e)),
            };
            let open = self.islands.as_ref().map(|i| i.win);
            let win = open.unwrap_or_else(Id::unique);
            let mut i = Islands::on(win, list, wanted.as_deref());
            i.error = error;
            self.islands = Some(i);
            if open.is_some() {
                return focus_name();
            }
            return Task::batch([
                // Deux cartes à clavier exclusif ne se superposent pas.
                self.close_switcher(),
                self.close_force_quit(),
                Task::done(Msg::NewLayerShell {
                    settings: NewLayerShellSettings {
                        size: Some(((WIDTH + 2.0 * SHADOW) as u32, surface_height() as u32)),
                        layer: Layer::Overlay,
                        anchor: LsAnchor::empty(),
                        exclusive_zone: Some(-1),
                        keyboard_interactivity: KeyboardInteractivity::Exclusive,
                        output_option: OutputOption::Active,
                        namespace: Some(NAMESPACE.into()),
                        ..Default::default()
                    },
                    id: win,
                }),
            ]);
        }
        let Some(i) = self.islands.as_mut() else {
            return Task::none();
        };
        match m {
            IslMsg::Shown(id) if id == i.win => focus_name(),
            IslMsg::Shown(_) => Task::none(),
            IslMsg::Name(n) => {
                i.name = n.chars().take(NAME_MAX).collect();
                i.error = None;
                Task::none()
            }
            IslMsg::Color(c) => {
                i.color = c.to_string();
                Task::none()
            }
            IslMsg::AllSeen(b) => {
                i.all_seen = b;
                Task::none()
            }
            IslMsg::Submit => {
                let o = orders(i);
                if o.is_empty() {
                    return self.close_islands();
                }
                play(o)
            }
            IslMsg::Dissolve => match &i.editing {
                Some(name) => play(vec![format!(
                    "kinesis.dsp.island.dissolve({{ name = \"{}\" }})",
                    ipc::lua_escape(name)
                )]),
                None => Task::none(),
            },
            IslMsg::Go(name) => play(vec![format!(
                "kinesis.dsp.island.focus({{ name = \"{}\" }})",
                ipc::lua_escape(&name)
            )]),
            IslMsg::Join(name) => play(vec![format!(
                "kinesis.dsp.island.join({{ name = \"{}\" }})",
                ipc::lua_escape(&name)
            )]),
            IslMsg::Done(Ok(())) | IslMsg::Cancel => self.close_islands(),
            IslMsg::Done(Err(e)) => {
                i.error = Some(e);
                focus_name()
            }
            IslMsg::Loaded(..) => Task::none(),
        }
    }

    pub(in crate::ui) fn view_islands(&self) -> Element<'_, Msg> {
        let Some(i) = &self.islands else {
            return Space::new().into();
        };
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, 1.0);
        let dim = Color { a: 0.6, ..fg };
        let accent = color(th.accent, 1.0);
        let bg = color(
            th.bg,
            th.shown(crate::config::Place::Menus).opacity.max(0.97),
        );
        let ts = crate::ui::tokens::ts;
        let label = |s: &'static str, size: f32, c: Color| {
            crate::i18n::text(s).font(self.font).size(ts(size)).color(c)
        };
        let word = |s: &'static str| crate::i18n::text(s).font(self.font).size(ts(13.0));
        let title = match i.editing {
            Some(_) => "Îlot de fenêtres",
            None => "Nouvel îlot de fenêtres",
        };
        let name = text_input(crate::i18n::tr("Nom de l'îlot"), &i.name)
            .id(INPUT_ID)
            .font(self.font)
            .size(ts(13.0))
            .padding([8, 10])
            .on_input(|v| Msg::Islands(IslMsg::Name(v)))
            .on_submit(Msg::Islands(IslMsg::Submit));
        let mut swatches = row![].spacing(8);
        for (hex, said) in COLORS {
            let c = parsed(hex).unwrap_or(accent);
            let chosen = i.color.eq_ignore_ascii_case(hex);
            let dot = button(Space::new().width(24).height(24))
                .padding(0)
                .style(move |_, st| button::Style {
                    background: Some(c.into()),
                    border: Border::default()
                        .rounded(12)
                        .width(if chosen {
                            3
                        } else if matches!(st, button::Status::Hovered) {
                            2
                        } else {
                            0
                        })
                        .color(fg),
                    ..Default::default()
                })
                .on_press(Msg::Islands(IslMsg::Color(hex)));
            swatches = swatches.push(iced::widget::tooltip(
                dot,
                container(label(said, 11.0, fg))
                    .padding([4, 8])
                    .style(container::rounded_box),
                iced::widget::tooltip::Position::Bottom,
            ));
        }
        let mut body = column![label(title, 12.0, dim), name, swatches].spacing(12);
        if i.editing.is_none() {
            body = body.push(
                checkbox(i.all_seen)
                    .label(crate::i18n::tr("Avec toutes les fenêtres en vue"))
                    .font(self.font)
                    .text_size(ts(13.0))
                    .on_toggle(|b| Msg::Islands(IslMsg::AllSeen(b))),
            );
        }
        if let Some(e) = &i.error {
            body = body.push(
                text(e.clone())
                    .font(self.font)
                    .size(ts(12.0))
                    .color(crate::ui::tone::danger()),
            );
        }
        let mut commands = row![].spacing(8);
        if i.editing.is_some() {
            commands = commands.push(
                button(word("Défaire l'îlot"))
                    .padding([6, 14])
                    .style(button::text)
                    .on_press(Msg::Islands(IslMsg::Dissolve)),
            );
        }
        commands = commands
            .push(Space::new().width(Length::Fill))
            .push(
                button(word("Annuler"))
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press(Msg::Islands(IslMsg::Cancel)),
            )
            .push(
                button(word(if i.editing.is_some() {
                    "Enregistrer"
                } else {
                    "Créer"
                }))
                .padding([6, 14])
                .on_press(Msg::Islands(IslMsg::Submit)),
            );
        body = body.push(commands);
        if !i.list.is_empty() {
            let mut list = column![label("Îlots de cet écran", 12.0, dim)].spacing(4);
            for l in &i.list {
                let c = parsed(&l.color).unwrap_or(accent);
                let mut line = row![
                    container(Space::new().width(12).height(12)).style(move |_| {
                        container::Style {
                            background: Some(c.into()),
                            border: Border::default().rounded(6),
                            ..Default::default()
                        }
                    }),
                    text(l.name.clone())
                        .font(self.font)
                        .size(ts(13.0))
                        .color(fg)
                        .width(Length::Fill)
                        .wrapping(iced::widget::text::Wrapping::None),
                    text(windows_label(l.windows.len()))
                        .font(self.font)
                        .size(ts(11.0))
                        .color(dim),
                ]
                .spacing(10)
                .height(ROW)
                .align_y(Alignment::Center);
                if !l.active {
                    line = line.push(
                        button(crate::i18n::text("Y entrer").font(self.font).size(ts(12.0)))
                            .padding([4, 10])
                            .style(button::secondary)
                            .on_press(Msg::Islands(IslMsg::Join(l.name.clone()))),
                    );
                }
                list = list.push(
                    mouse_area(container(line).padding([0, 8]))
                        .interaction(iced::mouse::Interaction::Pointer)
                        .on_press(Msg::Islands(IslMsg::Go(l.name.clone()))),
                );
            }
            body = body.push(
                container(iced::widget::scrollable(list).width(Length::Fill))
                    .max_height(SHOWN as f32 * (ROW + 4.0) + 20.0),
            );
        }
        let card = container(body.width(Length::Fill))
            .padding(16)
            .width(WIDTH)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border::default()
                    .rounded(super::design::RADIUS)
                    .width(1)
                    .color(Color { a: 0.12, ..fg }),
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                    offset: Vector::new(0.0, 8.0),
                    blur_radius: 22.0,
                },
                text_color: Some(fg),
                ..Default::default()
            });
        container(card)
            .padding(SHADOW)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = r##"[
        {"name":"travail","color":"#4f8ff7","layout":"free","active":false,"windows":["0x1","0x2"]},
        {"name":"lecture","color":"#d65db1","layout":"free","active":true,"windows":["0x3"]}
    ]"##;

    #[test]
    fn la_carte_s_ouvre_sur_le_bon_ilot() {
        let list = parse(SAID).unwrap();
        // Sans rien demander : celui de la fenêtre active.
        let i = Islands::on(Id::unique(), list.clone(), None);
        assert_eq!(i.editing.as_deref(), Some("lecture"));
        assert_eq!(i.color, "#d65db1");
        // Par un clic droit sur son nom : celui-là.
        let i = Islands::on(Id::unique(), list.clone(), Some("travail"));
        assert_eq!(i.name, "travail");
        // La fenêtre active n'est d'aucun : un nouveau, de la première
        // couleur libre.
        let i = Islands::on(Id::unique(), list[..1].to_vec(), None);
        assert_eq!((i.editing.as_deref(), i.color.as_str()), (None, "#2fb67c"));
        // Kinesis refuse : ses mots, pas une liste vide.
        assert_eq!(parse("unknown request\n").unwrap_err(), "unknown request");
    }

    #[test]
    fn commandes_d_un_nouvel_ilot() {
        let mut i = Islands::on(Id::unique(), Vec::new(), None);
        assert_eq!(
            orders(&i),
            ["kinesis.dsp.island.create({ color = \"#4f8ff7\", from = \"snapped\" })"]
        );
        i.name = "  rédaction \"v2\" ".into();
        i.all_seen = true;
        assert_eq!(
            orders(&i),
            [
                "kinesis.dsp.island.create({ name = \"rédaction \\\"v2\\\"\", \
                 color = \"#4f8ff7\", from = \"visible\" })"
            ]
        );
    }

    #[test]
    fn commandes_d_un_ilot_connu() {
        let mut i = Islands::on(Id::unique(), parse(SAID).unwrap(), None);
        // Rien de changé, ou un nom effacé : rien à demander.
        assert!(orders(&i).is_empty());
        i.name = " ".into();
        assert!(orders(&i).is_empty());
        // La couleur d'abord : elle désigne encore l'îlot par son ancien nom.
        i.name = "veille".into();
        i.color = "#22b8cf".into();
        assert_eq!(
            orders(&i),
            [
                "kinesis.dsp.island.color({ name = \"lecture\", color = \"#22b8cf\" })",
                "kinesis.dsp.island.rename({ name = \"lecture\", to = \"veille\" })"
            ]
        );
    }
}
