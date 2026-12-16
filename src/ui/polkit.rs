//! Agent d'authentification polkit en processus à part : `hyprdesk polkit-ui`
//! (MLG-153), lancé et supervisé par le démon comme composant de session.
//! Le mot de passe d'administration ne transite jamais par le démon, qui
//! exécute la configuration Lua et les plugins de l'utilisateur : ce
//! processus ne charge aucun Lua (thème lu dans l'état du verrouillage, en
//! JSON ; langue lue dans settings.lua comme texte).
//!
//! L'agent (`crate::polkit`) est enregistré par un abonnement ; chaque
//! saisie demandée par polkit ouvre une carte du thème au centre de l'écran
//! actif (message de l'action, compte, détails, mot de passe). La réponse
//! repart par un canal à usage unique vers l'agent, qui l'écrit à l'outil de
//! polkit puis l'efface ; ici, la saisie est effacée dès l'envoi. Le démon ne
//! garde que le dessin de la carte ([`card`]), pour l'aperçu.

use std::sync::{Arc, Mutex};

use iced::futures::{SinkExt, Stream};
use iced::widget::{button, column, container, row, text, text_input};
use iced::window::Id;
use iced::{Alignment, Border, Color, Element, Length, Shadow, Task, Vector};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use tokio::sync::oneshot;

use iced::Font;
use iced_layershell::build_pattern::daemon;
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;

use super::{App, Msg, color};
use crate::config::Rgba;
use crate::polkit::{Prompter, Reply, Request};

pub const NAMESPACE: &str = "hyprdesk-polkit";
const INPUT_ID: &str = "hyprdesk-polkit-password";
const WIDTH: f32 = 460.0;
const HEIGHT: f32 = 268.0;
const SHADOW: f32 = 18.0;

/// Réponse attendue par l'agent (une seule fois).
#[derive(Clone)]
pub struct Responder(Arc<Mutex<Option<oneshot::Sender<Option<String>>>>>);

impl std::fmt::Debug for Responder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Responder")
    }
}

impl Responder {
    /// Sans agent au bout (aperçu) : la réponse se perd.
    pub fn detached() -> Responder {
        Responder(Arc::new(Mutex::new(None)))
    }

    /// Envoie la saisie (`None` : annulé) ; sans effet si déjà répondu.
    pub fn send(&self, v: Option<String>) {
        if let Some(tx) = self.0.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send(v);
        }
    }
}

/// Ce que l'agent demande à l'interface.
#[derive(Debug, Clone)]
pub enum Event {
    Prompt {
        req: Request,
        text: String,
        echo: bool,
        reply: Responder,
    },
    Show {
        text: String,
        error: bool,
    },
    Done {
        ok: bool,
    },
    /// L'état de l'agent a changé (`crate::polkit::state()`).
    State,
}

#[derive(Debug, Clone)]
pub enum PMsg {
    Event(Event),
    Input(String),
    Submit,
    Cancel,
    /// Déplie ou replie les détails de la demande.
    Details,
}

/// Hauteur de la carte : détails dépliés, une ligne par détail en plus.
fn height(d: &Dialog) -> f32 {
    if d.show_details && !d.req.details.is_empty() {
        HEIGHT + 12.0 + 18.0 * d.req.details.len().min(6) as f32
    } else {
        HEIGHT
    }
}

/// Prompter de l'agent : relaie vers l'interface et attend la réponse.
struct UiPrompter {
    tx: tokio::sync::mpsc::UnboundedSender<Event>,
}

impl Prompter for UiPrompter {
    fn prompt<'a>(&'a self, req: &'a Request, text: &'a str, echo: bool) -> Reply<'a> {
        Box::pin(async move {
            // Économiseur d'écran en cours (MLG-489) : la carte attend qu'il
            // s'arrête. Ouverte par-dessus (couche Overlay, la plus récente
            // devant), elle percerait l'économiseur alors qu'il garde le
            // clavier ; polkit attend la réponse sans délai, et l'économiseur
            // s'arrête au premier geste.
            while hyprdesk_screensaver::running() {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            let (tx, rx) = oneshot::channel();
            let ev = Event::Prompt {
                req: req.clone(),
                text: text.to_string(),
                echo,
                reply: Responder(Arc::new(Mutex::new(Some(tx)))),
            };
            self.tx.send(ev).ok()?;
            rx.await.ok().flatten()
        })
    }

    fn show(&self, _req: &Request, text: &str, error: bool) {
        let _ = self.tx.send(Event::Show {
            text: text.to_string(),
            error,
        });
    }

    fn done(&self, _req: &Request, ok: bool) {
        let _ = self.tx.send(Event::Done { ok });
    }
}

/// Abonnement : enregistre l'agent auprès de polkit pour la session et
/// relaie ses demandes. Un autre agent tient la session (polkit-kde…) :
/// « occupé », et un nouvel essai toutes les 5 s, pour prendre la main dès
/// qu'il s'arrête ; une autre erreur : nouvel essai, de plus en plus espacé.
pub fn stream() -> impl Stream<Item = Event> {
    iced::stream::channel(
        8,
        async move |mut out: iced::futures::channel::mpsc::Sender<Event>| {
            use crate::polkit::{AgentState, is_busy_error, retry_delay, set_state};
            let mut attempt = 0u32;
            let mut last: Option<AgentState> = None;
            loop {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                match crate::polkit::register(Arc::new(UiPrompter { tx })).await {
                    Ok((conn, session)) => {
                        // Écrit seulement après la réponse positive de polkit.
                        tracing::info!(
                            "{}",
                            crate::tr!("agent polkit en place (session {s})", s = session)
                        );
                        set_state(AgentState::Active(session));
                        let _ = out.send(Event::State).await;
                        while let Some(ev) = rx.recv().await {
                            if out.send(ev).await.is_err() {
                                break;
                            }
                        }
                        drop(conn);
                        tracing::error!(
                            "{}",
                            crate::i18n::tr(
                                "agent polkit : relais interrompu, nouvel enregistrement"
                            )
                        );
                        attempt = 0;
                        last = None;
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let busy = is_busy_error(&msg);
                        let st = if busy {
                            AgentState::Busy(crate::takeover::polkit_holder())
                        } else {
                            AgentState::Error(msg.clone())
                        };
                        // Journalisé à chaque changement d'état, pas à chaque essai.
                        if last.as_ref() != Some(&st) {
                            tracing::warn!(
                                "{}",
                                crate::tr!(
                                    "agent polkit non enregistré : {state} — {e}",
                                    state = st.text(),
                                    e = msg
                                )
                            );
                            set_state(st.clone());
                            let _ = out.send(Event::State).await;
                            last = Some(st);
                        }
                        tokio::time::sleep(retry_delay(attempt, busy)).await;
                        if !busy {
                            attempt = attempt.saturating_add(1);
                        }
                    }
                }
            }
        },
    )
}

/// Carte ouverte.
pub struct Dialog {
    pub win: Id,
    pub req: Request,
    pub text: String,
    pub echo: bool,
    /// Saisie : effacée (pas seulement libérée) à chaque remplacement.
    pub input: zeroize::Zeroizing<String>,
    /// Dernier message de PAM (texte, erreur).
    pub message: Option<(String, bool)>,
    pub reply: Option<Responder>,
    /// Détails de la demande dépliés (commande de pkexec…).
    pub show_details: bool,
}

/// Couleurs et polices de la carte.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub fg: Rgba,
    pub bg: Rgba,
    pub accent: Rgba,
    pub font: Font,
    pub title_font: Font,
}

/// La carte de saisie (démon pour l'aperçu, agent pour de vrai).
pub fn card<'a>(d: &'a Dialog, look: &Look) -> Element<'a, PMsg> {
    // Contrastes WCAG AA garantis (texte 4,5:1, champ et boutons 3:1),
    // sur un fond opaque : la fenêtre ne dépend pas de ce qu'il y a dessous.
    let r = crate::theme::readable(look.fg, look.bg, look.accent);
    let (font, title_font) = (look.font, look.title_font);
    let fg = color(r.fg, 1.0);
    let dim = color(r.dim, 1.0);
    let error = color(r.error, 1.0);
    let edge = color(r.edge, 1.0);
    let focus = color(r.focus, 1.0);
    let btn = color(r.button, 1.0);
    let on_btn = color(r.on_button, 1.0);
    let bg = color(look.bg, 1.0);
    let waiting = d.reply.is_none();
    let wrap = |m: PMsg| m;
    let mut input = text_input(
        if waiting {
            crate::i18n::tr("Vérification…")
        } else {
            d.text.trim_end().trim_end_matches(':').trim_end()
        },
        d.input.as_str(),
    )
    .id(INPUT_ID)
    .secure(!d.echo)
    .font(font)
    .size(crate::ui::tokens::ts(15.0))
    .padding(12)
    .width(Length::Fill)
    .style(move |_, status| {
        let border = match status {
            text_input::Status::Focused { .. } => focus,
            _ if d.message.as_ref().is_some_and(|(_, e)| *e) => error,
            _ => edge,
        };
        text_input::Style {
            background: bg.into(),
            border: Border::default().rounded(10).width(2).color(border),
            icon: fg,
            placeholder: dim,
            value: fg,
            selection: Color { a: 0.4, ..focus },
        }
    });
    if !waiting {
        input = input
            .on_input(move |s| wrap(PMsg::Input(s)))
            .on_submit(wrap(PMsg::Submit));
    }
    let mut col = column![
        text(crate::i18n::tr("Authentification requise"))
            .font(title_font)
            .size(crate::ui::tokens::ts(22.0))
            .color(fg),
        text(d.req.message.clone())
            .font(font)
            .size(crate::ui::tokens::ts(13.0))
            .color(fg),
        text(crate::tr!(
            "Compte : {u} · {a}",
            u = d.req.user,
            a = d.req.action
        ))
        .font(font)
        .size(crate::ui::tokens::ts(11.0))
        .color(dim),
    ]
    .spacing(12);
    // Détails de la demande (commande exacte de pkexec…), dépliés à la demande.
    if d.show_details {
        let mut lines = column![].spacing(2);
        for (k, v) in d.req.details.iter().take(6) {
            lines = lines.push(
                text(format!("{k} : {v}"))
                    .font(iced::Font::MONOSPACE)
                    .size(crate::ui::tokens::ts(11.0))
                    .color(fg)
                    .wrapping(iced::widget::text::Wrapping::None),
            );
        }
        col = col.push(lines);
    }
    col = col.push(input);
    if let Some((m, is_error)) = &d.message {
        col = col.push(
            text(m.clone())
                .font(font)
                .size(crate::ui::tokens::ts(12.0))
                .color(if *is_error { error } else { dim }),
        );
    }
    // Désactivé (vérification en cours) : mêmes couleurs, donc mêmes
    // contrastes ; seul le contour passe à la couleur des champs.
    let ok_style = move |_: &iced::Theme, st: button::Status| button::Style {
        background: Some(
            match st {
                button::Status::Hovered | button::Status::Pressed => {
                    color(crate::theme::mix(r.button, r.on_button, 0.12), 1.0)
                }
                _ => btn,
            }
            .into(),
        ),
        text_color: on_btn,
        border: Border::default().rounded(10).width(2).color(
            if matches!(st, button::Status::Disabled) {
                edge
            } else {
                btn
            },
        ),
        ..Default::default()
    };
    let cancel_style = move |_: &iced::Theme, st: button::Status| button::Style {
        background: matches!(st, button::Status::Hovered | button::Status::Pressed)
            .then(|| Color { a: 0.12, ..fg }.into()),
        text_color: fg,
        border: Border::default().rounded(10).width(2).color(edge),
        ..Default::default()
    };
    let mut ok = button(
        text(crate::i18n::tr("Authentifier"))
            .font(font)
            .size(crate::ui::tokens::ts(13.0)),
    )
    .padding([8, 16])
    .style(ok_style);
    if !waiting {
        ok = ok.on_press(wrap(PMsg::Submit));
    }
    let details: Element<'_, PMsg> = if d.req.details.is_empty() {
        iced::widget::Space::new().into()
    } else {
        button(
            text(if d.show_details {
                crate::i18n::tr("Masquer les détails")
            } else {
                crate::i18n::tr("Détails")
            })
            .font(font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        )
        .padding([6, 4])
        .style(|_, _| button::Style::default())
        .on_press(wrap(PMsg::Details))
        .into()
    };
    col = col.push(
        row![
            details,
            iced::widget::Space::new().width(Length::Fill),
            button(
                text(crate::i18n::tr("Annuler"))
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
            )
            .padding([8, 16])
            .style(cancel_style)
            .on_press(wrap(PMsg::Cancel)),
            ok,
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );
    let card = container(col)
        .padding(22)
        .width(WIDTH)
        .height(height(d))
        .style(move |_| container::Style {
            background: Some(bg.into()),
            border: Border::default()
                .rounded(super::design::RADIUS)
                .width(1)
                .color(edge),
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                offset: Vector::new(0.0, 8.0),
                blur_radius: 22.0,
            },
            text_color: Some(fg),
            ..Default::default()
        });
    container(card).padding(SHADOW).into()
}

impl App {
    /// La carte polkit de l'aperçu (`hyprdesk preview polkit`) ; le démon
    /// n'est plus l'agent.
    pub(super) fn view_polkit(&self) -> Element<'_, Msg> {
        let Some(d) = &self.polkit else {
            return iced::widget::Space::new().into();
        };
        let th = &self.cfg.general.theme;
        let look = Look {
            fg: th.fg,
            bg: th.bg,
            accent: th.accent,
            font: self.font,
            title_font: self.title_font(),
        };
        card(d, &look).map(|_| Msg::Noop)
    }
}

// ---------------------------------------------------------------------------
// Processus de l'agent

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum AMsg {
    P(PMsg),
    /// Carte affichée : son champ existe, il peut prendre le clavier.
    Opened,
    Closed(Id),
}

struct Agent {
    dialog: Option<Dialog>,
    look: Look,
}

impl Agent {
    fn boot() -> (Agent, Task<AMsg>) {
        // Thème : celui que le démon prépare pour le verrouillage (JSON).
        let st = crate::lock::state::read();
        let rgba = |c: [u8; 4]| Rgba(c[0], c[1], c[2], c[3]);
        let font = match &st.font {
            Some(f) if !f.is_empty() => Font::with_name(Box::leak(f.clone().into_boxed_str())),
            _ => crate::fonts::DEFAULT,
        };
        let look = Look {
            fg: rgba(st.fg),
            bg: rgba(st.background),
            accent: rgba(st.accent),
            font,
            title_font: Font {
                weight: iced::font::Weight::Bold,
                ..font
            },
        };
        (Agent { dialog: None, look }, Task::none())
    }

    fn update(&mut self, m: AMsg) -> Task<AMsg> {
        match m {
            AMsg::P(PMsg::Event(Event::State)) => Task::none(),
            AMsg::Opened => iced::widget::operation::focus(INPUT_ID),
            AMsg::P(PMsg::Event(Event::Prompt {
                req,
                text,
                echo,
                reply,
            })) => {
                if let Some(d) = self.dialog.as_mut() {
                    // Nouvelle tentative : même carte, message gardé.
                    d.req = req;
                    d.text = text;
                    d.echo = echo;
                    crate::lock::pam::wipe(&mut d.input);
                    d.reply = Some(reply);
                    return iced::widget::operation::focus(INPUT_ID);
                }
                let win = Id::unique();
                self.dialog = Some(Dialog {
                    win,
                    req,
                    text,
                    echo,
                    input: Default::default(),
                    message: None,
                    reply: Some(reply),
                    show_details: false,
                });
                // Le champ est désigné à l'ouverture (`Opened`) : avant, il
                // n'existe pas encore.
                Task::done(AMsg::NewLayerShell {
                    settings: NewLayerShellSettings {
                        size: Some((
                            (WIDTH + 2.0 * SHADOW) as u32,
                            (HEIGHT + 2.0 * SHADOW) as u32,
                        )),
                        layer: Layer::Overlay,
                        // Sans ancre : centrée par le compositeur.
                        anchor: LsAnchor::empty(),
                        exclusive_zone: Some(-1),
                        // À la demande (comme la carte myMFA, MLG-106) : un clic
                        // ailleurs reprend le clavier, jamais de session figée.
                        keyboard_interactivity: KeyboardInteractivity::OnDemand,
                        output_option: OutputOption::Active,
                        namespace: Some(NAMESPACE.into()),
                        ..Default::default()
                    },
                    id: win,
                })
            }
            AMsg::P(PMsg::Event(Event::Show { text, error })) => {
                if let Some(d) = self.dialog.as_mut() {
                    d.message = Some((text, error));
                }
                Task::none()
            }
            AMsg::P(PMsg::Event(Event::Done { ok })) => {
                eprintln!(
                    "{}",
                    if ok {
                        crate::i18n::tr("polkit : autorisé")
                    } else {
                        crate::i18n::tr("polkit : refusé ou annulé")
                    }
                );
                self.close()
            }
            AMsg::P(PMsg::Input(s)) => {
                if let Some(d) = self.dialog.as_mut() {
                    crate::lock::pam::wipe(&mut d.input);
                    *d.input = s;
                }
                Task::none()
            }
            AMsg::P(PMsg::Submit) => {
                if let Some(d) = self.dialog.as_mut()
                    && let Some(r) = d.reply.take()
                {
                    d.message = None;
                    r.send(Some(std::mem::take(&mut *d.input)));
                }
                Task::none()
            }
            AMsg::P(PMsg::Details) => match self.dialog.as_mut() {
                Some(d) => {
                    d.show_details = !d.show_details;
                    Task::done(AMsg::SizeChange {
                        id: d.win,
                        size: (
                            (WIDTH + 2.0 * SHADOW) as u32,
                            (height(d) + 2.0 * SHADOW) as u32,
                        ),
                    })
                }
                None => Task::none(),
            },
            AMsg::P(PMsg::Cancel) => {
                if let Some(r) = self.dialog.as_mut().and_then(|d| d.reply.take()) {
                    r.send(None);
                }
                self.close()
            }
            // Carte fermée par le compositeur : la saisie est annulée.
            AMsg::Closed(id) => {
                if self.dialog.as_ref().is_some_and(|d| d.win == id)
                    && let Some(mut d) = self.dialog.take()
                {
                    if let Some(r) = d.reply.take() {
                        r.send(None);
                    }
                    crate::lock::pam::wipe(&mut d.input);
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Ferme la carte ; une saisie encore attendue est annulée.
    fn close(&mut self) -> Task<AMsg> {
        match self.dialog.take() {
            Some(mut d) => {
                if let Some(r) = d.reply.take() {
                    r.send(None);
                }
                crate::lock::pam::wipe(&mut d.input);
                iced::window::close(d.win)
            }
            None => Task::none(),
        }
    }

    fn view(&self, id: Id) -> Element<'_, AMsg> {
        match &self.dialog {
            Some(d) if d.win == id => card(d, &self.look).map(AMsg::P),
            _ => iced::widget::Space::new().into(),
        }
    }

    fn subscription(&self) -> iced::Subscription<AMsg> {
        iced::Subscription::batch([
            iced::Subscription::run(stream).map(|e| AMsg::P(PMsg::Event(e))),
            iced::window::open_events().map(|_| AMsg::Opened),
            iced::window::close_events().map(AMsg::Closed),
            // Échap annule la demande, comme « Annuler » (HIG PRES-01).
            iced::event::listen_with(|e, _, _| touche(e)),
        ])
    }
}

/// Touche qui agit sur la carte : Échap annule ; toute autre touche (dont
/// Entrée, qui envoie la saisie) reste au champ.
fn touche(e: iced::Event) -> Option<AMsg> {
    match e {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            ..
        }) => Some(AMsg::P(PMsg::Cancel)),
        _ => None,
    }
}

/// `hyprdesk polkit-ui` : l'agent polkit de la session, avec sa carte. Une
/// seule instance par session.
pub fn run(config_path: std::path::PathBuf) -> std::process::ExitCode {
    let verrou = crate::policy::private_runtime_or_unusable().join("hyprdesk-polkit.lock");
    let Ok(_garde) = crate::single::acquire(&verrou) else {
        eprintln!(
            "{}",
            crate::i18n::tr("hyprdesk polkit-ui : un agent hyprdesk tourne déjà")
        );
        return std::process::ExitCode::SUCCESS;
    };
    crate::i18n::init_cli(&config_path);
    // Pas de presse-papiers : rien à coller dans le champ du mot de passe.
    iced_layershell::disable_clipboard();
    let r = daemon(
        Agent::boot,
        || NAMESPACE.to_string(),
        Agent::update,
        Agent::view,
    )
    .subscription(Agent::subscription)
    .style(|_, _| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: Color::WHITE,
    })
    .settings(Settings {
        fonts: crate::fonts::bundled(),
        default_font: crate::fonts::DEFAULT,
        layer_settings: LayerShellSettings {
            start_mode: StartMode::Background,
            ..Default::default()
        },
        ..Default::default()
    })
    .run();
    match r {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", crate::tr!("hyprdesk polkit-ui : {e}", e = e));
            std::process::ExitCode::FAILURE
        }
    }
}

/// Composant de session du démon : l'agent, relancé s'il s'arrête.
pub fn component() -> crate::config::ComponentDef {
    // `hyprdesk-polkit` s'il est installé à côté, sinon `hyprdesk polkit-ui`.
    crate::config::ComponentDef {
        name: COMPONENT.into(),
        exec: crate::companion::command(crate::companion::POLKIT, "polkit-ui"),
        restart: true,
    }
}

/// Nom du composant de session.
pub const COMPONENT: &str = "polkit-agent";

#[cfg(test)]
mod tests {
    use super::*;

    /// Échap, et elle seule, annule la demande (HIG PRES-01).
    #[test]
    fn echap_annule() {
        let pressed = |key: iced::keyboard::Key| {
            touche(iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                modified_key: key.clone(),
                physical_key: iced::keyboard::key::Physical::Code(
                    iced::keyboard::key::Code::Escape,
                ),
                location: iced::keyboard::Location::Standard,
                modifiers: iced::keyboard::Modifiers::default(),
                text: None,
                repeat: false,
                key,
            }))
        };
        assert!(matches!(
            pressed(iced::keyboard::Key::Named(
                iced::keyboard::key::Named::Escape
            )),
            Some(AMsg::P(PMsg::Cancel))
        ));
        assert!(
            pressed(iced::keyboard::Key::Named(
                iced::keyboard::key::Named::Enter
            ))
            .is_none(),
            "Entrée reste au champ"
        );
    }

    #[tokio::test]
    async fn la_reponse_rejoint_l_agent() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let p = UiPrompter { tx };
        let req = Request {
            action: "a".into(),
            message: "m".into(),
            user: "alice".into(),
            cookie: "c".into(),
            attempt: 1,
            details: Vec::new(),
        };
        let ask = tokio::spawn(async move { p.prompt(&req, "Mot de passe :", false).await });
        let Some(Event::Prompt { reply, echo, .. }) = rx.recv().await else {
            panic!("pas de demande");
        };
        assert!(!echo);
        reply.send(Some("s3cret".into()));
        // Une seconde réponse est ignorée.
        reply.send(Some("autre".into()));
        assert_eq!(ask.await.unwrap().as_deref(), Some("s3cret"));
    }

    #[tokio::test]
    async fn annuler_rend_none() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let p = UiPrompter { tx };
        let req = Request {
            action: "a".into(),
            message: "m".into(),
            user: "alice".into(),
            cookie: "c".into(),
            attempt: 1,
            details: Vec::new(),
        };
        let ask = tokio::spawn(async move { p.prompt(&req, "Mot de passe :", false).await });
        let Some(Event::Prompt { reply, .. }) = rx.recv().await else {
            panic!("pas de demande");
        };
        drop(reply);
        assert_eq!(ask.await.unwrap(), None);
    }
}
