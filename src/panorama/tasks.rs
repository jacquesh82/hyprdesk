//! Gestionnaire des tâches du Panorama (MLG-172) : les programmes en cours,
//! triés sur la mesure de la tuile touchée (CPU, mémoire, GPU, VRAM,
//! disque).
//!
//! Le relevé vit dans la bibliothèque de HyprPerf
//! (`crates/hyprdesk-perfmon`, module `processus`) : le Panorama et la
//! fenêtre HyprPerf lisent le même code. Le volet du Panorama reste la
//! liste rapide ; « Ouvrir HyprPerf » ouvre le gestionnaire complet.

pub use hyprdesk_perfmon::processus::{Proc, Sampler, sample, sort, sort_key, terminate};
