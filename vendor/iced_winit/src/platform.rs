//! Accès propres à une plateforme (correctif hyprdesk, MLG-600).
//!
//! winit expose l'objet `xdg_toplevel` Wayland d'une fenêtre
//! (`WindowExtWayland::xdg_toplevel`), mais iced ne transmet aux
//! applications que les poignées `raw-window-handle` (`wl_display`,
//! `wl_surface`). Les protocoles qui portent sur le toplevel lui-même
//! restaient donc hors de portée : xdg-dialog (dialogue modal),
//! xdg-toplevel-icon, xdg-toplevel-tag… Ce module les rend possibles,
//! fenêtre par fenêtre, sans toucher au reste d'iced.

/// Wayland.
pub mod wayland {
    use crate::core::window::Id;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::ptr::NonNull;
    use std::sync::Mutex;

    /// Pointeur de l'`xdg_toplevel` de chaque fenêtre ouverte, gardé en
    /// adresse (le registre est partagé entre fils).
    static TOPLEVELS: Mutex<Option<HashMap<Id, usize>>> = Mutex::new(None);

    /// L'`xdg_toplevel` (pointeur `wl_proxy`) de la fenêtre `id`, à lire sur
    /// la connexion de `raw-window-handle` (`wl_display`). `None` hors de
    /// Wayland, pour une fenêtre fermée ou pas encore ouverte. Le pointeur
    /// ne vaut que tant que la fenêtre vit.
    pub fn xdg_toplevel(id: Id) -> Option<NonNull<c_void>> {
        let map = TOPLEVELS.lock().unwrap_or_else(|e| e.into_inner());
        map.as_ref()
            .and_then(|m| m.get(&id))
            .and_then(|&p| NonNull::new(p as *mut c_void))
    }

    #[allow(unused_variables)]
    pub(crate) fn opened(id: Id, window: &winit::window::Window) {
        #[cfg(all(
            feature = "wayland",
            any(
                target_os = "linux",
                target_os = "dragonfly",
                target_os = "freebsd",
                target_os = "netbsd",
                target_os = "openbsd"
            )
        ))]
        {
            use winit::platform::wayland::WindowExtWayland;
            if let Some(pointer) = window.xdg_toplevel() {
                let _ = TOPLEVELS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_or_insert_with(HashMap::new)
                    .insert(id, pointer.as_ptr() as usize);
            }
        }
    }

    pub(crate) fn closed(id: Id) {
        if let Some(map) = TOPLEVELS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = map.remove(&id);
        }
    }
}
