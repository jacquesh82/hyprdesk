//! Plugins côté application (MLG-713, MLG-714) : le registre et les hôtes
//! de `hyprnote-plugin`, les panneaux qu'ils décrivent, leurs propositions.
//!
//! Les appels des plugins arrivent par un canal que [`appels`] lit en
//! abonnement ; l'application (app.rs) les exécute.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use hyprdesk_note::ecart::{self, Ecart};
use hyprnote_plugin::{
    Bloc, Call, CallKind, Event, Found, Grants, Host, Proposition, Registry, registry,
};
use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use iced::widget::markdown;

use crate::app::Message;

/// Onglet du panneau qui liste les plugins (pas un nom de plugin : `+`).
pub const GESTION: &str = "+plugins";

static APPELS: Mutex<Option<UnboundedReceiver<Call>>> = Mutex::new(None);

/// Ce qu'un plugin montre dans son panneau.
#[derive(Debug, Default)]
pub struct Panneau {
    pub blocs: Vec<Bloc>,
    /// Markdown des blocs `Markdown`, analysé à l'arrivée, dans leur ordre.
    pub md: Vec<markdown::Content>,
    /// Saisie en cours de chaque champ.
    pub champs: BTreeMap<String, String>,
    pub occupe: bool,
    pub erreur: Option<String>,
}

/// Une proposition en attente, et sa différence.
#[derive(Debug)]
pub struct Proposee {
    pub plugin: String,
    pub p: Proposition,
    pub ecarts: Vec<Ecart>,
}

/// Ce que l'application fait d'un appel.
pub enum Effet {
    Rien,
    Notifier(String),
    PressePapiers(String),
    /// Une proposition arrive : montrer le panneau de ce plugin.
    Montrer(String),
}

pub struct Plugins {
    pub registre: Registry,
    hotes: BTreeMap<String, (Host, String, Vec<hyprnote_plugin::Permission>)>,
    pub panneaux: BTreeMap<String, Panneau>,
    pub propositions: Vec<Proposee>,
    envoi: Option<UnboundedSender<Call>>,
    fr: bool,
    /// Fichier des choix ; `None` : rien n'est gardé (essais).
    fichier: Option<PathBuf>,
}

impl Plugins {
    /// Sans plugin (essais) : rien ne tourne.
    pub fn aucun(fr: bool) -> Self {
        Self {
            registre: Registry::default(),
            hotes: BTreeMap::new(),
            panneaux: BTreeMap::new(),
            propositions: Vec::new(),
            envoi: None,
            fr,
            fichier: None,
        }
    }

    /// Plugins trouvés, ceux qui sont allumés lancés.
    pub fn demarrer(fr: bool) -> Self {
        let (tx, rx) = unbounded();
        *APPELS.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
        let fichier = registry::grants_file();
        let mut p = Self {
            registre: Registry::scan(&registry::dirs(), Grants::load(&fichier), fr),
            envoi: Some(tx),
            fichier: Some(fichier),
            ..Self::aucun(fr)
        };
        p.synchroniser();
        p
    }

    /// Lance ce qui doit tourner, arrête le reste (et relance un plugin dont
    /// le texte ou les permissions ont changé).
    fn synchroniser(&mut self) {
        let Some(envoi) = self.envoi.clone() else {
            return;
        };
        let voulus: Vec<(String, String, Vec<_>)> = self
            .registre
            .running()
            .into_iter()
            .map(|p| (p.id.clone(), p.source.clone(), self.registre.granted(p)))
            .collect();
        self.hotes
            .retain(|id, _| voulus.iter().any(|(v, ..)| v == id));
        self.panneaux
            .retain(|id, _| voulus.iter().any(|(v, ..)| v == id));
        self.propositions
            .retain(|p| voulus.iter().any(|(v, ..)| *v == p.plugin));
        for (id, source, accordees) in voulus {
            if self
                .hotes
                .get(&id)
                .is_some_and(|(_, s, a)| *s == source && *a == accordees)
            {
                continue;
            }
            let tx = envoi.clone();
            let h = Host::start(&id, &source, accordees.clone(), self.fr, move |c| {
                let _ = tx.unbounded_send(c);
            });
            self.panneaux.remove(&id);
            self.hotes.insert(id, (h, source, accordees));
        }
    }

    /// Plugins allumés qui ont un panneau : (id, titre).
    pub fn avec_panneau(&self) -> Vec<(String, String)> {
        self.registre
            .running()
            .into_iter()
            .filter(|p| self.hotes.contains_key(&p.id))
            .filter_map(|p| Some((p.id.clone(), p.manifest.as_ref().ok()?.panel.clone()?)))
            .collect()
    }

    pub fn envoyer(&self, id: &str, e: Event) {
        if let Some((h, ..)) = self.hotes.get(id) {
            h.send(e);
        }
    }

    pub fn a_tous(&self, e: &Event) {
        for (h, ..) in self.hotes.values() {
            h.send(e.clone());
        }
    }

    /// L'action liée à ce raccourci (`ctrl+shift+l`) : (plugin, action).
    pub fn raccourci(&self, touche: &str) -> Option<(String, String)> {
        self.registre.running().into_iter().find_map(|p| {
            let a = p
                .manifest
                .as_ref()
                .ok()?
                .actions
                .iter()
                .find(|a| a.key.as_deref().is_some_and(|k| normaliser(k) == touche))?;
            Some((p.id.clone(), a.id.clone()))
        })
    }

    pub fn recevoir(&mut self, c: Call) -> Effet {
        let id = c.plugin;
        if !self.hotes.contains_key(&id) {
            // Un plugin arrêté entre-temps.
            return Effet::Rien;
        }
        let panneau = self.panneaux.entry(id.clone()).or_default();
        match c.kind {
            CallKind::Panneau(blocs) => {
                panneau.md = blocs
                    .iter()
                    .filter_map(|b| match b {
                        Bloc::Markdown(t) => Some(markdown::Content::parse(t)),
                        _ => None,
                    })
                    .collect();
                // Un champ qui disparaît perd sa saisie.
                panneau.champs.retain(|k, _| {
                    blocs
                        .iter()
                        .any(|b| matches!(b, Bloc::Champ { id, .. } if id == k))
                });
                panneau.blocs = blocs;
                panneau.erreur = None;
                Effet::Rien
            }
            CallKind::Proposer(p) => {
                let ecarts = ecart::ecarts(&p.avant, &p.apres);
                // Une seule proposition en attente par plugin : la nouvelle
                // remplace l'ancienne.
                if let Some(i) = self.propositions.iter().position(|x| x.plugin == id) {
                    let vieille = self.propositions.remove(i);
                    self.envoyer(
                        &id,
                        Event::Decision {
                            id: vieille.p.id,
                            appliquee: false,
                        },
                    );
                }
                self.propositions.push(Proposee {
                    plugin: id.clone(),
                    p,
                    ecarts,
                });
                Effet::Montrer(id)
            }
            CallKind::Notifier(t) => Effet::Notifier(t),
            CallKind::PressePapiers(t) => Effet::PressePapiers(t),
            CallKind::Occupe(o) => {
                panneau.occupe = o;
                Effet::Rien
            }
            CallKind::Erreur(e) => {
                panneau.erreur = Some(e);
                Effet::Rien
            }
        }
    }

    /// Décision sur une proposition : le plugin en est averti.
    pub fn trancher(&mut self, i: usize, appliquee: bool) -> Option<Proposee> {
        (i < self.propositions.len()).then(|| {
            let p = self.propositions.remove(i);
            self.envoyer(
                &p.plugin,
                Event::Decision {
                    id: p.p.id.clone(),
                    appliquee,
                },
            );
            p
        })
    }

    pub fn activer(&mut self, id: &str, on: bool) {
        let Some(builtin) = self
            .registre
            .plugins
            .iter()
            .find(|p| p.id == id)
            .map(Found::builtin)
        else {
            return;
        };
        self.registre.set_enabled(id, builtin, on);
        if let Some(f) = &self.fichier
            && let Err(e) = self.registre.grants.save(f)
        {
            eprintln!("hyprdesk-note : {} : {e}", f.display());
        }
        self.synchroniser();
    }

    /// Relit les dossiers (un plugin ajouté ou modifié).
    pub fn relire(&mut self) {
        if self.envoi.is_none() {
            return;
        }
        let grants = std::mem::take(&mut self.registre.grants);
        self.registre = Registry::scan(&registry::dirs(), grants, self.fr);
        self.synchroniser();
    }

    /// Dossier des plugins de la personne, créé, avec les annotations de
    /// l'API à côté.
    pub fn dossier() -> std::io::Result<PathBuf> {
        let d = registry::dirs().remove(0);
        std::fs::create_dir_all(&d)?;
        std::fs::write(d.join("hyprnote.meta.lua"), hyprnote_plugin::META)?;
        Ok(d)
    }

    pub fn erreur_de(&self, p: &Found) -> Option<String> {
        p.manifest
            .as_ref()
            .err()
            .cloned()
            .or_else(|| self.panneaux.get(&p.id).and_then(|x| x.erreur.clone()))
    }
}

/// `Ctrl+Shift+L` → `ctrl+shift+l` : modificateurs dans un ordre fixe.
pub fn normaliser(k: &str) -> String {
    let parts: Vec<String> = k.split('+').map(|p| p.trim().to_lowercase()).collect();
    let mut out: Vec<String> = ["ctrl", "alt", "shift", "super"]
        .into_iter()
        .filter(|m| parts.iter().any(|p| p == m))
        .map(String::from)
        .collect();
    if let Some(touche) = parts
        .iter()
        .find(|p| !["ctrl", "alt", "shift", "super"].contains(&p.as_str()))
    {
        out.push(touche.clone());
    }
    out.join("+")
}

/// Appels des plugins, dans l'ordre.
pub fn appels() -> impl Stream<Item = Message> {
    stream::channel(16, async |mut out| {
        let Some(mut rx) = APPELS.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        while let Some(c) = rx.next().await {
            if out.send(Message::Plugin(Box::new(c))).await.is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raccourcis_normalises() {
        assert_eq!(normaliser("Shift+Ctrl+L"), "ctrl+shift+l");
        assert_eq!(normaliser("ctrl+alt+c"), "ctrl+alt+c");
    }
}
