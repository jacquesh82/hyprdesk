//! Tubes vers une application qu'on ne connaît pas : elle peut ne jamais lire
//! ce qu'elle demande. L'écriture a une échéance et se fait dans un fil à
//! part, en nombre borné.

use std::io::{Error, ErrorKind, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Attente d'une application qui ne lit plus.
const WRITE_WAIT: Duration = Duration::from_secs(10);
/// Envois en cours au plus : au-delà, la demande reçoit un tube vide.
const MAX_SENDS: usize = 16;

static SENDS: AtomicUsize = AtomicUsize::new(0);

/// Écrit dans `fd`, depuis un fil à part, ce que rend `bytes`.
pub fn send(fd: OwnedFd, bytes: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) {
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            SENDS.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let busy = SENDS.fetch_add(1, Ordering::Relaxed);
    let slot = Slot;
    if busy >= MAX_SENDS {
        crate::trace("envoi refusé : trop de demandes en cours");
        return;
    }
    let _ = std::thread::Builder::new()
        .name("hyprdesk-dnd-send".into())
        .spawn(move || {
            let _slot = slot;
            if let Some(bytes) = bytes()
                && let Err(e) = write_bounded(fd, &bytes, WRITE_WAIT)
            {
                crate::trace(&format!("envoi interrompu : {e}"));
            }
        });
}

/// Attend la fin des envois en cours, `wait` au plus.
pub fn wait_sends(wait: Duration) {
    let deadline = Instant::now() + wait;
    while SENDS.load(Ordering::Relaxed) > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn write_bounded(fd: OwnedFd, mut bytes: &[u8], wait: Duration) -> std::io::Result<()> {
    // Sûreté : descripteur possédé, valable pendant les deux appels.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(Error::last_os_error());
        }
    }
    let deadline = Instant::now() + wait;
    let mut file = std::fs::File::from(fd);
    while !bytes.is_empty() {
        match file.write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                let mut poll = libc::pollfd {
                    fd: file.as_raw_fd(),
                    events: libc::POLLOUT,
                    revents: 0,
                };
                // Sûreté : un seul `pollfd`, vivant pendant l'appel.
                unsafe { libc::poll(&mut poll, 1, left.as_millis().clamp(1, 60_000) as i32) };
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn ecriture_bornee() {
        let big = vec![7u8; 1 << 20];
        // Lu jusqu'au bout.
        let (mut read, write) = std::io::pipe().unwrap();
        let reader = std::thread::spawn(move || {
            let mut out = Vec::new();
            read.read_to_end(&mut out).unwrap();
            out.len()
        });
        write_bounded(write.into(), &big, Duration::from_secs(5)).unwrap();
        assert_eq!(reader.join().unwrap(), big.len());
        // Jamais lu : l'échéance, pas un fil bloqué.
        let (_read, write) = std::io::pipe().unwrap();
        let err = write_bounded(write.into(), &big, Duration::from_millis(60)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::TimedOut);
    }
}
