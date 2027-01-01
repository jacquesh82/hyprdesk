//! Mémoire rendue au système.
//!
//! glibc garde pour lui ce qu'on lui rend : un onglet fermé ou un historique
//! effacé laissait KTerm aussi gros qu'avant. Après ces grosses libérations,
//! un `malloc_trim`, comme le fait le démon d'index
//! (`hyprdesk-index::memoire`), mais sur un fil à part : il dort sans rien
//! coûter entre deux demandes, et l'interface ne l'attend pas.
//!
//! Hors glibc (musl, Windows…), rien.

/// Fils de l'exécuteur tokio. Celui d'iced en crée un par cœur, qui ne font
/// rien : les terminaux sont lus par leurs propres fils.
const WORKERS: usize = 4;

/// Une grosse libération vient d'avoir lieu (ou est en cours) : sa mémoire
/// est rendue au système une fois le calme revenu.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn rendre() {
    use std::sync::LazyLock;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    /// Sans nouvelle demande pendant ce temps (redimensionnement continu,
    /// fermetures en série), on rend.
    const CALM: Duration = Duration::from_secs(1);

    static ASK: LazyLock<Option<Sender<()>>> = LazyLock::new(|| {
        let (tx, rx) = channel::<()>();
        std::thread::Builder::new()
            .name("memoire".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    while rx.recv_timeout(CALM).is_ok() {}
                    // SAFETY : malloc_trim est sûr à tout moment, il prend
                    // les verrous des arènes.
                    unsafe {
                        libc::malloc_trim(0);
                    }
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = &*ASK {
        let _ = tx.send(());
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn rendre() {}

/// Exécuteur tokio d'iced, à [`WORKERS`] fils au plus.
pub struct Executor(tokio::runtime::Runtime);

impl iced::Executor for Executor {
    fn new() -> Result<Self, std::io::Error> {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("kterm-rt")
            .worker_threads(cores.min(WORKERS))
            .build()
            .map(Self)
    }

    #[allow(clippy::let_underscore_future)]
    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        let _ = self.0.spawn(future);
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.0.enter();
        f()
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }
}
