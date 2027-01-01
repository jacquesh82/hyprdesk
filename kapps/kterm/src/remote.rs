//! Commande à distance (MLG-455) : `hyprterm @ …` agit sur le HyprTerm qui
//! tourne, par son socket privé. Refusée au départ ; les préférences la
//! permettent, avec un mot de passe ou sans.

use crate::app::{App, Message};
use crate::config::{self, Remote};
use crate::ipc::{self, Answering};
use crate::request::Request;
use crate::secrets::{self, Secret};
use crate::shortcuts::ACTIONS;
use crate::term::{Term, TermId};
use hyprdesk_i18n::tr;
use iced::widget::pane_grid::Axis;
use iced::{Task, window};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::ExitCode;

pub const USAGE: &str = "\
Usage : hyprterm @ commande [options]

  ls                           fenêtres, onglets et panneaux, en JSON
  new-tab, new-window, split   ouvre un terminal ; rend son numéro
      --profile NOM  --cwd DIR  --right  --down  [-- programme…]
  focus                        amène un terminal devant
  send-text [--enter] TEXTE    tape ce texte (- : lu sur l'entrée)
  get-text [--lines N]         texte de l'écran et des N lignes au-dessus
  close [--force]              ferme un terminal
  action NOM                   une action des raccourcis (zoom, next_tab…)
  config-reload                relit les réglages

Toutes prennent --pane N ; sans lui, le terminal d'où part la commande, sinon
celui qui a le clavier. Avec un mot de passe : HYPRTERM_PASSWORD, ou
--password-file FICHIER avant la commande.";

/// Côté ligne de commande.
pub fn client(mut args: Vec<String>) -> ExitCode {
    let fail = |e: String, code: u8| {
        eprintln!("hyprterm : {e}");
        ExitCode::from(code)
    };
    let mut password = std::env::var("HYPRTERM_PASSWORD").unwrap_or_default();
    if args.first().is_some_and(|a| a == "--password-file") && args.len() >= 2 {
        match std::fs::read_to_string(&args[1]) {
            Ok(s) => password = s.trim_end_matches(['\r', '\n']).to_owned(),
            Err(e) => return fail(format!("{} : {e}", args[1]), 2),
        }
        args.drain(..2);
    }
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", hyprdesk_i18n::tr_lines(USAGE));
        return ExitCode::SUCCESS;
    }
    if args[0] == "send-text" && args.last().is_some_and(|a| a == "-") {
        use std::io::Read;
        let mut text = String::new();
        if let Err(e) = std::io::stdin().take(512 * 1024).read_to_string(&mut text) {
            return fail(e.to_string(), 2);
        }
        *args.last_mut().expect("texte") = text;
    }
    // Le terminal d'où part la commande.
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    if !args[..end].iter().any(|a| a == "--pane")
        && args[0] != "ls"
        && let Ok(id) = std::env::var("HYPRTERM_PANE")
    {
        args.splice(1..1, ["--default-pane".to_owned(), id]);
    }
    match ipc::remote(args, password) {
        Ok(a) => match (a.ok, a.error) {
            (_, Some(e)) => fail(e, 1),
            (Some(Value::Null) | None, None) => ExitCode::SUCCESS,
            (Some(Value::String(s)), None) => {
                use std::io::Write;
                let mut out = std::io::stdout();
                let nl = if s.ends_with('\n') { "" } else { "\n" };
                let _ = write!(out, "{s}{nl}");
                ExitCode::SUCCESS
            }
            (Some(v), None) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                ExitCode::SUCCESS
            }
        },
        Err(e) => fail(e.to_string(), 1),
    }
}

/// Options d'une commande.
#[derive(Debug, Default, PartialEq)]
struct Options {
    pane: Option<TermId>,
    /// Terminal d'où part la commande ; ignoré s'il n'existe plus.
    from: Option<TermId>,
    profile: Option<String>,
    cwd: Option<PathBuf>,
    axis: Option<Axis>,
    lines: usize,
    enter: bool,
    force: bool,
    command: Vec<String>,
    rest: Vec<String>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| hyprdesk_i18n::tr!("{o} attend une valeur", o = a))
        };
        let number = |s: String| {
            s.parse::<u64>()
                .map_err(|_| hyprdesk_i18n::tr!("nombre attendu : {s}", s = s))
        };
        match a.as_str() {
            "--pane" => o.pane = Some(number(value()?)?),
            "--default-pane" => o.from = value()?.parse().ok(),
            "--profile" => o.profile = Some(value()?),
            "--cwd" => {
                let d = PathBuf::from(value()?);
                if !d.is_dir() || !d.is_absolute() {
                    return Err(hyprdesk_i18n::tr!(
                        "dossier introuvable, ou chemin relatif : {d}",
                        d = d.display()
                    ));
                }
                o.cwd = Some(d);
            }
            "--right" => o.axis = Some(Axis::Vertical),
            "--down" => o.axis = Some(Axis::Horizontal),
            "--lines" => o.lines = number(value()?)?.min(1_000_000) as usize,
            "--enter" => o.enter = true,
            "--force" => o.force = true,
            "--" => {
                o.command = it.by_ref().cloned().collect();
            }
            s if s.starts_with("--") => {
                return Err(hyprdesk_i18n::tr!("option inconnue : {o}", o = s));
            }
            _ => o.rest.push(a.clone()),
        }
    }
    Ok(o)
}

/// Comparaison à durée constante pour des longueurs égales.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |acc, (x, y)| acc | (x ^ y))
            == 0
}

type Outcome = (Result<Value, String>, Task<Message>);

impl App {
    /// Une commande arrive : permise, refusée, ou son mot de passe à
    /// comparer à celui du trousseau.
    pub fn remote_asked(
        &mut self,
        args: Vec<String>,
        password: Secret,
        reply: Answering,
    ) -> Task<Message> {
        match self.config.remote_control {
            Remote::Off => {
                reply.send(Err(tr(
                    "commande à distance refusée : Préférences › Comportement la permet",
                )
                .into()));
                Task::none()
            }
            Remote::On => self.remote_checked(args, reply, Ok(true)),
            Remote::Password => Task::perform(
                async move {
                    Ok(secrets::read(secrets::REMOTE.into())
                        .await?
                        .is_some_and(|s| {
                            !s.expose().is_empty() && same(s.expose(), password.expose())
                        }))
                },
                move |r| Message::RemoteChecked(args.clone(), reply.clone(), r),
            ),
        }
    }

    pub fn remote_checked(
        &mut self,
        args: Vec<String>,
        reply: Answering,
        allowed: Result<bool, String>,
    ) -> Task<Message> {
        let (r, task) = match allowed {
            Ok(true) => self.remote(&args),
            Ok(false) => (Err(tr("mot de passe refusé").into()), Task::none()),
            Err(e) => (Err(e), Task::none()),
        };
        reply.send(r);
        task
    }

    fn remote(&mut self, args: &[String]) -> Outcome {
        let none = Task::none;
        let Some((command, rest)) = args.split_first() else {
            return (Err(tr("commande attendue").into()), none());
        };
        let o = match options(rest) {
            Ok(o) => o,
            Err(e) => return (Err(e), none()),
        };
        if let Some(p) = o
            .profile
            .as_ref()
            .filter(|p| !self.config.profiles.contains_key(*p))
        {
            return (
                Err(hyprdesk_i18n::tr!("profil inconnu : {p}", p = p)),
                none(),
            );
        }
        match command.as_str() {
            "ls" => return (Ok(self.listing()), none()),
            "config-reload" => {
                self.reload();
                return (Ok(Value::Null), none());
            }
            _ => {}
        }
        let place = match o.pane {
            Some(id) => match self.locate(id) {
                Some((w, ..)) => Some((id, w)),
                None => {
                    return (
                        Err(hyprdesk_i18n::tr!("aucun terminal {n}", n = id)),
                        none(),
                    );
                }
            },
            None => o
                .from
                .and_then(|id| self.locate(id).map(|(w, ..)| (id, w)))
                .or_else(|| {
                    let w = self.last.filter(|w| self.windows.contains_key(w))?;
                    Some((self.focused_term(w)?, w))
                }),
        };
        let mut request = Request::default();
        request.args.command = o.command.iter().map(Into::into).collect();
        request.args.profile = o.profile.clone();
        request.args.working_directory = o.cwd.clone();
        let before: Vec<TermId> = self.terms.keys().copied().collect();
        if command == "new-window" || (place.is_none() && command == "new-tab") {
            let task = self.open(&request);
            return (Ok(self.opened(&before)), task);
        }
        let Some((id, w)) = place else {
            return (Err(tr("aucun terminal ouvert").into()), none());
        };
        match command.as_str() {
            "new-tab" => {
                let task = self.add_tab(w, &request);
                (Ok(self.opened(&before)), task)
            }
            "split" => {
                self.select_term(id);
                let task = self.split(w, o.axis, &request);
                (Ok(self.opened(&before)), task)
            }
            "focus" => (Ok(Value::Null), self.show_term(id)),
            "send-text" => {
                let mut text = o.rest.join(" ");
                if o.enter {
                    text.push('\r');
                }
                let Some(t) = self.terms.get_mut(&id).filter(|t| !t.exited) else {
                    return (Err(tr("le programme est terminé").into()), none());
                };
                t.input(text.as_bytes());
                (Ok(Value::Null), none())
            }
            "get-text" => {
                let text = self
                    .terms
                    .get(&id)
                    .map(|t| hyprterm_view::search::text(&t.screen, t.screen.lines() + o.lines))
                    .unwrap_or_default();
                (Ok(json!(text)), none())
            }
            "close" => {
                let running = self.terms.get(&id).and_then(Term::running);
                if let Some(p) = running.filter(|_| !o.force) {
                    return (
                        Err(hyprdesk_i18n::tr!(
                            "{p} tourne encore : --force pour l'arrêter",
                            p = p
                        )),
                        none(),
                    );
                }
                (Ok(Value::Null), self.close_term(id))
            }
            "action" => {
                let name = o.rest.first().map(String::as_str).unwrap_or_default();
                match ACTIONS.iter().find(|(_, n, _)| *n == name) {
                    Some((a, ..)) => {
                        self.select_term(id);
                        (Ok(Value::Null), self.act(w, *a))
                    }
                    None => {
                        let l: Vec<&str> = ACTIONS.iter().map(|(_, n, _)| *n).collect();
                        (
                            Err(hyprdesk_i18n::tr!(
                                "action inconnue ; au choix : {l}",
                                l = l.join(", ")
                            )),
                            none(),
                        )
                    }
                }
            }
            other => (
                Err(hyprdesk_i18n::tr!("commande inconnue : {c}", c = other)),
                none(),
            ),
        }
    }

    /// Numéro du terminal qui vient d'être ouvert.
    fn opened(&self, before: &[TermId]) -> Value {
        json!(self.terms.keys().find(|id| !before.contains(id)))
    }

    fn listing(&self) -> Value {
        let window = |w: &window::Id| {
            let win = &self.windows[w];
            let tabs: Vec<Value> = win
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let panes: Vec<Value> = t
                        .panes
                        .iter()
                        .filter_map(|(p, id)| {
                            let term = self.terms.get(id)?;
                            Some(json!({
                                "pane": id,
                                "title": term.label(),
                                "cwd": term.cwd(),
                                "profile": config::profile_label(&term.profile),
                                "running": term.running(),
                                "columns": term.screen.columns(),
                                "lines": term.screen.lines(),
                                "focused": *p == t.focus,
                                "ended": term.exited,
                            }))
                        })
                        .collect();
                    json!({ "active": i == win.active, "panes": panes })
                })
                .collect();
            json!({ "focused": win.focused, "tabs": tabs })
        };
        json!(self.windows.keys().map(window).collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(l: &[&str]) -> Result<Options, String> {
        options(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn options_des_commandes() {
        let v = o(&[
            "--pane", "3", "--right", "--cwd", "/", "--", "htop", "--pane", "9",
        ])
        .unwrap();
        assert_eq!((v.pane, v.axis), (Some(3), Some(Axis::Vertical)));
        assert_eq!(v.command, ["htop", "--pane", "9"]);
        assert_eq!(o(&["--enter", "ls", "-l"]).unwrap().rest, ["ls", "-l"]);
        for bad in [
            &["--pane"][..],
            &["--pane", "x"],
            &["--cwd", "relatif"],
            &["--nimporte"],
        ] {
            assert!(o(bad).is_err(), "{bad:?}");
        }
        // Le terminal d'où part la commande peut avoir disparu.
        assert_eq!(o(&["--default-pane", "zz"]).unwrap().from, None);
    }

    #[test]
    fn mots_de_passe_compares() {
        assert!(same("clé", "clé"));
        assert!(!same("clé", "cla"));
        assert!(!same("clé", "clés"));
    }
}
