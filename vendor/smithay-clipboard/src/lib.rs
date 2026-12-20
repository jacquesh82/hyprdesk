//! Smithay Clipboard
//!
//! Provides access to the Wayland clipboard for gui applications. The user
//! should have surface around.

#![deny(clippy::all, clippy::if_not_else, clippy::enum_glob_use)]
use std::ffi::c_void;
use std::io::Result;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use sctk::reexports::calloop::channel::{self, Sender};
use sctk::reexports::client::Connection;
use sctk::reexports::client::backend::Backend;

// Ajout hyprdesk : fichiers glissés vers l'application.
pub mod dnd;
mod mime;
mod state;
mod worker;

/// hyprdesk: longest wait for the application that owns the selection. The
/// caller is the interface thread: a frozen or hostile source must not freeze
/// the window that pastes.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(2);

/// hyprdesk: largest text read from a selection.
pub const MAX_TEXT: usize = 64 << 20;

/// Access to a Wayland clipboard.
pub struct Clipboard {
    request_sender: Sender<worker::Command>,
    request_receiver: Receiver<(u64, Result<String>)>,
    /// hyprdesk: number of the last request; a reply that comes after its
    /// deadline must not answer the next one.
    request: AtomicU64,
    clipboard_thread: Option<std::thread::JoinHandle<()>>,
}

impl Clipboard {
    /// Creates new clipboard which will be running on its own thread with its
    /// own event queue to handle clipboard requests.
    ///
    /// # Safety
    ///
    /// `display` must be a valid `*mut wl_display` pointer, and it must remain
    /// valid for as long as `Clipboard` object is alive.
    pub unsafe fn new(display: *mut c_void) -> Self {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let connection = Connection::from_backend(backend);

        // Create channel to send data to clipboard thread.
        let (request_sender, rx_chan) = channel::channel();
        // Create channel to get data from the clipboard thread.
        let (clipboard_reply_sender, request_receiver) = mpsc::channel();

        let name = String::from("smithay-clipboard");
        let clipboard_thread = worker::spawn(name, connection, rx_chan, clipboard_reply_sender);

        Self { request_receiver, request_sender, request: AtomicU64::new(0), clipboard_thread }
    }

    /// Load clipboard data.
    ///
    /// Loads content from a clipboard on a last observed seat.
    pub fn load(&self) -> Result<String> {
        self.request(worker::Command::Load)
    }

    /// Sends a load request and waits for its reply, [`LOAD_TIMEOUT`] at most.
    fn request(&self, command: impl FnOnce(u64) -> worker::Command) -> Result<String> {
        let id = self.request.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.request_sender.send(command(id));
        let deadline = Instant::now() + LOAD_TIMEOUT;
        loop {
            match self.request_receiver.recv_timeout(deadline - Instant::now().min(deadline)) {
                Ok((reply_to, reply)) if reply_to == id => return reply,
                // Late reply to an abandoned request.
                Ok(_) => (),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(std::io::ErrorKind::TimedOut.into());
                },
                // The clipboard thread is dead, however we shouldn't crash downstream, so
                // propogating an error.
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(std::io::Error::other("clipboard is dead."));
                },
            }
        }
    }

    /// Store to a clipboard.
    ///
    /// Stores to a clipboard on a last observed seat.
    pub fn store<T: Into<String>>(&self, text: T) {
        let request = worker::Command::Store(text.into());
        let _ = self.request_sender.send(request);
    }

    /// Load primary clipboard data.
    ///
    /// Loads content from a  primary clipboard on a last observed seat.
    pub fn load_primary(&self) -> Result<String> {
        self.request(worker::Command::LoadPrimary)
    }

    /// Store to a primary clipboard.
    ///
    /// Stores to a primary clipboard on a last observed seat.
    pub fn store_primary<T: Into<String>>(&self, text: T) {
        let request = worker::Command::StorePrimary(text.into());
        let _ = self.request_sender.send(request);
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // Shutdown smithay-clipboard.
        let _ = self.request_sender.send(worker::Command::Exit);
        if let Some(clipboard_thread) = self.clipboard_thread.take() {
            let _ = clipboard_thread.join();
        }
    }
}
