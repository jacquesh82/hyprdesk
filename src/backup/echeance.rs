//! Échéances des copies automatiques, tenues par le démon (MLG-626).
//!
//! Une copie part quand la période réglée est passée depuis la dernière ;
//! l'heure du dernier départ est gardée sur le disque, donc une copie manquée
//! (poste éteint, en veille, autre session) est rattrapée au démarrage. La
//! copie est un processus à part (`hyprdesk backup run --scheduled`), en
//! priorité basse : relancer le démon ne la coupe pas.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Options, Schedule, UNIT};

/// Laisse la session s'ouvrir avant une copie en retard.
const AU_DÉMARRAGE: Duration = Duration::from_secs(120);
/// Attente au plus entre deux relevés : l'horloge peut sauter (veille).
const RELEVÉ: Duration = Duration::from_secs(600);

/// Le prochain départ, d'après le dernier (horodatages Unix). Jamais dans le
/// passé ; un départ noté dans le futur (horloge reculée) ne retient rien.
pub fn échéance(schedule: Schedule, dernier: Option<i64>, now: i64) -> Option<i64> {
    let période = schedule.period()?;
    Some(match dernier {
        Some(d) if d <= now => (d + période).max(now),
        _ => now,
    })
}

fn fichier() -> PathBuf {
    crate::layout::state_dir().join("backup/dernier-depart")
}

/// Dernier départ, ou dernière réussite si elle est plus récente (une copie
/// à la demande repousse l'échéance).
fn dernier(o: &Options) -> Option<i64> {
    let noté = std::fs::read_to_string(fichier())
        .ok()
        .and_then(|s| départ_noté(&s, o.destination.trim()));
    noté.max(super::load_state(o).last_success)
}

/// Le départ noté, s'il visait cette destination : une nouvelle destination
/// reçoit sa première copie sans attendre.
fn départ_noté(texte: &str, destination: &str) -> Option<i64> {
    let (quand, où) = texte.trim_end().split_once(' ')?;
    (où == destination).then(|| quand.parse().ok())?
}

/// Le démon de cette session tourne-t-il ? C'est lui qui lance les copies.
fn démon_en_marche() -> bool {
    crate::single::holder_pid(&crate::single::lock_path())
        .is_some_and(|p| Path::new(&format!("/proc/{p}")).exists())
}

/// Le dépôt peut-il recevoir des copies automatiques ? Sans mot de passe,
/// elles échoueraient toutes : il faut d'abord le créer ou le relier.
pub fn prêt(o: &Options) -> bool {
    o.schedule != Schedule::Off
        && o.destination(&super::home())
            .is_some_and(|d| !super::live::keyring(&d.repository()).missing())
}

/// Prochaine copie automatique (`None` : aucune n'est prévue).
pub fn prochaine(o: &Options) -> Option<i64> {
    if !prêt(o) || !démon_en_marche() {
        return None;
    }
    échéance(o.schedule, dernier(o), super::now())
}

/// Lance la copie hors du démon : sa session à elle, priorité basse.
fn lancer(config: &Path) -> std::io::Result<tokio::process::Child> {
    let exe = std::env::current_exe()?;
    let exe = super::live::service_exe(&exe, &super::home(), |p| p.is_file());
    let mut c = tokio::process::Command::new(exe);
    c.arg("--config")
        .arg(config)
        .args(["backup", "run", "--scheduled"])
        .stdin(std::process::Stdio::null());
    // SAFETY : setsid, setpriority et ioprio_set sont de simples appels
    // système, permis entre fork et exec.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            // Classe « idle » (3), pour ce processus (IOPRIO_WHO_PROCESS).
            libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
            Ok(())
        });
    }
    c.spawn()
}

/// Un tour : lance la copie due. Rend l'attente avant le suivant.
async fn tour(config: &Path) -> Duration {
    let relevé = tokio::task::spawn_blocking(|| {
        let o = super::live()?;
        Some((prochaine(&o)?, o.destination.trim().to_string()))
    });
    let now = super::now();
    let Some((due, destination)) = relevé.await.ok().flatten() else {
        return RELEVÉ;
    };
    if due > now {
        return Duration::from_secs((due - now) as u64).min(RELEVÉ);
    }
    let f = fichier();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Noté avant de lancer : un échec attend la période suivante, comme une
    // copie faite, au lieu de recommencer en boucle.
    if let Err(e) = std::fs::write(&f, format!("{now} {destination}\n")) {
        tracing::warn!("sauvegarde : {} : {e}", f.display());
        return RELEVÉ;
    }
    match lancer(config) {
        Ok(mut copie) => {
            tokio::spawn(async move {
                let _ = copie.wait().await;
            });
        }
        Err(e) => tracing::warn!("sauvegarde : lancement de la copie : {e}"),
    }
    RELEVÉ
}

/// Boucle du démon (abonnement, relancé quand la destination ou la fréquence
/// change).
pub fn stream(
    clé: &(PathBuf, String, &'static str),
) -> impl iced::futures::Stream<Item = ()> + use<> {
    let config = clé.0.clone();
    iced::stream::channel(
        1,
        async move |_out: iced::futures::channel::mpsc::Sender<()>| {
            tokio::time::sleep(AU_DÉMARRAGE).await;
            loop {
                let attente = tour(&config).await;
                tokio::time::sleep(attente).await;
            }
        },
    )
}

/// Retire le minuteur systemd des versions d'avant : le démon prend la suite,
/// deux planifications feraient double emploi.
pub fn retirer_minuteur() {
    let dossier = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| super::home().join(".config"))
        .join("systemd/user");
    let unités = [".timer", ".service"].map(|s| dossier.join(format!("{UNIT}{s}")));
    if !unités.iter().any(|p| p.exists()) {
        return;
    }
    if let Some(s) = hyprdesk_hote::hote().service_utilisateur() {
        let _ = s.couper(&format!("{UNIT}.timer")).préparer().status();
    }
    for p in &unités {
        let _ = std::fs::remove_file(p);
    }
    tracing::info!("sauvegarde : {UNIT}.timer retiré, hyprdesk lance les copies");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn échéances() {
        let t = 1_800_000_000;
        assert_eq!(échéance(Schedule::Off, Some(t), t), None);
        // Jamais copié : tout de suite.
        assert_eq!(échéance(Schedule::Hourly, None, t), Some(t));
        assert_eq!(échéance(Schedule::Hourly, Some(t - 600), t), Some(t + 3000));
        assert_eq!(
            échéance(Schedule::Daily, Some(t - 600), t),
            Some(t + 85_800)
        );
        // Manquée, poste éteint : rattrapée, une seule fois.
        assert_eq!(échéance(Schedule::Daily, Some(t - 900_000), t), Some(t));
        assert_eq!(
            départ_noté("12 /mnt/mon disque\n", "/mnt/mon disque"),
            Some(12)
        );
        assert_eq!(départ_noté("12 /mnt/a\n", "/mnt/b"), None);
        // Horloge reculée depuis : pas d'attente sans fin.
        assert_eq!(échéance(Schedule::Hourly, Some(t + 900_000), t), Some(t));
    }
}
