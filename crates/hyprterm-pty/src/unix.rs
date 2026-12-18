use crate::{Foreground, Size, Spawn};
use rustix::fd::{AsFd, OwnedFd};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{LocalModes, Winsize, tcgetattr, tcgetpgrp, tcsetwinsize};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};

impl Size {
    fn winsize(self) -> Winsize {
        Winsize {
            ws_row: self.rows,
            ws_col: self.cols,
            ws_xpixel: self.pixel_width,
            ws_ypixel: self.pixel_height,
        }
    }
}

/// Le shell de l'utilisateur.
pub fn user_shell() -> PathBuf {
    std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

/// Un pseudo-terminal et son programme.
pub struct Pty {
    master: OwnedFd,
    writer: File,
    child: Child,
}

impl Pty {
    /// Ouvre un pseudo-terminal et y lance le programme.
    pub fn spawn(spec: &Spawn) -> io::Result<Pty> {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
        grantpt(&master)?;
        unlockpt(&master)?;
        let name = ptsname(&master, Vec::new())?;
        // O_NOCTTY : un appelant chef de session sans terminal (lancé par
        // setsid, ou détaché) ferait de cet esclave son terminal de
        // contrôle, et recevrait SIGHUP à sa fermeture. Le programme le
        // prend lui-même (setsid + TIOCSCTTY, plus bas).
        let slave: OwnedFd = File::options()
            .read(true)
            .write(true)
            .custom_flags((rustix::fs::OFlags::NOCTTY | rustix::fs::OFlags::CLOEXEC).bits() as i32)
            .open(std::ffi::OsStr::from_bytes(name.as_bytes()))?
            .into();
        tcsetwinsize(&slave, spec.size.winsize())?;

        let program = spec.program.clone().unwrap_or_else(user_shell);
        let mut cmd = Command::new(&program);
        if spec.login {
            let base = program
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_else(|| "sh".into());
            let mut argv0 = OsString::from("-");
            argv0.push(base);
            cmd.arg0(argv0);
        }
        cmd.args(&spec.args);
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        for k in &spec.env_remove {
            cmd.env_remove(k);
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY : entre fork et exec, seulement des appels système
        // async-signal-safe (setsid, ioctl sur le descripteur 0 déjà posé).
        unsafe {
            cmd.pre_exec(|| {
                rustix::process::setsid().map_err(io::Error::from)?;
                let stdin = rustix::fd::BorrowedFd::borrow_raw(0);
                rustix::process::ioctl_tiocsctty(stdin).map_err(io::Error::from)?;
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        let writer = File::from(master.try_clone()?);
        Ok(Pty {
            master,
            writer,
            child,
        })
    }

    /// Côté maître pour lire la sortie du programme (lecture bloquante ;
    /// fin de lecture ou erreur `EIO` quand le programme a fermé le
    /// terminal).
    pub fn reader(&self) -> io::Result<File> {
        Ok(File::from(self.master.try_clone()?))
    }

    /// Écrit au programme (frappes, collages, réponses du terminal).
    pub fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        self.writer.write_all(data)
    }

    /// Change la taille du terminal (le programme reçoit SIGWINCH).
    pub fn resize(&self, size: Size) -> io::Result<()> {
        tcsetwinsize(&self.master, size.winsize()).map_err(io::Error::from)
    }

    /// Identifiant du programme lancé.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Le programme s'est-il terminé ? (sans attendre)
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Attend la fin du programme.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.child.wait()
    }

    /// Ce qui a la main dans le terminal.
    pub fn foreground(&self) -> io::Result<Foreground> {
        let pgid = tcgetpgrp(&self.master)?.as_raw_nonzero().get();
        let termios = tcgetattr(&self.master)?;
        let proc = PathBuf::from(format!("/proc/{pgid}"));
        Ok(Foreground {
            pgid,
            name: std::fs::read_to_string(proc.join("comm"))
                .ok()
                .map(|s| s.trim_end().to_owned()),
            cwd: std::fs::read_link(proc.join("cwd")).ok(),
            echo_off: !termios.local_modes.contains(LocalModes::ECHO),
        })
    }

    /// Un programme attend un mot de passe : il a coupé l'écho en gardant la
    /// lecture par lignes (les shells coupent les deux pour leur invite).
    pub fn awaiting_password(&self) -> bool {
        tcgetattr(&self.master).is_ok_and(|t| {
            !t.local_modes.contains(LocalModes::ECHO) && t.local_modes.contains(LocalModes::ICANON)
        })
    }

    /// Envoie un signal au groupe de processus au premier plan (fermeture
    /// d'un onglet : SIGHUP).
    pub fn hangup(&self) -> io::Result<()> {
        let pid = rustix::process::Pid::from_raw(self.child.id() as i32)
            .ok_or_else(|| io::Error::other("pid invalide"))?;
        rustix::process::kill_process_group(pid, rustix::process::Signal::HUP)
            .map_err(io::Error::from)
    }

    /// Descripteur maître (pour une boucle d'évènements).
    pub fn master(&self) -> impl AsFd + '_ {
        &self.master
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.hangup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::time::{Duration, Instant};

    fn sh(script: &str, size: Size) -> Pty {
        Pty::spawn(&Spawn {
            program: Some("/bin/sh".into()),
            args: vec!["-c".into(), script.into()],
            env: vec![("TERM".into(), "xterm-256color".into())],
            size,
            ..Default::default()
        })
        .unwrap()
    }

    fn read_all(p: &Pty) -> String {
        let mut r = p.reader().unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match r.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
                // EIO : plus personne côté esclave.
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    const SIZE: Size = Size {
        rows: 24,
        cols: 80,
        pixel_width: 800,
        pixel_height: 480,
    };

    #[test]
    fn runs_and_reads() {
        let mut p = sh("echo bonjour; tty", SIZE);
        let out = read_all(&p);
        assert!(out.contains("bonjour\r\n"), "{out:?}");
        assert!(out.contains("/dev/pts/"), "{out:?}");
        assert!(p.wait().unwrap().success());
    }

    #[test]
    fn size_and_resize() {
        // Sans délai fixe (MLG-733) : redimensionné une fois la première
        // taille lue, et la seconde demandée par une ligne envoyée ensuite ;
        // sur un runner chargé, 100 ms ne suffisaient pas au premier `stty`.
        let mut p = sh("stty size; read l; stty size", SIZE);
        let mut r = p.reader().unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while !String::from_utf8_lossy(&out).contains("24 80") {
            match r.read(&mut buf) {
                Ok(n) if n > 0 => out.extend_from_slice(&buf[..n]),
                _ => panic!(
                    "première taille jamais lue : {:?}",
                    String::from_utf8_lossy(&out)
                ),
            }
        }
        p.resize(Size {
            rows: 10,
            cols: 33,
            ..SIZE
        })
        .unwrap();
        p.write_all(b"\r").unwrap();
        let out = read_all(&p);
        assert!(out.contains("10 33"), "{out:?}");
    }

    #[test]
    fn writes_reach_the_program() {
        let mut p = sh("read l; echo \"lu:$l\"", SIZE);
        p.write_all(b"abc\r").unwrap();
        let out = read_all(&p);
        assert!(out.contains("lu:abc"), "{out:?}");
    }

    #[test]
    fn echo_off_is_detected() {
        let mut p = sh("stty -echo; sleep 1", SIZE);
        let start = Instant::now();
        let mut seen = false;
        while start.elapsed() < Duration::from_millis(900) {
            if p.foreground().is_ok_and(|f| f.echo_off) {
                seen = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(seen, "écho coupé non vu");
        let f = p.foreground().unwrap();
        assert!(f.name.is_some());
        drop(p.wait());
    }

    #[test]
    fn login_shell_argv0() {
        let p = Pty::spawn(&Spawn {
            program: Some("/bin/sh".into()),
            args: vec!["-c".into(), "echo \"$0\"".into()],
            login: true,
            size: SIZE,
            ..Default::default()
        })
        .unwrap();
        assert!(read_all(&p).contains("-sh"));
    }

    /// Partie du test suivant, lancée dans un processus chef de session.
    #[test]
    #[ignore]
    fn aide_chef_de_session() {
        if std::env::var_os("HYPRTERM_PTY_CHEF").is_none() {
            return;
        }
        let mut p = sh("exit 0", Size::default());
        let _ = p.wait();
        drop(p);
        // Pas de terminal de contrôle pris au passage.
        let tty = File::options().read(true).open("/dev/tty");
        assert!(
            tty.is_err(),
            "le pseudo-terminal est devenu celui de l'appelant"
        );
    }

    #[test]
    fn chef_de_session_sans_terminal_garde_ce_statut() {
        // Lancé par setsid (ou détaché), l'appelant ne doit pas prendre
        // l'esclave pour terminal de contrôle : il recevrait SIGHUP.
        use std::os::unix::process::CommandExt;
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "tests::aide_chef_de_session",
            "--ignored",
            "--quiet",
        ])
        .env("HYPRTERM_PTY_CHEF", "1")
        .stdin(std::process::Stdio::null());
        // SAFETY : setsid est sûr entre fork et exec.
        unsafe {
            cmd.pre_exec(|| {
                rustix::process::setsid()
                    .map(|_| ())
                    .map_err(io::Error::from)
            });
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
