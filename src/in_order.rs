//! Travaux bloquants faits l'un après l'autre, dans l'ordre demandé.
//!
//! Charger puis décharger un plugin, poser puis rendre des options : lancés
//! chacun dans son coin, ces travaux se croisent (un chargement voit le
//! plugin qu'on est en train de retirer, et ne fait rien).

use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

use tokio::sync::oneshot;

type Job = Box<dyn FnOnce() + Send>;

/// Une file : un fil d'exécution, lancé au premier travail.
pub struct Queue(Mutex<Option<Sender<Job>>>);

impl Queue {
    pub const fn new() -> Self {
        Queue(Mutex::new(None))
    }

    /// Ajoute `job` à la file ; son résultat arrive une fois fait.
    pub fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> oneshot::Receiver<T> {
        let (tx, rx) = oneshot::channel();
        let mut job: Job = Box::new(move || {
            let _ = tx.send(job());
        });
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // Fil arrêté par un travail qui a paniqué : un autre le remplace.
        if let Some(s) = q.as_ref() {
            match s.send(job) {
                Ok(()) => return rx,
                Err(e) => job = e.0,
            }
        }
        let (s, r) = channel::<Job>();
        let _ = s.send(job);
        std::thread::spawn(move || {
            while let Ok(j) = r.recv() {
                j();
            }
        });
        *q = Some(s);
        rx
    }
}

impl Default for Queue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Un travail lent n'est jamais doublé par le suivant, et la file survit
    /// à un travail qui panique.
    #[test]
    fn dans_l_ordre() {
        let q = Queue::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut last = None;
        for i in 0..5u64 {
            let seen = seen.clone();
            last = Some(q.run(move || {
                std::thread::sleep(std::time::Duration::from_millis(5 * (5 - i)));
                seen.lock().unwrap().push(i);
            }));
        }
        last.unwrap().blocking_recv().unwrap();
        assert_eq!(*seen.lock().unwrap(), [0, 1, 2, 3, 4]);
        assert!(q.run(|| panic!("exprès")).blocking_recv().is_err());
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(q.run(|| 7).blocking_recv(), Ok(7));
    }
}
