//! Lecture des sons et des vidéos dans l'aperçu (MLG-463), par le lecteur de
//! la crate commune du Coup d'œil (`hyprdesk-preview::media_player`) : un
//! processus à part, `hyprdesk-scout media-player`, qui ouvre libmpv à
//! l'exécution et renvoie ses images et son état sur un tube. Il vit tant que
//! sa demande est dans les abonnements de HyprFiles et il est tué quand elle
//! en sort (autre fichier, aperçu fermé).

use hyprdesk_preview::media_player as mp;
use iced::{widget::image::Handle, window};
use std::{
    hash::{Hash, Hasher},
    path::PathBuf,
};

/// Place laissée à l'image d'une vidéo, en pixels : la trame y tient, aux
/// proportions de la source.
pub const FRAME_BOX: (u32, u32) = (1280, 720);

/// Ce qu'on demande au lecteur. La fenêtre, l'onglet, le numéro et le
/// chemin l'identifient.
#[derive(Debug, Clone)]
pub struct Request {
    pub window: window::Id,
    pub tab: u64,
    pub number: u64,
    pub path: PathBuf,
}

impl Hash for Request {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.window.hash(h);
        self.tab.hash(h);
        self.number.hash(h);
        self.path.hash(h);
    }
}

/// Ce que le lecteur fait savoir.
#[derive(Debug, Clone)]
pub enum Event {
    /// Il tourne : ses commandes passent par là.
    Commands(tokio::sync::mpsc::UnboundedSender<mp::Commande>),
    Frame(Handle),
    State(mp::État),
    /// Il s'est arrêté ; la raison s'il n'a pas pu démarrer.
    Stopped(Option<String>),
}

/// La lecture en cours dans un onglet.
#[derive(Debug, Clone)]
pub struct Player {
    pub request: Request,
    pub commands: Option<tokio::sync::mpsc::UnboundedSender<mp::Commande>>,
    pub state: Option<mp::État>,
    pub frame: Option<Handle>,
    pub stopped: bool,
    pub failure: Option<String>,
}

impl Player {
    pub fn new(request: Request) -> Self {
        Self {
            request,
            commands: None,
            state: None,
            frame: None,
            stopped: false,
            failure: None,
        }
    }

    /// Envoie une commande au lecteur (perdue s'il ne tourne pas encore ou
    /// plus).
    pub fn send(&self, command: mp::Commande) {
        if let Some(tx) = &self.commands {
            let _ = tx.send(command);
        }
    }

    /// Prend ce que le lecteur dit.
    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Commands(tx) => self.commands = Some(tx),
            Event::Frame(handle) => self.frame = Some(handle),
            Event::State(state) => self.state = Some(state),
            Event::Stopped(reason) => {
                self.stopped = true;
                self.commands = None;
                self.failure = reason;
            }
        }
    }

    /// En train de jouer (ni en pause, ni au bout, ni arrêté).
    pub fn playing(&self) -> bool {
        !self.stopped
            && self
                .state
                .as_ref()
                .is_none_or(|s| !s.pause && !s.fin && !s.sans_libmpv)
    }

    /// Ce qui empêche la lecture, à dire sous l'aperçu.
    pub fn problem(&self) -> Option<Problem> {
        let state = self.state.as_ref();
        if state.is_some_and(|s| s.sans_libmpv) {
            Some(Problem::NoLibmpv)
        } else if let Some(error) = state.and_then(|s| s.erreur.clone()) {
            Some(Problem::Failed(error))
        } else {
            self.failure.clone().map(Problem::Failed)
        }
    }

    /// Position et durée lisibles : « 0:42 / 3:10 ».
    pub fn position(&self) -> Option<String> {
        let state = self.state.as_ref().filter(|s| s.prêt)?;
        let at = hyprdesk_preview::quicklook::temps_de_lecture(state.position);
        Some(match state.durée {
            Some(d) => format!(
                "{at} / {}",
                hyprdesk_preview::quicklook::temps_de_lecture(d)
            ),
            None => at,
        })
    }
}

/// Pourquoi rien ne se lit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// libmpv est introuvable : dit, avec le paquet à installer.
    NoLibmpv,
    Failed(String),
}

/// Événement d'une lecture, avec de quoi retrouver son onglet : fenêtre,
/// onglet et numéro de la demande.
#[derive(Debug, Clone)]
pub struct Update {
    pub window: iced::window::Id,
    pub tab: u64,
    pub request: u64,
    pub event: Event,
}

/// Le lecteur d'une demande (abonnement) : `media-player` du binaire en
/// cours lancé, ses trames et son état relayés, ses commandes transmises ;
/// tué (`kill_on_drop`) quand l'abonnement tombe.
pub fn stream(request: &Request) -> impl iced::futures::Stream<Item = Update> + use<> {
    let request = request.clone();
    iced::stream::channel(
        4,
        async move |mut tx: iced::futures::channel::mpsc::Sender<Update>| {
            use iced::futures::SinkExt;
            let (window, tab, number) = (request.window, request.tab, request.number);
            let event = move |e: Event| Update {
                window,
                tab,
                request: number,
                event: e,
            };
            let args = mp::arguments(&mp::Options {
                fichier: request.path.clone(),
                boîte: FRAME_BOX,
                volume: 100.0,
                muet: false,
                pause: false,
                veille: true,
            });
            // Le binaire en cours, même remplacé depuis (mise à jour).
            let mut command = tokio::process::Command::new("/proc/self/exe");
            command
                .args(&args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true);
            let mut child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    let _ = tx
                        .send(event(Event::Stopped(Some(error.to_string()))))
                        .await;
                    return;
                }
            };
            let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take())
            else {
                let _ = tx.send(event(Event::Stopped(None))).await;
                return;
            };
            let (ctx, mut crx) = tokio::sync::mpsc::unbounded_channel::<mp::Commande>();
            tokio::spawn(async move {
                use tokio::io::AsyncWriteExt;
                while let Some(c) = crx.recv().await {
                    if stdin.write_all(c.ligne().as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
            if tx.send(event(Event::Commands(ctx))).await.is_err() {
                return;
            }
            loop {
                let message = match mp::lire_message_async(&mut stdout).await {
                    Ok(mp::Message::Trame {
                        largeur,
                        hauteur,
                        rgba,
                    }) => Event::Frame(Handle::from_rgba(largeur, hauteur, rgba)),
                    Ok(mp::Message::État(state)) => Event::State(state),
                    Err(_) => {
                        let _ = child.wait().await;
                        let _ = tx.send(event(Event::Stopped(None))).await;
                        return;
                    }
                };
                if tx.send(event(message)).await.is_err() {
                    return;
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> Player {
        Player::new(Request {
            window: window::Id::unique(),
            tab: 1,
            number: 1,
            path: PathBuf::from("/film.mkv"),
        })
    }

    #[test]
    fn etat_de_la_lecture() {
        let mut p = player();
        // Pas encore d'état : la lecture est lancée.
        assert!(p.playing());
        assert_eq!(p.position(), None);
        p.apply(Event::State(mp::État {
            prêt: true,
            durée: Some(190.0),
            position: 42.0,
            ..Default::default()
        }));
        assert!(p.playing());
        assert_eq!(p.position().as_deref(), Some("0:42 / 3:10"));
        p.apply(Event::State(mp::État {
            prêt: true,
            pause: true,
            ..Default::default()
        }));
        assert!(!p.playing());
        assert_eq!(p.problem(), None);
    }

    #[test]
    fn sans_libmpv_ou_arrete() {
        let mut p = player();
        p.apply(Event::State(mp::État {
            sans_libmpv: true,
            ..Default::default()
        }));
        assert_eq!(p.problem(), Some(Problem::NoLibmpv));
        assert!(!p.playing());
        let mut p = player();
        p.apply(Event::Stopped(Some("introuvable".into())));
        assert!(!p.playing());
        assert_eq!(p.problem(), Some(Problem::Failed("introuvable".into())));
    }
}
