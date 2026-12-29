//! HyprFiles tient le dialogue Ouvrir / Enregistrer (MLG-597).
//!
//! Quand HyprFiles est installé, le socle `hyprdesk-portal` ne dessine plus
//! sa carte : chaque demande `FileChooser` part à `hyprfiles choose`
//! (contrat dans [`hyprdesk_files::chooser`]). La fenêtre de choix est une
//! fenêtre HyprFiles entière (favoris, volumes, onglets, vues, aperçu,
//! recherche, étiquettes, raccourcis) avec la barre du dialogue en bas.
//!
//! - HyprFiles dit « ouverte » dans les [`OUVERTURE`] : la demande est à
//!   lui ; sinon (absent, trop lent, en erreur) la carte du socle la prend,
//!   comme avant.
//! - `Request.Close`, ou le départ de l'application : l'entrée standard de
//!   `hyprfiles choose` est fermée, HyprFiles ferme la fenêtre.
//! - `HYPRDESK_FILECHOOSER=carte` garde la carte du socle.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use hyprdesk_files::chooser::{self as contrat, Ask, Reply};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

use crate::filechooser::bus::{Answer, Event, Responder};
use crate::filechooser::{Method, Request, Rule, file_uri};

/// Délai laissé à HyprFiles pour ouvrir sa fenêtre (le service passe la
/// main à gtk après `SHOWN_TIMEOUT`, 3 s : la carte doit pouvoir suivre).
pub const OUVERTURE: Duration = Duration::from_millis(2200);

/// Classe des fenêtres de choix de HyprFiles.
pub const CLASSE: &str = "io.github.jacquesh82.HyprFiles.Chooser";

/// Les demandes confiées à HyprFiles : de quoi y renoncer.
static RENONCER: Mutex<Option<HashMap<u64, oneshot::Sender<()>>>> = Mutex::new(None);

/// Le programme HyprFiles, si le dialogue lui revient.
pub fn programme() -> Option<PathBuf> {
    if std::env::var("HYPRDESK_FILECHOOSER").is_ok_and(|v| v.trim() == "carte") {
        return None;
    }
    contrat::program()
}

/// Un `Close` pour une demande tenue par HyprFiles : vrai s'il l'était.
pub fn fermer(id: u64) -> bool {
    let tx = RENONCER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|m| m.remove(&id));
    match tx {
        Some(tx) => {
            let _ = tx.send(());
            true
        }
        None => false,
    }
}

/// Confie la demande à HyprFiles ; `repli` reçoit l'événement d'origine
/// s'il ne la prend pas.
pub fn confier(
    programme: PathBuf,
    id: u64,
    req: Box<Request>,
    reply: Responder,
    repli: impl FnOnce(Event) + Send + 'static,
) {
    let (tx, rx) = oneshot::channel();
    RENONCER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(id, tx);
    tokio::spawn(async move {
        let pris = servir(&programme, &req, &reply, rx).await;
        RENONCER
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .map(|m| m.remove(&id));
        if !pris {
            tracing::info!("dialogue de fichiers : HyprFiles absent ou muet, carte du socle");
            repli(Event::Ask { id, req, reply });
        }
    });
}

/// Mène une demande avec HyprFiles ; faux s'il ne l'a pas prise.
async fn servir(
    programme: &std::path::Path,
    req: &Request,
    reply: &Responder,
    renonce: oneshot::Receiver<()>,
) -> bool {
    poser_règle();
    // L'arrière-plan flouté ou assombri, posé avant le dialogue pour être
    // dessous ; retiré quand le dialogue part (réglage dialog_backdrop).
    let _voile = tokio::task::spawn_blocking(|| {
        crate::voile::ouvrir(crate::voile::courant(&crate::portal_fichiers::config()))
    })
    .await
    .ok()
    .flatten();
    let child = tokio::process::Command::new(programme)
        .arg(contrat::COMMAND)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => {
            tracing::warn!("dialogue de fichiers : {} : {e}", programme.display());
            return false;
        }
    };
    let (Some(mut entrée), Some(sortie)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.start_kill();
        return false;
    };
    let ligne = format!("{}\n", demande(req).line());
    if entrée.write_all(ligne.as_bytes()).await.is_err() || entrée.flush().await.is_err() {
        let _ = child.start_kill();
        return false;
    }
    let mut lignes = BufReader::new(sortie).lines();
    let ouverte = tokio::time::timeout(OUVERTURE, lignes.next_line()).await;
    if !matches!(&ouverte, Ok(Ok(Some(l))) if Reply::parse(l) == Some(Reply::Shown)) {
        // Trop lent ou en erreur : la fenêtre ne doit pas s'ouvrir après
        // la carte. Fermer l'entrée y renonce, même si elle arrive.
        drop(entrée);
        if tokio::time::timeout(Duration::from_millis(300), child.wait())
            .await
            .is_err()
        {
            let _ = child.start_kill();
        }
        return false;
    }
    reply.shown();
    // Au-dessus de la fenêtre de l'application, le clavier donné (Hyprland).
    let qui = crate::portal_fenetre::Demandeur {
        parent: crate::portal_fenetre::Parent::parse(&req.parent_window),
        app_id: req.app_id.clone(),
        pid: None,
    };
    let titre = Some(req.title.trim().to_string()).filter(|t| !t.is_empty());
    std::thread::spawn(move || {
        crate::portal_fenetre::centrer_classe(CLASSE, titre.as_deref(), &qui);
    });
    tokio::select! {
        ligne = lignes.next_line() => {
            let réponse = match ligne {
                Ok(Some(l)) => Reply::parse(&l),
                _ => None,
            };
            reply.send(réponse_portail(req, réponse));
        }
        _ = renonce => {
            // L'application renonce : HyprFiles ferme la fenêtre.
        }
    }
    drop(entrée);
    // HyprFiles lancé pour l'occasion continue s'il a d'autres fenêtres :
    // tokio recueille le processus quand il finit.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    true
}

/// La demande du portail dans la forme du contrat.
pub fn demande(req: &Request) -> Ask {
    Ask {
        method: match req.method {
            Method::Open => contrat::Method::Open,
            Method::Save => contrat::Method::Save,
            Method::SaveMany => contrat::Method::SaveMany,
        },
        app_id: req.app_id.clone(),
        title: req.title.clone(),
        accept_label: req.accept_label.clone(),
        multiple: req.multiple,
        directory: req.directory,
        filters: req
            .filters
            .iter()
            .map(|f| contrat::Filter {
                name: f.name.clone(),
                globs: f
                    .rules
                    .iter()
                    .filter_map(|r| match r {
                        Rule::Glob(g) => Some(g.clone()),
                        Rule::Mime(_) => None,
                    })
                    .collect(),
                mimes: f
                    .rules
                    .iter()
                    .filter_map(|r| match r {
                        Rule::Mime(m) => Some(m.clone()),
                        Rule::Glob(_) => None,
                    })
                    .collect(),
            })
            .collect(),
        current_filter: req.current_filter,
        choices: req
            .choices
            .iter()
            .map(|c| contrat::Choice {
                id: c.id.clone(),
                label: c.label.clone(),
                options: c.options.clone(),
                value: c.value.clone(),
            })
            .collect(),
        current_name: req.current_name.clone(),
        current_folder: req.current_folder.as_deref().map(file_uri),
        current_file: req.current_file.as_deref().map(file_uri),
        files: req.files.clone(),
        parent_window: req.parent_window.clone(),
        modal: req.modal,
    }
}

/// La réponse de HyprFiles dans la forme du service ; rien de lisible :
/// abandon.
pub fn réponse_portail(req: &Request, réponse: Option<Reply>) -> Answer {
    let Some(Reply::Chosen {
        uris,
        choices,
        filter,
    }) = réponse
    else {
        return Answer::Cancelled;
    };
    let paths: Vec<PathBuf> = uris
        .iter()
        .filter_map(|u| hyprdesk_files::uri::to_path(u))
        .collect();
    if paths.is_empty() {
        return Answer::Cancelled;
    }
    let mut valeurs = req.choices.clone();
    for c in &mut valeurs {
        if let Some((_, v)) = choices.iter().find(|(id, _)| *id == c.id) {
            c.value = v.clone();
        }
    }
    Answer::Chosen {
        paths,
        choices: valeurs,
        filter: filter.and_then(|i| req.filters.get(i).cloned()),
    }
}

/// Les fenêtres de choix flottent, centrées, comme les dialogues du
/// portail. Hors Hyprland, rien.
fn poser_règle() {
    let classe = CLASSE.replace('.', "\\\\.");
    let épinglé = crate::portal_fenetre::demandeur_épinglé();
    let lua = format!(
        "if __hyprfiles_chooser then pcall(function() __hyprfiles_chooser:set_enabled(false) end) end\n\
         __hyprfiles_chooser = hl.window_rule({{ name = \"hyprfiles-chooser\", \
         match = {{ class = \"^({classe})$\" }}, float = true, pin = {épinglé}, center = true }})\n"
    );
    if let Err(e) = hyprpanel_core::ipc::eval(&lua) {
        tracing::debug!("règle des fenêtres de choix non posée : {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filechooser::{Choice, Filter};

    fn req() -> Request {
        Request {
            method: Method::Save,
            app_id: "org.exemple.App".into(),
            parent_window: String::new(),
            title: "Exporter".into(),
            accept_label: None,
            modal: true,
            multiple: false,
            directory: false,
            filters: vec![
                Filter {
                    name: "PNG".into(),
                    rules: vec![Rule::Glob("*.png".into()), Rule::Mime("image/png".into())],
                },
                Filter {
                    name: "Tout".into(),
                    rules: vec![],
                },
            ],
            current_filter: Some(1),
            choices: vec![Choice {
                id: "q".into(),
                label: "Qualité".into(),
                options: vec![("h".into(), "Haute".into()), ("b".into(), "Basse".into())],
                value: "h".into(),
            }],
            current_name: Some("a.png".into()),
            current_folder: Some(PathBuf::from("/tmp/dossier é")),
            current_file: None,
            files: vec![],
            caller: None,
        }
    }

    #[test]
    fn la_demande_passe_au_contrat() {
        let ask = demande(&req());
        assert_eq!(ask.method, contrat::Method::Save);
        assert_eq!(ask.filters[0].globs, vec!["*.png"]);
        assert_eq!(ask.filters[0].mimes, vec!["image/png"]);
        assert_eq!(ask.current_filter, Some(1));
        assert_eq!(
            ask.start_folder(std::path::Path::new("/")),
            std::path::PathBuf::from("/")
        );
        assert_eq!(
            ask.current_folder
                .as_deref()
                .and_then(hyprdesk_files::uri::to_path),
            Some(PathBuf::from("/tmp/dossier é"))
        );
    }

    #[test]
    fn la_reponse_revient_au_service() {
        let r = req();
        let choisi = Reply::Chosen {
            uris: vec!["file:///tmp/a%20b.png".into()],
            choices: vec![("q".into(), "b".into())],
            filter: Some(0),
        };
        match réponse_portail(&r, Some(choisi)) {
            Answer::Chosen {
                paths,
                choices,
                filter,
            } => {
                assert_eq!(paths, vec![PathBuf::from("/tmp/a b.png")]);
                assert_eq!(choices[0].value, "b");
                assert_eq!(filter.map(|f| f.name), Some("PNG".into()));
            }
            Answer::Cancelled => panic!("choix perdu"),
        }
        assert_eq!(
            réponse_portail(&r, Some(Reply::Cancelled)),
            Answer::Cancelled
        );
        assert_eq!(réponse_portail(&r, None), Answer::Cancelled);
    }
}
