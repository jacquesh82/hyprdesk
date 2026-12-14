//! Paquet intégré « Bureau à distance » (MLG-607) : permettre à une autre
//! machine du réseau local de prendre la main sur ce bureau, par l'un des
//! deux serveurs proposés :
//! - **wayvnc** (VNC, licence ISC) : `crate::wayvnc`, sans root, toujours
//!   chiffré (TLS ou RSA-AES), accord par mot de passe (celui du compte ou
//!   un mot de passe VNC), lecture seule possible, clients listés et
//!   coupés d'ici ;
//! - **RustDesk** (licence AGPL-3.0) : `crate::rustdesk`, par le portail
//!   RemoteDesktop de hyprdesk (carte d'accord, module de barre
//!   « Contrôle à distance »), réseau local seul, accord à l'écran, par mot
//!   de passe ou les deux ; gestes par `hyprdesk-helper` (pkexec).
//!
//! Un seul serveur à la fois : en allumer un éteint l'autre.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::widget::{Space, button, column, pick_list, radio, row, text, text_input};
use iced::{Alignment, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::rustdesk::{self as rd, Approve};
use crate::wayvnc::{self as vnc, Auth};

pub const INFO: PluginInfo = PluginInfo {
    id: "remote",
    label: "Bureau à distance",
    icon: "preferences-desktop-remote-desktop",
    summary: "Laisser une autre machine du réseau local prendre la main sur ce bureau (wayvnc ou RustDesk).",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Remote(m)))
}

/// Le serveur proposé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Serveur {
    /// wayvnc : VNC, licence ISC.
    #[default]
    Vnc,
    /// RustDesk, par le portail : licence AGPL-3.0.
    RustDesk,
}

/// Ce qu'une lecture rapporte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lecture {
    pub rd: rd::État,
    pub vnc: vnc::État,
    /// Adresse de la machine sur le réseau local.
    pub adresse: Option<String>,
    /// Écrans de Hyprland (pour l'écran partagé par VNC).
    pub écrans: Vec<String>,
}

/// L'écran partagé par VNC, dans la liste déroulante.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Écran(pub Option<String>);

impl std::fmt::Display for Écran {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(n) => f.write_str(n),
            None => f.write_str(crate::i18n::tr("Premier écran")),
        }
    }
}

#[derive(Default)]
pub struct State {
    pub loaded: bool,
    pub lu: Lecture,
    pub serveur: Serveur,
    /// Le serveur a été choisi à la main : une relecture ne le change pas.
    pub choisi: bool,
    /// Saisies des mots de passe (effacées une fois posées).
    pub mot_rd: String,
    pub mot_vnc: String,
    pub busy: bool,
    pub issue: Option<(bool, String)>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<Lecture>),
    Refresh,
    Serveur(Serveur),
    /// Autoriser (ou couper) la prise en main par le serveur choisi.
    Allumer(bool),
    RdAccord(Approve),
    RdMot(String),
    RdMotPoser,
    RdMotEffacer,
    VncAuth(Auth),
    VncLectureSeule(bool),
    /// Mode compatible : clients sans VeNCrypt ni RSA-AES.
    VncCompatible(bool),
    VncÉcran(Écran),
    VncMot(String),
    VncMotPoser,
    VncCouper(String),
    /// Ouvrir HyprStore sur ce paquet (il manque).
    Installer(&'static str),
    Done(Result<String, String>),
}

fn lire() -> Lecture {
    let écrans = crate::hypr::monitors()
        .map(|v| v.into_iter().map(|m| m.name).collect())
        .unwrap_or_default();
    Lecture {
        rd: rd::lire(),
        vnc: vnc::lire(),
        adresse: rd::adresse_locale(),
        écrans,
    }
}

pub fn load() -> Task<UiMsg> {
    Task::perform(
        async move { tokio::task::spawn_blocking(lire).await.ok() },
        |r| match r {
            Some(l) => wrap(Msg::Loaded(Box::new(l))),
            None => UiMsg::Noop,
        },
    )
}

/// Un geste hors du fil de l'interface ; `ok` : le compte rendu.
fn run(f: impl FnOnce() -> Result<(), String> + Send + 'static, ok: &'static str) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(f)
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r)
                .map(|()| crate::i18n::tr(ok).to_string())
        },
        |r| wrap(Msg::Done(r)),
    )
}

/// Le serveur à montrer d'après l'état : celui qui tourne, sinon wayvnc
/// s'il est installé (meilleure licence), sinon RustDesk s'il l'est.
pub fn serveur_de(l: &Lecture) -> Serveur {
    let rd_actif = l.rd.service == rd::Service::Actif;
    let rd_seul = !l.vnc.installé && l.rd.installé;
    if !l.vnc.autorisée() && (rd_actif || rd_seul) {
        Serveur::RustDesk
    } else {
        Serveur::Vnc
    }
}

impl App {
    pub(in crate::ui) fn remote_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(s) = self.panel.as_ref().map(|p| &p.remote).filter(|s| s.loaded) else {
            return crate::i18n::text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.dim)
                .into();
        };
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let warn = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(crate::ui::tone::warning())
                .width(Length::Fill)
        };
        let strong = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(15.0))
                .color(ink.fg)
        };
        let idle = !s.busy;
        let btn = |label: &str,
                   m: Option<UiMsg>,
                   style: fn(&iced::Theme, button::Status) -> button::Style| {
            self.focusable_when(
                button(
                    text(crate::i18n::tr(label).to_string())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0)),
                )
                .padding([4, 12])
                .style(style)
                .on_press_maybe(m.clone()),
                m.is_some(),
            )
        };
        let choix = |label: &str, v: Serveur| {
            self.focusable(
                radio(crate::i18n::tr(label), v, Some(s.serveur), |v| {
                    wrap(Msg::Serveur(v))
                })
                .font(self.font)
                .size(crate::ui::tokens::ts(16.0)),
            )
        };
        let l = &s.lu;
        let mut col = column![
            small(tr(
                "Une autre machine du réseau local voit l'écran et, si vous le permettez, tape et clique à votre place. Un seul serveur à la fois.",
            )),
            self.section("Serveur"),
            choix("wayvnc (VNC)", Serveur::Vnc),
            small(tr(
                "Licence ISC. Tout client VNC à jour (TigerVNC, RealVNC, Remmina). Toujours chiffré (TLS ou RSA-AES) ; l'accord est le mot de passe.",
            )),
            choix("RustDesk", Serveur::RustDesk),
            small(tr(
                "Licence AGPL-3.0. Client RustDesk sur l'autre machine. Passe par la carte « Contrôle à distance » de hyprdesk et se voit dans la barre, avec Arrêter.",
            )),
        ]
        .spacing(10);

        // L'interrupteur du serveur choisi.
        let (installé, autorisée, paquet) = match s.serveur {
            Serveur::Vnc => (l.vnc.installé, l.vnc.autorisée(), "wayvnc"),
            Serveur::RustDesk => (
                l.rd.installé,
                l.rd.service == rd::Service::Actif,
                "rustdesk",
            ),
        };
        col = col.push(self.section("Prise en main"));
        if !installé {
            let magasin = crate::companion::store_command(&[]).is_some();
            col = col.push(warn(if magasin {
                crate::tr!(
                    "{p} n'est pas installé : installez-le avec HyprStore, puis revenez ici.",
                    p = paquet
                )
            } else {
                crate::tr!(
                    "{p} n'est pas installé (paquet {p}) : installez-le, puis revenez ici.",
                    p = paquet
                )
            }));
            if magasin {
                col = col.push(
                    row![
                        btn(
                            "Installer avec HyprStore…",
                            idle.then(|| wrap(Msg::Installer(paquet))),
                            button::primary,
                        ),
                        btn(
                            "Actualiser",
                            idle.then(|| wrap(Msg::Refresh)),
                            button::secondary,
                        ),
                    ]
                    .spacing(10),
                );
            }
        }
        col = col.push(
            self.focusable_when(
                self.toggle(autorisée)
                    .label(tr("Autoriser la prise en main à distance"))
                    .on_toggle_maybe((installé && idle).then_some(|v| wrap(Msg::Allumer(v)))),
                installé && idle,
            ),
        );
        if autorisée {
            let port = match s.serveur {
                Serveur::Vnc => vnc::PORT,
                Serveur::RustDesk => rd::PORT,
            };
            let adresse = match s.serveur {
                Serveur::RustDesk => l.rd.à_taper(),
                Serveur::Vnc => l.adresse.as_ref().map(|a| format!("{a}:{port}")),
            };
            col = col.push(small(tr("Sur l'autre machine, se connecter à :")));
            col = col.push(strong(
                adresse.unwrap_or_else(|| tr("adresse inconnue (pas de réseau ?)")),
            ));
            if s.serveur == Serveur::Vnc
                && let Some(e) = &l.vnc.empreinte
            {
                col = col.push(small(crate::tr!(
                    "Empreinte du certificat (SHA-256), à comparer à celle que montre le client : {e}",
                    e = e.clone()
                )));
            }
            if let Some(f) = l.rd.pare_feu {
                col = col.push(warn(crate::tr!(
                    "Pare-feu actif ({f}) : ouvrez le port {p}/tcp au réseau local, sinon les connexions n'arrivent pas.",
                    f = f,
                    p = port
                )));
            }
        }

        // L'accord.
        col = col.push(self.section("Accord"));
        match s.serveur {
            Serveur::Vnc => {
                let r = &l.vnc.réglages;
                let auth = |label: &str, v: Auth| {
                    self.focusable(
                        radio(crate::i18n::tr(label), v, Some(r.auth), |v| {
                            wrap(Msg::VncAuth(v))
                        })
                        .font(self.font)
                        .size(crate::ui::tokens::ts(15.0)),
                    )
                };
                col = col.push(auth(
                    "Mot de passe de ma session (compte Linux)",
                    Auth::Compte,
                ));
                col = col.push(auth("Mot de passe VNC propre", Auth::MotDePasse));
                if r.auth == Auth::MotDePasse {
                    if l.vnc.mot_de_passe_manquant() {
                        col = col.push(warn(tr(
                            "Aucun mot de passe VNC : aucune connexion n'aboutit avant d'en poser un.",
                        )));
                    }
                    col = col.push(
                        row![
                            text_input(
                                &tr(if l.vnc.mot_de_passe {
                                    "nouveau mot de passe VNC"
                                } else {
                                    "mot de passe VNC (6 caractères au moins)"
                                }),
                                &s.mot_vnc
                            )
                            .secure(true)
                            .font(self.font)
                            .on_input(|v| wrap(Msg::VncMot(v)))
                            .on_submit(wrap(Msg::VncMotPoser))
                            .padding(8)
                            .width(Length::Fill),
                            btn(
                                "Enregistrer",
                                (idle && !s.mot_vnc.is_empty()).then(|| wrap(Msg::VncMotPoser)),
                                button::primary
                            ),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    );
                    col = col.push(small(tr(
                        "Gardé dans ~/.config/hyprdesk/wayvnc/config, lisible par vous seul : wayvnc n'a pas d'autre moyen.",
                    )));
                }
                col = col.push(
                    self.focusable_when(
                        self.toggle(r.compatible)
                            .label(tr("Compatibilité avec tous les clients VNC"))
                            .on_toggle_maybe(idle.then_some(|v| wrap(Msg::VncCompatible(v)))),
                        idle,
                    ),
                );
                col = col.push(small(tr(
                    "Pour les clients qui refusent le chiffrement de wayvnc (VNC Viewer, VLC…) : ajoute le mot de passe VNC classique et Apple DH. Le mot de passe reste protégé, mais l'image et les frappes passent en clair sur le réseau local.",
                )));
                if r.compatible {
                    col = col.push(warn(tr(match r.auth {
                        Auth::Compte => {
                            "Avec le mot de passe de session, seul Apple DH s'ajoute : choisissez « Mot de passe VNC propre » pour les autres clients (VNC Viewer, VLC…)."
                        }
                        Auth::MotDePasse => {
                            "Les clients en mot de passe VNC classique ne lisent que ses 8 premiers caractères."
                        }
                    })));
                }
                col = col.push(
                    self.focusable_when(
                        self.toggle(r.lecture_seule)
                            .label(tr(
                                "Lecture seule : l'autre machine voit, sans taper ni cliquer",
                            ))
                            .on_toggle_maybe(idle.then_some(|v| wrap(Msg::VncLectureSeule(v)))),
                        idle,
                    ),
                );
                let mut écrans = vec![Écran(None)];
                écrans.extend(l.écrans.iter().cloned().map(|n| Écran(Some(n))));
                col = col.push(
                    row![
                        text(tr("Écran partagé"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(ink.fg)
                            .width(Length::Fill),
                        self.choosable(
                            pick_list(écrans, Some(Écran(r.écran.clone())), |e| {
                                wrap(Msg::VncÉcran(e))
                            })
                            .font(self.font)
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
                col = col.push(small(tr(
                    "wayvnc ne passe pas par le portail : pas de carte d'accord à l'écran, le mot de passe fait l'accord. Changer un réglage coupe les clients connectés.",
                )));
                if l.vnc.autorisée() {
                    col = col.push(self.section("Connexions"));
                    if l.vnc.clients.is_empty() {
                        col = col.push(small(tr("Aucune machine connectée.")));
                    }
                    for c in &l.vnc.clients {
                        let qui = match (&c.adresse, &c.utilisateur) {
                            (Some(a), Some(u)) => format!("{a} ({u})"),
                            (Some(a), None) => a.clone(),
                            (None, Some(u)) => u.clone(),
                            (None, None) => c.id.clone(),
                        };
                        col = col.push(
                            row![
                                strong(qui).width(Length::Fill),
                                btn(
                                    "Déconnecter",
                                    idle.then(|| wrap(Msg::VncCouper(c.id.clone()))),
                                    button::secondary
                                ),
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        );
                    }
                    col = col.push(btn(
                        "Actualiser",
                        idle.then(|| wrap(Msg::Refresh)),
                        button::secondary,
                    ));
                }
            }
            Serveur::RustDesk => {
                let a = l.rd.accord();
                let accord = |label: &str, v: Approve| {
                    self.focusable(
                        radio(crate::i18n::tr(label), v, Some(a), |v| {
                            wrap(Msg::RdAccord(v))
                        })
                        .font(self.font)
                        .size(crate::ui::tokens::ts(15.0)),
                    )
                };
                col = col.push(accord(
                    "Accepter chaque connexion à l'écran, sans mot de passe",
                    Approve::Click,
                ));
                col = col.push(accord(
                    "Mot de passe, puis accord à l'écran",
                    Approve::PasswordClick,
                ));
                col = col.push(accord(
                    "Mot de passe seul (accès sans surveillance)",
                    Approve::Password,
                ));
                if a.needs_password() {
                    if l.rd.mot_de_passe_manquant() {
                        col = col.push(warn(tr(
                            "Aucun mot de passe permanent : aucune connexion n'aboutit avant d'en poser un.",
                        )));
                    }
                    col = col.push(
                        row![
                            text_input(
                                &tr(if l.rd.mot_de_passe {
                                    "nouveau mot de passe permanent"
                                } else {
                                    "mot de passe permanent (6 caractères au moins)"
                                }),
                                &s.mot_rd
                            )
                            .secure(true)
                            .font(self.font)
                            .on_input(|v| wrap(Msg::RdMot(v)))
                            .on_submit(wrap(Msg::RdMotPoser))
                            .padding(8)
                            .width(Length::Fill),
                            btn(
                                "Enregistrer",
                                (idle && !s.mot_rd.is_empty()).then(|| wrap(Msg::RdMotPoser)),
                                button::primary
                            ),
                            btn(
                                "Effacer",
                                (idle && l.rd.mot_de_passe).then(|| wrap(Msg::RdMotEffacer)),
                                button::secondary
                            ),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    );
                }
                col = col.push(small(tr(
                    "Chaque session passe aussi par la carte « Contrôle à distance » de hyprdesk : rien ne passe sans « Autoriser » ; « Se souvenir de ce choix » permet ensuite l'accès sans surveillance. Le module de barre du même nom montre la session, avec Arrêter.",
                )));
                if l.rd.service == rd::Service::Actif && !l.rd.réseau_local_seul() {
                    col = col.push(warn(tr(
                        "Le serveur d'ID public de RustDesk est utilisé : la machine est joignable hors du réseau local. Coupez puis rallumez la prise en main pour revenir au réseau local seul.",
                    )));
                }
                col = col.push(small(tr(
                    "Chaque changement demande le mot de passe d'un administrateur (RustDesk se règle en root).",
                )));
            }
        }
        if let Some((ok, m)) = &s.issue {
            col = col.push(if *ok {
                small(m.clone())
            } else {
                warn(m.clone())
            });
        }
        col = col.push(Space::new().height(4));
        col.into()
    }

    pub(in crate::ui) fn remote_update(&mut self, m: Msg) -> Task<UiMsg> {
        let Some(s) = self.panel.as_mut().map(|p| &mut p.remote) else {
            return Task::none();
        };
        let vnc_actif = s.lu.vnc.autorisée();
        let mut réglages = s.lu.vnc.réglages.clone();
        match m {
            Msg::Loaded(l) => {
                s.loaded = true;
                s.busy = false;
                if !s.choisi {
                    s.serveur = serveur_de(&l);
                }
                s.lu = *l;
                Task::none()
            }
            Msg::Refresh => load(),
            Msg::Installer(paquet) => {
                let Some(cmd) = crate::companion::store_command(&["--search", paquet]) else {
                    return Task::none();
                };
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::hypr::exec(&cmd).map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                    },
                    |r| match r {
                        Ok(()) => UiMsg::Noop,
                        Err(e) => wrap(Msg::Done(Err(e))),
                    },
                )
            }
            Msg::Serveur(v) => {
                s.serveur = v;
                s.choisi = true;
                s.issue = None;
                Task::none()
            }
            Msg::Allumer(on) => {
                s.busy = true;
                s.issue = None;
                let rd_actif = s.lu.rd.service == rd::Service::Actif;
                let accord = s.lu.rd.accord();
                match (s.serveur, on) {
                    (Serveur::Vnc, true) => run(
                        move || {
                            if rd_actif {
                                rd::éteindre()?;
                            }
                            vnc::allumer(&réglages)
                        },
                        "Prise en main par VNC autorisée.",
                    ),
                    (Serveur::Vnc, false) => run(vnc::éteindre, "Prise en main par VNC coupée."),
                    (Serveur::RustDesk, true) => run(
                        move || {
                            if vnc_actif {
                                vnc::éteindre()?;
                            }
                            rd::allumer(accord)
                        },
                        "Prise en main par RustDesk autorisée, sur le réseau local seul.",
                    ),
                    (Serveur::RustDesk, false) => {
                        run(rd::éteindre, "Prise en main par RustDesk coupée.")
                    }
                }
            }
            Msg::RdAccord(a) => {
                s.busy = true;
                run(move || rd::régler_accord(a), "Accord de RustDesk changé.")
            }
            Msg::RdMot(v) => {
                s.mot_rd = v;
                Task::none()
            }
            Msg::RdMotPoser | Msg::RdMotEffacer => {
                let effacer = matches!(m, Msg::RdMotEffacer);
                let mot = zeroize::Zeroizing::new(if effacer {
                    String::new()
                } else {
                    std::mem::take(&mut s.mot_rd)
                });
                if let Err(e) = hyprdesk_helper::remote::check_password(&mot) {
                    s.issue = Some((false, e));
                    return Task::none();
                }
                s.busy = true;
                run(
                    move || rd::poser_mot_de_passe(mot),
                    if effacer {
                        "Mot de passe permanent effacé."
                    } else {
                        "Mot de passe permanent enregistré."
                    },
                )
            }
            Msg::VncAuth(a) => {
                réglages.auth = a;
                s.busy = true;
                run(
                    move || vnc::appliquer(&réglages, None, vnc_actif),
                    "Accord de VNC changé.",
                )
            }
            Msg::VncLectureSeule(v) => {
                réglages.lecture_seule = v;
                s.busy = true;
                run(
                    move || vnc::appliquer(&réglages, None, vnc_actif),
                    if v {
                        "VNC en lecture seule."
                    } else {
                        "VNC : clavier et souris permis."
                    },
                )
            }
            Msg::VncCompatible(v) => {
                réglages.compatible = v;
                // Le mot de passe VNC classique se vérifie contre un mot de
                // passe gardé par wayvnc : celui de la session (PAM) ne
                // sert pas. La compatibilité passe donc l'accord au mot de
                // passe VNC propre, à poser s'il manque.
                let bascule = v && réglages.auth == Auth::Compte;
                if bascule {
                    réglages.auth = Auth::MotDePasse;
                }
                s.busy = true;
                run(
                    move || vnc::appliquer(&réglages, None, vnc_actif),
                    match (v, bascule || !s.lu.vnc.mot_de_passe) {
                        (true, true) => {
                            "VNC : tous les clients acceptés. Posez un mot de passe VNC ci-dessous."
                        }
                        (true, false) => "VNC : tous les clients acceptés.",
                        (false, _) => "VNC : chiffrement exigé.",
                    },
                )
            }
            Msg::VncÉcran(Écran(e)) => {
                réglages.écran = e;
                s.busy = true;
                run(
                    move || vnc::appliquer(&réglages, None, vnc_actif),
                    "Écran partagé changé.",
                )
            }
            Msg::VncMot(v) => {
                s.mot_vnc = v;
                Task::none()
            }
            Msg::VncMotPoser => {
                let mot = zeroize::Zeroizing::new(std::mem::take(&mut s.mot_vnc));
                if let Err(e) = vnc::mot_valable(&mot) {
                    s.issue = Some((false, e));
                    return Task::none();
                }
                s.busy = true;
                run(
                    move || vnc::appliquer(&réglages, Some(&mot), vnc_actif),
                    "Mot de passe VNC enregistré.",
                )
            }
            Msg::VncCouper(id) => {
                s.busy = true;
                run(move || vnc::déconnecter(&id), "Machine déconnectée.")
            }
            Msg::Done(r) => {
                s.issue = Some(match r {
                    Ok(m) => (true, m),
                    Err(e) => (false, e),
                });
                load()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serveur_montre() {
        let mut l = Lecture::default();
        // Rien d'installé : wayvnc, la meilleure licence.
        assert_eq!(serveur_de(&l), Serveur::Vnc);
        l.rd.installé = true;
        assert_eq!(serveur_de(&l), Serveur::RustDesk);
        l.vnc.installé = true;
        assert_eq!(serveur_de(&l), Serveur::Vnc);
        l.rd.service = rd::Service::Actif;
        assert_eq!(serveur_de(&l), Serveur::RustDesk);
        l.vnc.service = vnc::Service::Actif;
        assert_eq!(serveur_de(&l), Serveur::Vnc);
    }
}
