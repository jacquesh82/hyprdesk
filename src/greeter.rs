//! Écran de connexion pour greetd (MLG-23) : protocole IPC de greetd et
//! liste des sessions. greetd lance le greeter avec `$GREETD_SOCK` ; chaque
//! message est un objet JSON précédé de sa longueur (u32, ordre natif).
//!
//! Conversation : `create_session { username }`, puis tant que greetd pose
//! des questions (`auth_message` : visible, secret, info, error), une
//! réponse `post_auth_message_response` ; une fois `success`,
//! `start_session { cmd, env }` ; à la moindre erreur, `cancel_session`.
//!
//! `hyprdesk greeter --tty` mène cette conversation au terminal (essai, ou
//! greeter de secours). L'écran graphique (reprise de `src/lock/`) s'appuie
//! sur la même fonction `login`.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    CreateSession { username: String },
    PostAuthMessageResponse { response: Option<String> },
    StartSession { cmd: Vec<String>, env: Vec<String> },
    CancelSession,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthKind {
    Visible,
    Secret,
    Info,
    Error,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Success,
    Error {
        error_type: String,
        description: String,
    },
    AuthMessage {
        auth_message_type: AuthKind,
        auth_message: String,
    },
}

/// Envoie un message à greetd. Le tampon sérialisé (qui porte le mot de
/// passe d'une réponse) est effacé ensuite, que l'envoi réussisse ou non.
pub fn write_msg<T: serde::Serialize>(s: &mut impl Write, msg: &T) -> std::io::Result<()> {
    let body = zeroize::Zeroizing::new(serde_json::to_vec(msg).map_err(std::io::Error::other)?);
    s.write_all(&(body.len() as u32).to_ne_bytes())?;
    s.write_all(&body)?;
    s.flush()
}

pub fn read_msg<T: serde::de::DeserializeOwned>(s: &mut impl Read) -> std::io::Result<T> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len)?;
    let len = u32::from_ne_bytes(len) as usize;
    if len > 1 << 20 {
        return Err(std::io::Error::other("message greetd trop long"));
    }
    let mut body = vec![0u8; len];
    s.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(std::io::Error::other)
}

/// Session proposée (fichier .desktop de wayland-sessions ou xsessions).
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: String,
    pub name: String,
    /// Commande, codes de champ retirés.
    pub exec: String,
    pub wayland: bool,
    /// Bureaux déclarés (`DesktopNames`) : posés en XDG_CURRENT_DESKTOP à
    /// l'ouverture (MLG-381), Hyprland ne posant la variable que s'ils manquent.
    pub desktop_names: Vec<String>,
}

fn session_dirs() -> Vec<(PathBuf, bool)> {
    let mut chemins: Vec<String> = Vec::new();
    // L'ordre de la recherche XDG : XDG_DATA_HOME, puis XDG_DATA_DIRS. Le
    // greeter tourne sous le compte « greeter » : les sessions du bureau
    // (« hyprdesk », « Hyprland ») vivent dans /usr/share (MLG-381) ;
    // XDG_DATA_HOME reste lu, pour un greeter lancé en utilisateur.
    chemins.push(
        std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| {
            format!("{}/.local/share", std::env::var("HOME").unwrap_or_default())
        }),
    );
    chemins.push(
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into()),
    );
    let mut v = Vec::new();
    for d in chemins
        .iter()
        .flat_map(|c| c.split(':'))
        .filter(|d| !d.is_empty())
    {
        v.push((Path::new(d).join("wayland-sessions"), true));
        v.push((Path::new(d).join("xsessions"), false));
    }
    v
}

/// Sessions d'un dossier (masquées, sans Exec et au programme absent écartées).
pub fn sessions_in(dir: &Path, wayland: bool) -> Vec<Session> {
    sessions_si(dir, wayland, present)
}

fn sessions_si(dir: &Path, wayland: bool, present: impl Fn(&str) -> bool) -> Vec<Session> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let lang = std::env::var("LANG").unwrap_or_default();
    let mut v: Vec<Session> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
        .filter_map(|p| {
            let src = std::fs::read_to_string(&p).ok()?;
            let e = crate::launch::parse_desktop_entry(&src, &lang)?;
            // Une session dont le compositeur n'est pas là (`TryExec`) se
            // fermerait aussitôt : « hyprdesk » sans Hyprland (QUO-18).
            if e.hidden || e.try_exec.as_deref().is_some_and(|t| !present(t)) {
                return None;
            }
            Some(Session {
                id: p.file_stem()?.to_string_lossy().into_owned(),
                name: if e.name.is_empty() {
                    p.file_stem()?.to_string_lossy().into_owned()
                } else {
                    e.name.clone()
                },
                exec: crate::launch::strip_field_codes(&e.exec),
                wayland,
                desktop_names: e.desktop_names,
            })
        })
        .collect();
    v.sort_by_key(|s| s.name.to_lowercase());
    v
}

/// Le programme de `TryExec` : dans le PATH de greetd, ou dans les dossiers du
/// système, que ce PATH n'a pas toujours.
fn present(programme: &str) -> bool {
    crate::launch::executable(programme) || crate::greeter_setup::has_program(programme)
}

/// Toutes les sessions, sans doublon d'identifiant ; hyprdesk et Hyprland en tête.
pub fn sessions() -> Vec<Session> {
    let mut v: Vec<Session> = Vec::new();
    for (d, w) in session_dirs() {
        for s in sessions_in(&d, w) {
            if !v.iter().any(|x| x.id == s.id) {
                v.push(s);
            }
        }
    }
    v.sort_by_key(|s| rang_de_session(&s.id));
    v
}

/// Rang de tri des sessions : les sessions du bureau en tête, dans cet
/// ordre — « hyprdesk », « kinesis_desktop », « Hyprland » (MLG-381).
fn rang_de_session(id: &str) -> u8 {
    match id.to_lowercase().as_str() {
        "hyprdesk" => 0,
        "kinesis_desktop" | "kinesis-hyprdesk" => 1,
        "hyprland" => 2,
        _ => 3,
    }
}

/// Shell de connexion d'un utilisateur (/etc/passwd), `/bin/sh` à défaut.
pub fn login_shell(user: &str) -> String {
    shell_in(
        &std::fs::read_to_string("/etc/passwd").unwrap_or_default(),
        user,
    )
}

fn shell_in(passwd: &str, user: &str) -> String {
    passwd
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.first() == Some(&user))
        .and_then(|f| f.get(6).map(|s| s.trim().to_string()))
        .filter(|s| s.starts_with('/') && !s.ends_with("nologin") && !s.ends_with("false"))
        .unwrap_or_else(|| "/bin/sh".into())
}

/// Commande de la session : par le shell de connexion de l'utilisateur
/// (`-l`), qui lit son profil (~/.bash_profile, ~/.profile : PATH,
/// variables), comme GDM.
///
/// Une seule ligne de shell, déjà citée : greetd ne lance pas `cmd` comme
/// une liste d'arguments, il en recolle les éléments par des espaces dans
/// `/bin/sh -c "… ; exec <cmd>"`. Envoyer `["bash", "-l", "-c", "exec X"]`
/// y devenait `bash -l -c exec X` : bash lançait `exec` seul et la session
/// se fermait aussitôt (retour en boucle à l'écran de connexion).
pub fn session_cmd(shell: &str, exec: &str) -> Vec<String> {
    vec![format!(
        "{} -l -c {}",
        crate::launch::sh_quote(shell),
        crate::launch::sh_quote(&format!("exec {exec}"))
    )]
}

/// `exec`, avec un bus de session si la machine n'en ouvre pas à la connexion
/// (OpenRC sans service d'utilisateur) : sans lui, ni portails ni
/// notifications. Un bus déjà là est gardé.
pub fn avec_bus(exec: &str) -> String {
    format!(
        "sh -c {}",
        crate::launch::sh_quote(&format!(
            "[ -n \"$DBUS_SESSION_BUS_ADDRESS\" ] || [ -S \"$XDG_RUNTIME_DIR/bus\" ] \
             || ! command -v dbus-run-session >/dev/null \
             || exec dbus-run-session -- {exec}; exec {exec}"
        ))
    )
}

/// Environnement de la session lancée.
pub fn session_env(s: &Session) -> Vec<String> {
    let mut env = vec![format!(
        "XDG_SESSION_TYPE={}",
        if s.wayland { "wayland" } else { "x11" }
    )];
    env.push(format!("XDG_SESSION_DESKTOP={}", s.id));
    // Les bureaux déclarés par la session (`DesktopNames`), posés en
    // XDG_CURRENT_DESKTOP : Hyprland ne pose « Hyprland » que si la variable
    // manque, la session « hyprdesk » arrive donc avec hyprdesk:Hyprland
    // (MLG-381). Sans DesktopNames, rien : le comportement d'avant.
    if !s.desktop_names.is_empty() {
        env.push(format!("XDG_CURRENT_DESKTOP={}", s.desktop_names.join(":")));
    }
    env
}

/// Une requête, sa réponse (bloquant).
pub fn exchange(stream: &mut UnixStream, req: &Request) -> std::io::Result<Response> {
    write_msg(stream, req)?;
    read_msg(stream)
}

/// Ce qu'un refus de greetd veut dire. Il n'en donne que le nom dans PAM
/// (« pam_authenticate: AUTH_ERR ») ; un nom inconnu est rendu tel quel. Un
/// compte qui n'existe pas se lit comme un mauvais mot de passe, même quand
/// PAM répond SERVICE_ERR (Artix) : l'écran ne dit pas quels comptes existent.
fn motif(description: String) -> String {
    let (étape, nom) = description
        .rsplit_once(": ")
        .unwrap_or(("", description.as_str()));
    let clair = match nom {
        "SERVICE_ERR" if étape != "pam_authenticate" => return description,
        "AUTH_ERR" | "USER_UNKNOWN" | "CRED_INSUFFICIENT" | "SERVICE_ERR" => {
            crate::i18n::tr("Mot de passe refusé, réessayez.")
        }
        "MAXTRIES" => crate::i18n::tr("Trop d'essais : attendez un peu, puis réessayez."),
        "NEW_AUTHTOK_REQD" | "AUTHTOK_EXPIRED" => crate::i18n::tr(
            "Mot de passe expiré : changez-le sur une console (Ctrl+Alt+F3), puis reconnectez-vous.",
        ),
        "ACCT_EXPIRED" | "PERM_DENIED" => {
            crate::i18n::tr("Ce compte ne peut pas se connecter ici.")
        }
        _ => return description,
    };
    tracing::warn!("greetd : {description}");
    clair.into()
}

/// Suite à donner à une réponse de greetd (écran graphique, pas à pas).
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Question à poser (visible ou secrète).
    Ask(AuthKind, String),
    /// Message à montrer ; répondre sans texte pour continuer.
    Show(AuthKind, String),
    /// Authentifié : lancer la session.
    Start,
    /// Session lancée : le greeter quitte.
    Done,
    /// Échec (à annuler côté greetd) : le message.
    Fail(String),
}

/// `started` : start_session déjà envoyé.
pub fn step(started: bool, r: Response) -> Step {
    match (started, r) {
        (false, Response::Success) => Step::Start,
        (true, Response::Success) => Step::Done,
        (_, Response::Error { description, .. }) => Step::Fail(motif(description)),
        (true, Response::AuthMessage { auth_message, .. }) => Step::Fail(auth_message),
        (
            false,
            Response::AuthMessage {
                auth_message_type: k,
                auth_message: t,
            },
        ) => match k {
            AuthKind::Visible | AuthKind::Secret => Step::Ask(k, t),
            AuthKind::Info | AuthKind::Error => Step::Show(k, t),
        },
    }
}

/// Ce qui répond aux questions de greetd (écran, ou terminal).
pub trait Conversation {
    /// Question : réponse, ou `None` pour abandonner.
    fn ask(&mut self, kind: AuthKind, text: &str) -> Option<String>;
    /// Message à montrer (info, erreur).
    fn show(&mut self, kind: AuthKind, text: &str);
}

/// Connexion complète : authentification de `user`, puis lancement de
/// `cmd`. `Ok` : greetd lance la session (le greeter n'a plus qu'à quitter).
pub fn login(
    stream: &mut UnixStream,
    user: &str,
    cmd: Vec<String>,
    env: Vec<String>,
    conv: &mut dyn Conversation,
) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let fail = |stream: &mut UnixStream, msg: String| -> Result<(), String> {
        let _ = write_msg(stream, &Request::CancelSession);
        let _ = read_msg::<Response>(stream);
        Err(msg)
    };
    write_msg(
        stream,
        &Request::CreateSession {
            username: user.to_string(),
        },
    )
    .map_err(io)?;
    loop {
        match read_msg::<Response>(stream).map_err(io)? {
            Response::Success => break,
            Response::Error { description, .. } => return fail(stream, motif(description)),
            Response::AuthMessage {
                auth_message_type: kind,
                auth_message: text,
            } => {
                let response = match kind {
                    AuthKind::Visible | AuthKind::Secret => match conv.ask(kind, &text) {
                        Some(r) => Some(r),
                        None => return fail(stream, crate::i18n::tr("Connexion annulée.").into()),
                    },
                    AuthKind::Info | AuthKind::Error => {
                        conv.show(kind, &text);
                        None
                    }
                };
                let mut req = Request::PostAuthMessageResponse { response };
                let r = write_msg(stream, &req);
                // Le secret ne reste pas en mémoire plus que nécessaire.
                if let Request::PostAuthMessageResponse { response: Some(s) } = &mut req {
                    crate::lock::pam::wipe(s);
                }
                r.map_err(io)?;
            }
        }
    }
    write_msg(stream, &Request::StartSession { cmd, env }).map_err(io)?;
    match read_msg::<Response>(stream).map_err(io)? {
        Response::Success => Ok(()),
        Response::Error { description, .. } => fail(stream, description),
        Response::AuthMessage { auth_message, .. } => fail(stream, auth_message),
    }
}

/// Conversation au terminal.
struct Tty;

impl Conversation for Tty {
    fn ask(&mut self, kind: AuthKind, text: &str) -> Option<String> {
        eprint!("{} ", text.trim_end());
        crate::polkit::read_tty(kind == AuthKind::Visible)
    }
    fn show(&mut self, _kind: AuthKind, text: &str) {
        eprintln!("{text}");
    }
}

/// `hyprdesk greeter --tty` : identifiant, session, conversation.
pub fn run_tty() -> Result<(), String> {
    let sock = std::env::var_os("GREETD_SOCK")
        .ok_or_else(|| crate::i18n::tr("GREETD_SOCK absent : lancer depuis greetd.").to_string())?;
    let list = sessions();
    if list.is_empty() {
        return Err(crate::i18n::tr("Aucune session (wayland-sessions, xsessions).").into());
    }
    for (i, s) in list.iter().enumerate() {
        eprintln!("  {}. {}", i + 1, s.name);
    }
    loop {
        eprint!("{} ", crate::i18n::tr("Session [1] :"));
        let pick = crate::polkit::read_tty(true).unwrap_or_default();
        let s = pick
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|n| list.get(n.wrapping_sub(1)))
            .unwrap_or(&list[0])
            .clone();
        eprint!("{} ", crate::i18n::tr("Identifiant :"));
        let Some(user) = crate::polkit::read_tty(true).filter(|u| !u.trim().is_empty()) else {
            continue;
        };
        let mut stream = UnixStream::connect(&sock).map_err(|e| e.to_string())?;
        let cmd = vec!["sh".into(), "-c".into(), format!("exec {}", s.exec)];
        match login(&mut stream, user.trim(), cmd, session_env(&s), &mut Tty) {
            Ok(()) => return Ok(()),
            Err(e) => eprintln!("{e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_par_le_shell_de_connexion() {
        let pw = "root:x:0:0::/root:/usr/bin/bash\njacques:x:1000:1000::/home/jacques:/usr/bin/zsh\nsvc:x:5:5::/:/usr/bin/nologin\n";
        assert_eq!(shell_in(pw, "jacques"), "/usr/bin/zsh");
        assert_eq!(shell_in(pw, "svc"), "/bin/sh");
        assert_eq!(shell_in(pw, "inconnu"), "/bin/sh");
        assert_eq!(
            session_cmd("/usr/bin/bash", "start-hyprland"),
            vec!["'/usr/bin/bash' -l -c 'exec start-hyprland'"]
        );
        // Recollée par greetd (« exec » + éléments séparés d'espaces), la
        // ligne reste une seule commande : le programme reçoit tout le -c.
        let cmd = session_cmd("/bin/echo", "uwsm start -e -D Hyprland hyprland.desktop");
        let out = std::process::Command::new("sh")
            .args(["-c", &format!("exec {}", cmd.join(" "))])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "-l -c exec uwsm start -e -D Hyprland hyprland.desktop\n"
        );
    }
    use std::os::unix::net::UnixListener;

    /// Le bus est lancé s'il manque, gardé s'il est là, et son absence du
    /// système n'empêche pas d'ouvrir la session.
    #[test]
    fn session_avec_son_bus() {
        let d = std::env::temp_dir().join(format!("hyprdesk-bus-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let faux = d.join("dbus-run-session");
        std::fs::write(&faux, "#!/bin/sh\necho bus \"$@\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        let mode = |m| std::fs::set_permissions(&faux, std::fs::Permissions::from_mode(m));
        mode(0o755).unwrap();
        // Comme greetd : une seule ligne de shell, par le shell de connexion.
        let ligne = session_cmd("/bin/sh", &avec_bus("echo 'ma session'")).join(" ");
        let lancer = |bus: Option<&str>| {
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", &format!("exec {ligne}")])
                .env("HOME", &d)
                .env("XDG_RUNTIME_DIR", &d)
                .env("ENV", "")
                .env_remove("DBUS_SESSION_BUS_ADDRESS");
            if let Some(b) = bus {
                c.env("DBUS_SESSION_BUS_ADDRESS", b);
            }
            // Le profil du système peut remettre PATH : le faux passe devant.
            std::fs::write(
                d.join(".profile"),
                format!("PATH={}:/usr/bin:/bin\n", d.display()),
            )
            .unwrap();
            let s = c.output().unwrap().stdout;
            String::from_utf8_lossy(&s).trim().to_string()
        };
        assert_eq!(lancer(None), "bus -- echo ma session");
        assert_eq!(lancer(Some("unix:path=/x")), "ma session");
        let _prise = UnixListener::bind(d.join("bus")).unwrap();
        assert_eq!(lancer(None), "ma session");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn messages_au_format_de_greetd() {
        let v = serde_json::to_value(Request::CreateSession {
            username: "u".into(),
        })
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({"type": "create_session", "username": "u"})
        );
        let r: Response = serde_json::from_str(
            r#"{"type":"auth_message","auth_message_type":"secret","auth_message":"Password: "}"#,
        )
        .unwrap();
        assert_eq!(
            r,
            Response::AuthMessage {
                auth_message_type: AuthKind::Secret,
                auth_message: "Password: ".into()
            }
        );
        let mut buf = Vec::new();
        write_msg(&mut buf, &Request::CancelSession).unwrap();
        assert_eq!(&buf[..4], &(buf.len() as u32 - 4).to_ne_bytes());
        let back: serde_json::Value = read_msg(&mut buf.as_slice()).unwrap();
        assert_eq!(back, serde_json::json!({"type": "cancel_session"}));
    }

    struct Script(Vec<&'static str>, Vec<String>);
    impl Conversation for Script {
        fn ask(&mut self, _k: AuthKind, text: &str) -> Option<String> {
            self.1.push(format!("? {text}"));
            (!self.0.is_empty()).then(|| self.0.remove(0).to_string())
        }
        fn show(&mut self, _k: AuthKind, text: &str) {
            self.1.push(format!("! {text}"));
        }
    }

    /// Faux greetd : vérifie les requêtes, rejoue des réponses.
    fn fake(steps: Vec<(serde_json::Value, Response)>) -> (PathBuf, std::thread::JoinHandle<()>) {
        let dir = std::env::temp_dir().join(format!(
            "hyprdesk-greetd-{}-{}",
            std::process::id(),
            steps.len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("greetd.sock");
        let l = UnixListener::bind(&sock).unwrap();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            for (want, reply) in steps {
                let got: serde_json::Value = read_msg(&mut s).unwrap();
                assert_eq!(got, want);
                write_msg(&mut s, &reply).unwrap();
            }
        });
        (sock, h)
    }

    #[test]
    fn connexion_reussie() {
        use serde_json::json;
        let (sock, h) = fake(vec![
            (
                json!({"type":"create_session","username":"jacques"}),
                Response::AuthMessage {
                    auth_message_type: AuthKind::Info,
                    auth_message: "Bienvenue".into(),
                },
            ),
            (
                json!({"type":"post_auth_message_response","response":null}),
                Response::AuthMessage {
                    auth_message_type: AuthKind::Secret,
                    auth_message: "Mot de passe :".into(),
                },
            ),
            (
                json!({"type":"post_auth_message_response","response":"s3cret"}),
                Response::Success,
            ),
            (
                json!({"type":"start_session","cmd":["Hyprland"],"env":["XDG_SESSION_TYPE=wayland"]}),
                Response::Success,
            ),
        ]);
        let mut s = UnixStream::connect(&sock).unwrap();
        let mut conv = Script(vec!["s3cret"], Vec::new());
        login(
            &mut s,
            "jacques",
            vec!["Hyprland".into()],
            vec!["XDG_SESSION_TYPE=wayland".into()],
            &mut conv,
        )
        .unwrap();
        h.join().unwrap();
        assert_eq!(conv.1, ["! Bienvenue", "? Mot de passe :"]);
    }

    #[test]
    fn mauvais_mot_de_passe_annule() {
        use serde_json::json;
        let (sock, h) = fake(vec![
            (
                json!({"type":"create_session","username":"x"}),
                Response::AuthMessage {
                    auth_message_type: AuthKind::Secret,
                    auth_message: "Password:".into(),
                },
            ),
            (
                json!({"type":"post_auth_message_response","response":"faux"}),
                Response::Error {
                    error_type: "auth_error".into(),
                    description: "pam_authenticate: AUTH_ERR".into(),
                },
            ),
            (json!({"type":"cancel_session"}), Response::Success),
        ]);
        let mut s = UnixStream::connect(&sock).unwrap();
        let mut conv = Script(vec!["faux"], Vec::new());
        let r = login(&mut s, "x", vec!["sh".into()], vec![], &mut conv);
        h.join().unwrap();
        assert_eq!(r, Err("Mot de passe refusé, réessayez.".into()));
    }

    #[test]
    fn motifs_de_refus() {
        // Un compte inconnu ne se distingue pas d'un mauvais mot de passe.
        for nom in ["USER_UNKNOWN", "SERVICE_ERR"] {
            assert_eq!(
                motif(format!("pam_authenticate: {nom}")),
                motif("pam_authenticate: AUTH_ERR".into())
            );
        }
        assert!(motif("pam_acct_mgmt: NEW_AUTHTOK_REQD".into()).contains("expiré"));
        for brut in [
            "pam_setcred: SERVICE_ERR",
            "pam_open_session: SESSION_ERR",
            "refusé",
            "",
        ] {
            assert_eq!(motif(brut.into()), brut);
        }
    }

    #[test]
    fn etapes() {
        let ask = Response::AuthMessage {
            auth_message_type: AuthKind::Secret,
            auth_message: "Password:".into(),
        };
        assert_eq!(
            step(false, ask.clone()),
            Step::Ask(AuthKind::Secret, "Password:".into())
        );
        assert_eq!(step(true, ask), Step::Fail("Password:".into()));
        assert_eq!(step(false, Response::Success), Step::Start);
        assert_eq!(step(true, Response::Success), Step::Done);
        let info = Response::AuthMessage {
            auth_message_type: AuthKind::Info,
            auth_message: "Touchez le lecteur".into(),
        };
        assert_eq!(
            step(false, info),
            Step::Show(AuthKind::Info, "Touchez le lecteur".into())
        );
        let err = Response::Error {
            error_type: "auth_error".into(),
            description: "refusé".into(),
        };
        assert_eq!(step(false, err), Step::Fail("refusé".into()));
    }

    #[test]
    fn rang_des_sessions() {
        assert_eq!(rang_de_session("hyprdesk"), 0);
        assert_eq!(rang_de_session("HYPRDESK"), 0);
        assert_eq!(rang_de_session("kinesis_desktop"), 1);
        assert_eq!(rang_de_session("kinesis-hyprdesk"), 1);
        assert_eq!(rang_de_session("hyprland"), 2);
        assert_eq!(rang_de_session("gnome"), 3);
        assert_eq!(rang_de_session("kde-plasma"), 3);
    }

    #[test]
    fn sessions_lues() {
        let dir = std::env::temp_dir().join(format!("hyprdesk-sessions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("hyprland.desktop"),
            "[Desktop Entry]\nName=Hyprland\nExec=/usr/bin/start-hyprland\nType=Application\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("hyprdesk.desktop"),
            "[Desktop Entry]\nName=hyprdesk\nExec=start-hyprland\nTryExec=Hyprland\n\
             Type=Application\nDesktopNames=hyprdesk;Hyprland;\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("cachee.desktop"),
            "[Desktop Entry]\nName=Cachée\nExec=x\nHidden=true\n",
        )
        .unwrap();
        // Sans Hyprland, « hyprdesk » ne mènerait nulle part (QUO-18).
        let sans = sessions_si(&dir, true, |p| p != "Hyprland");
        assert_eq!(sans.len(), 1);
        assert_eq!(sans[0].id, "hyprland", "pas de TryExec : proposée");
        let s = sessions_si(&dir, true, |_| true);
        assert_eq!(s.len(), 2);
        // Par nom : « hyprdesk » avant « Hyprland ».
        assert_eq!(s[0].id, "hyprdesk");
        assert_eq!(s[1].id, "hyprland");
        // La commande de la session, telle quelle : Hyprland par son veilleur
        // start-hyprland (MLG-459), comme la session de Hyprland 0.57.
        assert_eq!(s[0].exec, "start-hyprland");
        assert_eq!(s[1].exec, "/usr/bin/start-hyprland");
        assert_eq!(
            session_cmd("/usr/bin/bash", &s[0].exec),
            vec!["'/usr/bin/bash' -l -c 'exec start-hyprland'"]
        );
        // La session hyprdesk déclare ses bureaux : hyprdesk d'abord (MLG-381).
        assert_eq!(s[0].desktop_names, ["hyprdesk", "Hyprland"]);
        assert_eq!(
            session_env(&s[0]),
            [
                "XDG_SESSION_TYPE=wayland",
                "XDG_SESSION_DESKTOP=hyprdesk",
                "XDG_CURRENT_DESKTOP=hyprdesk:Hyprland"
            ]
        );
        // Sans DesktopNames : rien posé, Hyprland garde son défaut.
        assert_eq!(s[1].desktop_names, Vec::<String>::new());
        assert_eq!(
            session_env(&s[1]),
            ["XDG_SESSION_TYPE=wayland", "XDG_SESSION_DESKTOP=hyprland"]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn session_du_depot_par_start_hyprland() {
        // La session posée par le paquet et install.sh (MLG-459) : Hyprland
        // par start-hyprland, plus d'avertissement « started without
        // start-hyprland » ; TryExec=Hyprland la garde proposée.
        let src = include_str!("../assets/hyprdesk.desktop");
        let e = crate::launch::parse_desktop_entry(src, "fr_FR.UTF-8").unwrap();
        assert_eq!(crate::launch::strip_field_codes(&e.exec), "start-hyprland");
        assert_eq!(e.try_exec.as_deref(), Some("Hyprland"));
        assert_eq!(e.desktop_names, ["hyprdesk", "Hyprland"]);
        assert!(!crate::install_plan::bare_hyprland(&e.exec));
    }
}
