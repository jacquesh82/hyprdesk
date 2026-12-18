//! hyprdesk-helper : les gestes d'administration de hyprdesk, en root par
//! pkexec (MLG-507). Voir la bibliothèque (src/lib.rs).
//!
//! ```text
//! hyprdesk-helper <famille> <verbe> [arguments]   (en root)
//! hyprdesk-helper --dry-run <famille> <verbe> …   ce qui serait fait
//! hyprdesk-helper verbs                           protocole et familles
//! hyprdesk-helper policy --path <chemin>          politique polkit
//! hyprdesk-helper --version
//! ```

use hyprdesk_helper::plan::{self, Step};
use hyprdesk_helper::{Verb, check, client, policy};
use hyprdesk_helper::{cgroup, gpu, greeter, remote};
use hyprdesk_i18n::tr;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    hyprdesk_i18n::apply("auto");
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!(
                "hyprdesk-helper {} (protocol {})",
                env!("CARGO_PKG_VERSION"),
                hyprdesk_helper::PROTOCOL
            );
            ExitCode::SUCCESS
        }
        Some("verbs") => {
            print!("{}", client::verbs_text());
            ExitCode::SUCCESS
        }
        Some("policy") => match args.get(1..) {
            Some([flag, path]) if flag == "--path" && policy::valid_path(path) => {
                print!("{}", policy::xml(path));
                ExitCode::SUCCESS
            }
            _ => usage(),
        },
        Some("--dry-run") => match Verb::parse(&args[1..]) {
            Ok(v) => {
                for s in plan::plan(&v) {
                    println!("{}", plan::describe(&s));
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e, 2),
        },
        Some("-h" | "--help") | None => usage(),
        Some(_) => {
            if !hyprdesk_helper::is_root() {
                return fail(hyprdesk_helper::not_root(), 2);
            }
            let v = match Verb::parse(&args) {
                Ok(v) => v,
                Err(e) => return fail(&e, 2),
            };
            // SAFETY : umask ne change que le masque de ce processus.
            unsafe { libc::umask(0o022) };
            for s in plan::plan(&v) {
                if let Err(e) = execute(&s) {
                    return fail(&e, 1);
                }
            }
            ExitCode::SUCCESS
        }
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "{}",
        tr(
            "usage : hyprdesk-helper <famille> <verbe> [arguments] | --dry-run … | verbs | policy --path <chemin> | --version"
        )
    );
    ExitCode::from(2)
}

fn fail(msg: &str, code: u8) -> ExitCode {
    eprintln!("hyprdesk-helper : {msg}");
    ExitCode::from(code)
}

/// Outil du système, dans ses dossiers seulement.
fn program(name: &str) -> Option<PathBuf> {
    plan::SYSTEM_DIRS
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
}

/// Environnement réduit pour les outils : PATH du système, et la langue.
fn command(path: &Path) -> Command {
    let mut c = Command::new(path);
    c.env_clear().env("PATH", plan::SYSTEM_PATH);
    for k in ["LANG", "LANGUAGE", "LC_ALL", "LC_MESSAGES"] {
        if let Some(v) = std::env::var_os(k) {
            c.env(k, v);
        }
    }
    c
}

/// Écrit d'un coup : fichier temporaire à côté, mode 0644, puis renommage.
fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let err = |e: std::io::Error| format!("{} : {e}", path.display());
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(err)?;
    }
    let tmp = path.with_extension("hyprdesk-helper.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&tmp)
        .map_err(err)?;
    f.write_all(contents.as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

fn execute(s: &Step) -> Result<(), String> {
    match s {
        Step::Run {
            program: name,
            args,
            env,
        } => {
            let p = program(name)
                .ok_or_else(|| hyprdesk_i18n::tr!("{o} introuvable", o = name.to_string()))?;
            let st = command(&p)
                .args(args)
                .envs(env.iter().copied())
                .status()
                .map_err(|e| format!("{name} : {e}"))?;
            if st.success() {
                Ok(())
            } else {
                Err(hyprdesk_i18n::tr!(
                    "{o} a échoué (code {c})",
                    o = name.to_string(),
                    c = st.code().map_or("?".to_string(), |c| c.to_string())
                ))
            }
        }
        Step::Refuse(pourquoi) => Err(tr(pourquoi).into()),
        Step::Write { path, contents } => write_atomic(Path::new(path), contents),
        Step::Remove { path } => match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{path} : {e}")),
            _ => Ok(()),
        },
        Step::LocaleEnable { line } => {
            let current = std::fs::read_to_string(plan::LOCALE_GEN)
                .map_err(|e| format!("{} : {e}", plan::LOCALE_GEN))?;
            let supported = std::fs::read_to_string(plan::LOCALE_SUPPORTED).unwrap_or_default();
            if !check::locale_known(line, &current, &supported) {
                return Err(hyprdesk_i18n::tr!(
                    "langue inconnue du système : {l}",
                    l = line.to_string()
                ));
            }
            match plan::locale_gen_with(&current, line) {
                Some(new) => write_atomic(Path::new(plan::LOCALE_GEN), &new),
                None => Ok(()),
            }
        }
        Step::GpuApply {
            target,
            address,
            persist,
        } => gpu::apply(*target, address, *persist),
        Step::GpuBoot => gpu::boot(),
        Step::GreeterPackages => greeter::packages(),
        // Images de fond : le JPEG préparé par hyprdesk, jamais décodé ici.
        Step::GreeterInstall { profile } => {
            greeter::install(profile.as_deref(), &greeter::staged_jpeg)
        }
        Step::GreeterEnable => greeter::enable(),
        Step::GreeterRestore => greeter::restore(),
        Step::RemotePassword => remote_password(),
        Step::CgroupDelegate => cgroup::delegate(),
    }
}

/// Le mot de passe permanent de RustDesk : une ligne lue sur l'entrée
/// (hyprdesk l'écrit, pkexec la transmet), vérifiée, puis passée à
/// `rustdesk --password` (seul moyen qu'offre RustDesk ; vide, il efface).
fn remote_password() -> Result<(), String> {
    use std::io::Read;
    let mut buf = String::new();
    std::io::stdin()
        .take(4 * remote::PASSWORD_MAX as u64 + 2)
        .read_to_string(&mut buf)
        .map_err(|e| e.to_string())?;
    let p = buf.strip_suffix('\n').unwrap_or(&buf);
    remote::check_password(p)?;
    let prog = program(remote::PROGRAM)
        .ok_or_else(|| hyprdesk_i18n::tr!("{o} introuvable", o = remote::PROGRAM.to_string()))?;
    let o = command(&prog)
        .args(["--password", p])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{} : {e}", remote::PROGRAM))?;
    if o.status.success() {
        Ok(())
    } else {
        Err(hyprdesk_i18n::tr!(
            "{o} a échoué (code {c})",
            o = remote::PROGRAM.to_string(),
            c = o.status.code().map_or("?".to_string(), |c| c.to_string())
        ))
    }
}
