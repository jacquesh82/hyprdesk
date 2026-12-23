//! Tableau de bord de la sauvegarde : où sont les données (chaque dépôt
//! connu, actif ou non), dans quel état, et ce qui manque pour qu'elles
//! soient à l'abri. Lecture seule ; la page Réglages → Sauvegarde le montre.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use super::live::Keyring;
use super::{Availability, Destination, Options, PHASE_CHECK, Record, State, Summary, profiles};
use crate::config::General;
use crate::i18n::tr;
use crate::volumes::Espace;

/// Au-delà, une dernière copie faite à la demande n'est plus dite à jour.
const ANCIENNE: i64 = 7 * 86_400;

/// Un dépôt connu : profil actif, profil gardé, ou trouvé sur un disque.
#[derive(Debug, Clone, PartialEq)]
pub struct Depot {
    pub repo: String,
    pub dest: Destination,
    pub active: bool,
    pub availability: Availability,
    pub keyring: Keyring,
    pub state: State,
    pub summary: Summary,
    /// Un dépôt restic est bien là (`None` : on ne peut pas le savoir,
    /// disque absent ou serveur).
    pub exists: Option<bool>,
    /// Copies présentes dans le dépôt, s'il est lisible d'ici.
    pub copies: Option<usize>,
    /// Espace du disque qui le porte.
    pub space: Option<Espace>,
}

/// Ce qui empêche de lire les copies d'un dépôt maintenant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    /// Disque débranché.
    Absent,
    /// Branché, mais aucun dépôt à cet endroit.
    NoRepository,
    /// Mot de passe absent du trousseau.
    NoPassword,
    /// Trousseau verrouillé ou injoignable.
    Keyring,
}

impl Depot {
    /// Nom court : le disque, le dossier ou le serveur.
    pub fn name(&self) -> String {
        name(&self.dest)
    }

    pub fn obstacle(&self) -> Option<Obstacle> {
        if self.availability == Availability::DiskAbsent {
            return Some(Obstacle::Absent);
        }
        if self.exists == Some(false) {
            return Some(Obstacle::NoRepository);
        }
        match self.keyring {
            Keyring::Present => None,
            Keyring::Missing => Some(Obstacle::NoPassword),
            _ => Some(Obstacle::Keyring),
        }
    }
}

/// Nom court d'une destination : « T7 Shield » plutôt que son chemin.
pub fn name(d: &Destination) -> String {
    match d {
        Destination::Sftp(s) => {
            let rest = s.trim_start_matches("sftp:").trim_start_matches("//");
            rest.split([':', '/']).next().unwrap_or(rest).to_string()
        }
        Destination::Disk(p) => {
            let parts: Vec<String> = p
                .components()
                .filter(|c| matches!(c, Component::Normal(_)))
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            // `/run/media/<utilisateur>/<disque>` ; ailleurs `/mnt/<disque>`.
            let at = if p.starts_with("/run/media") { 3 } else { 1 };
            parts
                .get(at)
                .or(parts.last())
                .cloned()
                .unwrap_or_else(|| p.display().to_string())
        }
        Destination::Folder(p) => p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string()),
    }
}

/// Copies d'un dépôt local : un fichier chacune, sans rien déchiffrer.
fn count_copies(path: &Path) -> Option<usize> {
    Some(std::fs::read_dir(path.join("snapshots")).ok()?.count())
}

/// Tous les dépôts connus, le profil actif d'abord. `found` : ceux trouvés
/// sur les disques branchés. `keyring` interroge le trousseau.
pub fn depots(
    g: &General,
    mounts: &str,
    found: impl IntoIterator<Item = String>,
    keyring: impl Fn(&str) -> Keyring,
) -> Vec<Depot> {
    let home = super::home();
    let active = super::options(g).destination(&home).map(|d| d.repository());
    let mut all: BTreeMap<String, Destination> = BTreeMap::new();
    for value in profiles::saved_repositories(&g.plugin_options)
        .map(str::to_owned)
        .chain(found)
        .chain(active.clone())
    {
        if let Some(d) = Destination::parse(&value, &home) {
            all.insert(d.repository(), d);
        }
    }
    let mut out: Vec<Depot> = all
        .into_iter()
        .map(|(repo, dest)| {
            let is_active = active.as_deref() == Some(repo.as_str());
            let o = if is_active {
                super::options(g)
            } else {
                profiles::options_for(g, &repo, &home)
            };
            let state = super::load_state(&o);
            let availability = dest.availability(mounts);
            let local = match &dest {
                Destination::Disk(p) | Destination::Folder(p)
                    if availability == Availability::Ready =>
                {
                    Some(p.clone())
                }
                _ => None,
            };
            let exists = local.as_deref().map(profiles::is_repository);
            Depot {
                summary: summary_of(&state, &repo, is_active, &o),
                keyring: keyring(&repo),
                copies: local
                    .as_deref()
                    .filter(|_| exists == Some(true))
                    .and_then(count_copies),
                space: local
                    .as_deref()
                    .and_then(nearest)
                    .and_then(|p| crate::volumes::espace(&p)),
                active: is_active,
                repo,
                dest,
                availability,
                state,
                exists,
            }
        })
        .collect();
    out.sort_by_key(|d| (!d.active, std::cmp::Reverse(d.state.last_success)));
    out
}

/// Résumé d'un dépôt. Rien d'automatique ne vise un profil inactif : sa
/// dernière copie n'est jamais « en retard ».
pub fn summary_of(state: &State, repo: &str, active: bool, o: &Options) -> Summary {
    let schedule = if active {
        o.schedule
    } else {
        super::Schedule::Off
    };
    super::summarize_for(state, Some(repo), schedule, super::now(), super::copy_alive)
}

/// Le dossier, ou son premier parent qui existe (dépôt pas encore créé).
pub fn nearest(p: &Path) -> Option<PathBuf> {
    p.ancestors().find(|a| a.exists()).map(Path::to_path_buf)
}

/// Dépôt où restaurer par défaut : l'actif s'il est lisible, sinon le
/// premier lisible, sinon l'actif (la page dit alors ce qui manque).
pub fn restore_default(depots: &[Depot]) -> Option<&Depot> {
    depots
        .iter()
        .find(|d| d.obstacle().is_none() && d.copies != Some(0))
        .or(depots.first())
}

/// Gravité de l'état d'ensemble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Good,
    Busy,
    Attention,
    Danger,
}

/// L'état d'ensemble, en une phrase et son détail.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

/// Mes données sont-elles à l'abri ? Compte tous les dépôts : un profil
/// actif tout neuf ne fait pas oublier les copies d'un autre disque.
pub fn verdict(depots: &[Depot], now: i64) -> Verdict {
    let v = |level, title: String, detail: String| Verdict {
        level,
        title,
        detail,
    };
    let latest = depots
        .iter()
        .filter_map(|d| Some((d.state.last_success?, d)))
        .max_by_key(|(t, _)| *t);
    let known = |t: i64, d: &Depot| {
        crate::tr!(
            "Dernière copie connue : {t}, sur « {d} ».",
            t = super::ago_text(now - t),
            d = d.name()
        )
    };
    let Some(active) = depots.iter().find(|d| d.active) else {
        return match latest {
            Some((t, d)) => v(
                Level::Attention,
                tr("Plus rien n'est sauvegardé : aucun profil actif").into(),
                known(t, d),
            ),
            None => v(
                Level::Danger,
                tr("Vos données ne sont pas sauvegardées").into(),
                tr("Choisissez un disque externe, un dossier ou un serveur pour commencer.").into(),
            ),
        };
    };
    let none_here = || match latest {
        Some((t, d)) => v(
            Level::Attention,
            crate::tr!("Aucune copie encore sur « {d} »", d = active.name()),
            known(t, d),
        ),
        None => v(
            Level::Danger,
            tr("Vos données ne sont pas encore sauvegardées").into(),
            crate::tr!(
                "La destination « {d} » est choisie, mais n'a reçu aucune copie.",
                d = active.name()
            ),
        ),
    };
    match &active.summary {
        Summary::Running { .. } => v(
            Level::Busy,
            super::summary_text(&active.summary, now),
            crate::tr!("Vers « {d} ».", d = active.name()),
        ),
        Summary::UpToDate { last } => {
            let old = now - last > ANCIENNE;
            v(
                if old { Level::Attention } else { Level::Good },
                if old {
                    tr("La dernière copie commence à dater")
                } else {
                    tr("Vos données sont sauvegardées")
                }
                .into(),
                known(*last, active),
            )
        }
        Summary::Late { last } => v(
            Level::Attention,
            tr("La sauvegarde a pris du retard").into(),
            known(*last, active),
        ),
        Summary::Waiting { last: Some(last) } => v(
            Level::Attention,
            crate::tr!("Le disque « {d} » est débranché", d = active.name()),
            known(*last, active),
        ),
        Summary::Failed { at, message } => v(
            Level::Danger,
            crate::tr!(
                "La dernière sauvegarde a échoué {t}",
                t = super::ago_text(now - at)
            ),
            message.clone(),
        ),
        Summary::Interrupted { at } => v(
            Level::Attention,
            crate::tr!(
                "Dernière copie interrompue {t}",
                t = super::ago_text(now - at)
            ),
            latest.map_or_else(String::new, |(t, d)| known(t, d)),
        ),
        Summary::Never | Summary::Waiting { last: None } | Summary::Unconfigured => none_here(),
    }
}

/// Ce qu'il reste à faire pour que les copies partent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    InstallRestic,
    InstallSecretTool,
    ChooseDestination,
    /// Brancher ce disque.
    PlugDisk(String),
    /// Créer le dépôt de cette destination.
    CreateRepository(String),
    /// Donner le mot de passe de ce dépôt.
    LinkRepository(String),
    /// Trousseau verrouillé ou injoignable.
    UnlockKeyring,
    ChooseFolders,
    ChooseSchedule,
}

impl Step {
    pub fn text(&self) -> String {
        match self {
            Step::InstallRestic => tr("Installer restic : c'est lui qui fait les copies.").into(),
            Step::InstallSecretTool => {
                tr("Installer libsecret : le mot de passe du dépôt va au trousseau.").into()
            }
            Step::ChooseDestination => tr("Choisir où vont les copies.").into(),
            Step::PlugDisk(d) => crate::tr!("Brancher le disque « {d} ».", d = d),
            Step::CreateRepository(d) => crate::tr!("Créer le dépôt sur « {d} ».", d = d),
            Step::LinkRepository(d) => {
                crate::tr!("Donner le mot de passe du dépôt « {d} ».", d = d)
            }
            Step::UnlockKeyring => tr("Déverrouiller le trousseau.").into(),
            Step::ChooseFolders => {
                tr("Choisir les dossiers à sauvegarder : ce profil n'en a aucun.").into()
            }
            Step::ChooseSchedule => {
                tr("Rendre les copies automatiques : elles ne partent qu'à la demande.").into()
            }
        }
    }
}

/// Étapes manquantes, dans l'ordre où les faire.
pub fn steps(
    active: Option<&Depot>,
    restic: bool,
    secret_tool: bool,
    has_sources: bool,
    automatic: bool,
) -> Vec<Step> {
    let mut out = Vec::new();
    if !restic {
        out.push(Step::InstallRestic);
    }
    if !secret_tool {
        out.push(Step::InstallSecretTool);
    }
    let Some(d) = active else {
        out.push(Step::ChooseDestination);
        return out;
    };
    if d.availability == Availability::DiskAbsent {
        out.push(Step::PlugDisk(d.name()));
    }
    if secret_tool {
        match (&d.keyring, d.exists) {
            (_, Some(false)) => out.push(Step::CreateRepository(d.name())),
            (Keyring::Present, _) => {}
            (Keyring::Missing | Keyring::Unreadable(_), _) => {
                out.push(Step::LinkRepository(d.name()));
            }
            _ => out.push(Step::UnlockKeyring),
        }
    }
    if !has_sources {
        out.push(Step::ChooseFolders);
    }
    if !automatic {
        out.push(Step::ChooseSchedule);
    }
    out
}

/// Historique de tous les dépôts, du plus récent au plus ancien.
pub fn history(depots: &[Depot]) -> Vec<(&Depot, &Record)> {
    let mut v: Vec<_> = depots
        .iter()
        .flat_map(|d| d.state.history.iter().map(move |r| (d, r)))
        .collect();
    v.sort_by_key(|(_, r)| std::cmp::Reverse(r.started));
    v
}

/// Dernière vérification d'un dépôt (`restic check`).
pub fn last_check(state: &State) -> Option<&Record> {
    state.history.iter().rev().find(|r| r.kind == PHASE_CHECK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{Failure, PHASE_BACKUP, RESULT_OK};

    const NOW: i64 = 1_797_600_000;

    fn depot(path: &str, active: bool, last: Option<i64>) -> Depot {
        let dest = Destination::parse(path, Path::new("/home/u")).unwrap();
        let state = State {
            last_success: last,
            ..Default::default()
        };
        Depot {
            repo: dest.repository(),
            active,
            availability: Availability::Ready,
            keyring: Keyring::Present,
            summary: last.map_or(Summary::Never, |last| Summary::UpToDate { last }),
            state,
            exists: Some(true),
            copies: Some(3),
            space: None,
            dest,
        }
    }

    #[test]
    fn noms_courts() {
        let n = |s: &str| name(&Destination::parse(s, Path::new("/home/u")).unwrap());
        assert_eq!(n("/run/media/u/T7 Shield/hyprdesk-sauvegarde"), "T7 Shield");
        assert_eq!(n("/mnt/nas/copies"), "nas");
        assert_eq!(n("/srv/copies"), "copies");
        assert_eq!(n("sftp:u@hote:/copies"), "u@hote");
        assert_eq!(n("sftp://u@hote/copies"), "u@hote");
    }

    /// Un profil actif tout neuf n'efface pas les copies d'un autre disque.
    #[test]
    fn verdict_compte_tous_les_depots() {
        let neuf = depot("/run/media/u/EXTERN/x", true, None);
        let ancien = depot("/run/media/u/T7/x", false, Some(NOW - 13 * 86_400));
        let v = verdict(&[neuf.clone(), ancien.clone()], NOW);
        assert_eq!(v.level, Level::Attention);
        assert!(v.title.contains("EXTERN"), "{}", v.title);
        assert!(v.detail.contains("T7"), "{}", v.detail);
        assert_eq!(verdict(&[neuf], NOW).level, Level::Danger);
        assert_eq!(verdict(&[ancien], NOW).level, Level::Attention);
        assert_eq!(verdict(&[], NOW).level, Level::Danger);
    }

    #[test]
    fn verdict_du_profil_actif() {
        let mut d = depot("/srv/x", true, Some(NOW - 60));
        assert_eq!(verdict(&[d.clone()], NOW).level, Level::Good);
        d.summary = Summary::UpToDate {
            last: NOW - ANCIENNE - 1,
        };
        assert_eq!(verdict(&[d.clone()], NOW).level, Level::Attention);
        d.summary = Summary::Running { percent: 0.5 };
        assert_eq!(verdict(&[d.clone()], NOW).level, Level::Busy);
        d.summary = Summary::Failed {
            at: NOW - 60,
            message: "disque plein".into(),
        };
        let v = verdict(&[d], NOW);
        assert_eq!(
            (v.level, v.detail.as_str()),
            (Level::Danger, "disque plein")
        );
    }

    #[test]
    fn etapes_dans_l_ordre() {
        assert_eq!(
            steps(None, false, true, false, false),
            [Step::InstallRestic, Step::ChooseDestination]
        );
        let mut d = depot("/run/media/u/T7/x", true, None);
        assert!(steps(Some(&d), true, true, true, true).is_empty());
        d.availability = Availability::DiskAbsent;
        d.exists = None;
        d.keyring = Keyring::Missing;
        assert_eq!(
            steps(Some(&d), true, true, false, false),
            [
                Step::PlugDisk("T7".into()),
                Step::LinkRepository("T7".into()),
                Step::ChooseFolders,
                Step::ChooseSchedule
            ]
        );
        d.availability = Availability::Ready;
        d.exists = Some(false);
        assert_eq!(
            steps(Some(&d), true, true, true, true),
            [Step::CreateRepository("T7".into())]
        );
        d.exists = Some(true);
        d.keyring = Keyring::Locked;
        assert_eq!(
            steps(Some(&d), true, true, true, true),
            [Step::UnlockKeyring]
        );
    }

    #[test]
    fn restauration_par_defaut_et_obstacles() {
        let mut a = depot("/run/media/u/EXTERN/x", true, None);
        let b = depot("/run/media/u/T7/x", false, Some(1));
        a.availability = Availability::DiskAbsent;
        assert_eq!(a.obstacle(), Some(Obstacle::Absent));
        let l = [a.clone(), b.clone()];
        assert_eq!(restore_default(&l).unwrap().repo, b.repo);
        assert_eq!(restore_default(&l[..1]).unwrap().repo, a.repo);
        assert!(restore_default(&[]).is_none());
        a.availability = Availability::Ready;
        a.exists = Some(false);
        assert_eq!(a.obstacle(), Some(Obstacle::NoRepository));
        a.exists = Some(true);
        a.keyring = Keyring::Missing;
        assert_eq!(a.obstacle(), Some(Obstacle::NoPassword));
        a.keyring = Keyring::Locked;
        assert_eq!(a.obstacle(), Some(Obstacle::Keyring));
        assert_eq!(b.obstacle(), None);
    }

    #[test]
    fn historique_fusionne() {
        let rec = |started, kind: &str| Record {
            started,
            kind: kind.into(),
            result: RESULT_OK.into(),
            ..Default::default()
        };
        let mut a = depot("/srv/a", true, None);
        let mut b = depot("/srv/b", false, None);
        a.state.history = vec![rec(10, PHASE_CHECK), rec(30, PHASE_BACKUP)];
        b.state.history = vec![rec(20, PHASE_BACKUP)];
        let l = [a, b];
        let at: Vec<i64> = history(&l).iter().map(|(_, r)| r.started).collect();
        assert_eq!(at, [30, 20, 10]);
        assert_eq!(last_check(&l[0].state).unwrap().started, 10);
        assert!(last_check(&l[1].state).is_none());
    }

    /// Profil inactif : une copie ancienne n'est pas « en retard ».
    #[test]
    fn profil_inactif_jamais_en_retard() {
        let st = State {
            last_success: Some(1_000),
            last_failure: Some(Failure {
                at: 500,
                ..Default::default()
            }),
            ..Default::default()
        };
        let o = Options::default();
        assert!(matches!(
            summary_of(&st, "/srv/a", false, &o),
            Summary::UpToDate { last: 1_000 }
        ));
        assert!(matches!(
            summary_of(&st, "/srv/a", true, &o),
            Summary::Late { last: 1_000 }
        ));
    }

    #[test]
    fn depots_reunis() {
        let mut g = General::default();
        let home = crate::backup::home();
        let base = std::env::temp_dir().join(format!("hyprdesk-tableau-{}", rand::random::<u64>()));
        let trouve = base.join("trouve");
        for n in ["data", "keys", "snapshots"] {
            std::fs::create_dir_all(trouve.join(n)).unwrap();
        }
        std::fs::write(trouve.join("config"), "").unwrap();
        std::fs::write(trouve.join("snapshots/un"), "").unwrap();
        profiles::switch_destination(&mut g.plugin_options, "/media/a/x".into(), &home);
        profiles::switch_destination(&mut g.plugin_options, "/media/b/x".into(), &home);
        let l = depots(&g, "", [trouve.to_string_lossy().into_owned()], |_| {
            Keyring::Missing
        });
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(l.len(), 3);
        assert!(l[0].active && l[0].repo == "/media/b/x");
        assert_eq!(l[0].exists, None, "disque absent : inconnu");
        let t = l.iter().find(|d| d.exists == Some(true)).unwrap();
        assert_eq!(t.copies, Some(1));
        assert!(t.space.is_some());
    }

    /// Un vrai dépôt restic : copies d'un autre outil listées, un fichier et
    /// la copie entière restaurés dans un dossier, avec l'avancement.
    /// À lancer avec un `secret-tool` factice (qui écrit « essai ») en tête
    /// du PATH : `cargo test restauration_reelle -- --ignored`.
    #[test]
    #[ignore = "demande restic et un secret-tool factice"]
    fn restauration_reelle() {
        use crate::backup::{Progress, all_snapshots, restore_to, snapshots};
        let base = std::env::temp_dir().join(format!("hyprdesk-reel-{}", rand::random::<u64>()));
        let (repo, data, out) = (base.join("depot"), base.join("data"), base.join("retour"));
        std::fs::create_dir_all(data.join("sous")).unwrap();
        std::fs::write(data.join("sous/a [1].txt"), "bonjour").unwrap();
        std::fs::write(data.join("gros"), vec![7u8; 3_000_000]).unwrap();
        let restic = |args: &[&str]| {
            let ok = std::process::Command::new("restic")
                .args(args)
                .env("RESTIC_REPOSITORY", &repo)
                .env("RESTIC_PASSWORD", "essai")
                .output()
                .unwrap();
            assert!(ok.status.success(), "{ok:?}");
        };
        restic(&["init"]);
        restic(&["backup", data.to_str().unwrap()]);
        let o = Options {
            destination: repo.to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert!(snapshots(&o).unwrap().is_empty(), "sans étiquette hyprdesk");
        let all = all_snapshots(&o).unwrap();
        assert_eq!(all.len(), 1);
        let p = Progress::default();
        let file = data.join("sous/a [1].txt");
        let one = restore_to(&o, &all[0], &file, Some(&out), &p).unwrap();
        assert_eq!(one.parent(), Some(out.as_path()));
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "bonjour");
        let whole = restore_to(&o, &all[0], &data, Some(&out), &p).unwrap();
        assert_eq!(
            std::fs::metadata(whole.join("gros")).unwrap().len(),
            3_000_000
        );
        // Une seconde fois : rien n'est remplacé.
        let again = restore_to(&o, &all[0], &data, Some(&out), &p).unwrap();
        assert_ne!(whole, again);
        // Rien de passage ne reste.
        assert!(
            std::fs::read_dir(&out)
                .unwrap()
                .flatten()
                .all(|e| { !e.file_name().to_string_lossy().starts_with(".hyprdesk-") })
        );
        // Une copie plus grosse que la place libre est refusée d'avance.
        let mut huge = all[0].clone();
        huge.bytes = u64::MAX;
        assert!(restore_to(&o, &huge, &data, Some(&out), &p).is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
