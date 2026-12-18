//! Délégation des cgroups d'une session, pour les groupes de HyprPerf là où
//! systemd ne tient pas l'arbre.
//!
//! elogind range chaque session dans `/sys/fs/cgroup/<session>`, à root. Le
//! noyau prévoit de la déléguer : le dossier et trois de ses fichiers passent
//! à l'utilisateur, qui gère alors ses sous-groupes. Les plafonds de la
//! session elle-même (`memory.max`…) restent à root.
//!
//! polkit accorde ce geste sans mot de passe : il n'a donc aucun argument.
//! L'utilisateur vient de pkexec, la session du noyau, et elogind doit dire
//! que l'une est à l'autre.

use hyprdesk_i18n::tr;
use std::path::Path;

const RACINE: &str = "/sys/fs/cgroup";
const SESSIONS: &str = "/run/systemd/sessions";
/// Ce que le noyau demande de donner (cgroup-v2.rst, « Delegation »).
const FICHIERS: [&str; 3] = ["cgroup.procs", "cgroup.threads", "cgroup.subtree_control"];
const CONTROLEURS: [&str; 4] = ["cpu", "memory", "pids", "io"];
/// Signature d'un système de fichiers cgroup v2 (`CGROUP2_SUPER_MAGIC`).
const CGROUP2: i64 = 0x6367_7270;

/// La session d'un `/proc/<pid>/cgroup` : premier élément du chemin v2, en
/// lettres et chiffres seulement (ni service, ni `..`).
fn session(proc_cgroup: &str) -> Option<&str> {
    let s = proc_cgroup
        .lines()
        .find_map(|l| l.strip_prefix("0::/"))?
        .split('/')
        .next()?;
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(s)
}

/// Propriétaire d'une session, d'après son fichier d'état.
fn proprietaire(etat: &str) -> Option<u32> {
    etat.lines()
        .find_map(|l| l.strip_prefix("UID="))?
        .trim()
        .parse()
        .ok()
}

fn cgroup2(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY : `c` est une chaîne C valide, `s` est rempli par l'appel et lu
    // seulement s'il réussit.
    unsafe {
        let mut s: libc::statfs = std::mem::zeroed();
        libc::statfs(c.as_ptr(), &mut s) == 0 && s.f_type as i64 == CGROUP2
    }
}

/// Donne le cgroup de la session de l'appelant à l'appelant.
pub fn delegate() -> Result<(), String> {
    let uid: u32 = std::env::var("PKEXEC_UID")
        .ok()
        .and_then(|u| u.parse().ok())
        .ok_or_else(|| tr("ce geste se demande par pkexec").to_string())?;
    let moi = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let pas_la = || tr("aucune session d'elogind ici").to_string();
    let session = session(&moi).ok_or_else(pas_la)?;
    let etat = std::fs::read_to_string(Path::new(SESSIONS).join(session)).map_err(|_| pas_la())?;
    if proprietaire(&etat) != Some(uid) {
        return Err(tr("cette session est à quelqu'un d'autre").into());
    }
    let racine = Path::new(RACINE);
    let dir = racine.join(session);
    if !cgroup2(&dir) {
        return Err(tr("cgroups v2 absents de /sys/fs/cgroup").into());
    }
    // OpenRC les ouvre déjà au démarrage ; un contrôleur refusé (pris par la
    // v1, par exemple) manquera aux groupes, sans plus.
    for c in CONTROLEURS {
        let _ = std::fs::write(racine.join("cgroup.subtree_control"), format!("+{c}"));
    }
    // Le dossier en dernier : à la personne, il dit que tout est donné.
    for p in FICHIERS.iter().map(|f| dir.join(f)).chain([dir.clone()]) {
        std::os::unix::fs::lchown(&p, Some(uid), None)
            .map_err(|e| format!("{} : {e}", p.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_et_proprietaire() {
        assert_eq!(session("0::/1\n"), Some("1"));
        assert_eq!(session("3:cpu:/x\n0::/c2/app.slice/a.scope\n"), Some("c2"));
        for refus in [
            "",
            "0::/\n",
            "0::/openrc.sshd\n",
            "0::/../etc\n",
            "0::/user.slice/user-1000.slice\n",
            "1:name=elogind:/1\n",
        ] {
            assert_eq!(session(refus), None, "{refus:?}");
        }
        assert_eq!(proprietaire("# x\nUID=1000\nUSER=essai\n"), Some(1000));
        assert_eq!(proprietaire("USER=UID=0\n"), None);
    }
}
