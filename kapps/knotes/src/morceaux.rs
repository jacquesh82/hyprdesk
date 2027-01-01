//! Gros fichiers modifiés (MLG-712) : une table de morceaux au-dessus du
//! fichier lu par [`gros::Lecteur`].
//!
//! - Le fichier ne change pas tant qu'on n'enregistre pas. Chaque
//!   modification est une **retouche** : des octets du fichier
//!   (`os..oe`, qui couvrent les segments `a..=b`) remplacés par un texte
//!   gardé en mémoire. Le document montré est le fichier, retouches
//!   appliquées : numéros de segment, de ligne et décalages en tiennent
//!   compte.
//! - Les retouches sont triées et ne se touchent jamais : deux voisines
//!   sans octet du fichier entre elles se fondent en une.
//! - Annuler et refaire reprennent la liste d'avant ; les textes sont
//!   partagés, rien n'est copié.
//! - Enregistrer écrit le document en flux dans un fichier temporaire du
//!   même dossier, puis le renomme par-dessus : jamais de fichier à moitié
//!   écrit. La place libre est vérifiée avant, et le fichier ne doit pas
//!   avoir changé depuis son ouverture.

use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::depot::TAILLE_MAX;
use crate::gros::{BLOC, Change, Index, Lecteur, Segment, fin_segment, texte_du_segment};

/// Tout le texte des retouches en attente : au-delà, il faut enregistrer.
pub const RETOUCHES_MAX: usize = 256 << 20;

/// Des octets du fichier remplacés par un texte.
#[derive(Debug, Clone)]
pub struct Retouche {
    /// Segments du fichier qu'elle remplace (bornes incluses).
    pub a: u64,
    pub b: u64,
    /// Octets du fichier qu'elle remplace.
    pub os: u64,
    pub oe: u64,
    /// Ce qui s'écrira à leur place.
    pub texte: Arc<[u8]>,
    /// Le texte en segments, numéros, lignes et décalages relatifs.
    vue: Arc<Vec<Segment>>,
    /// Ligne du segment `a`, et s'il continue une ligne.
    ligne_a: u64,
    suite_a: bool,
    /// Sauts de ligne remplacés, et mis à leur place.
    sauts_avant: u64,
    sauts: u64,
    /// Le segment `b + 1` du fichier continue la ligne de `b`.
    suivi: bool,
}

impl Retouche {
    fn d_segments(&self) -> i64 {
        self.vue.len() as i64 - (self.b - self.a + 1) as i64
    }
    fn d_lignes(&self) -> i64 {
        self.sauts as i64 - self.sauts_avant as i64
    }
    fn d_octets(&self) -> i64 {
        self.texte.len() as i64 - (self.oe - self.os) as i64
    }
    /// La ligne continue-t-elle après elle ?
    fn suite_apres(&self) -> bool {
        if self.texte.is_empty() {
            self.suite_a
        } else {
            !self.texte.ends_with(b"\n")
        }
    }
    /// Le segment du fichier qui la suit, vu depuis le document : il
    /// commence après elle (elle a pu prendre la fin d'un caractère coupé),
    /// et commence une ligne si elle finit par un saut.
    fn recaler(&self, x: &mut Segment) {
        if x.numero != self.b + 1 {
            return;
        }
        if x.decalage < self.oe {
            let d = (self.oe - x.decalage) as usize;
            x.longueur = x.longueur.saturating_sub(d);
            x.decalage = self.oe;
        }
        if self.suivi {
            x.suite = self.suite_apres();
        }
    }
}

/// Le texte d'une retouche, découpé comme le lecteur découpe le fichier.
/// `suivi` : le fichier continue la ligne juste après elle.
fn decouper(t: &[u8], suite_a: bool, suivi: bool) -> Vec<Segment> {
    let mut v = Vec::new();
    let (mut d, mut ligne, mut suite) = (0usize, 0u64, suite_a);
    while d < t.len() {
        let Some((fin, saut)) = fin_segment(t, d, true) else {
            break;
        };
        v.push(Segment {
            numero: v.len() as u64,
            decalage: d as u64,
            longueur: fin - d,
            ligne,
            suite,
            texte: texte_du_segment(t, d, fin, suite),
            modifie: true,
        });
        d = fin + usize::from(saut);
        if saut {
            ligne += 1;
        }
        suite = !saut;
    }
    // Finie par un saut, ou lignes entières effacées, devant une ligne du
    // fichier : la ligne vide se montre. Devant la suite d'une ligne, c'est
    // elle qui commence.
    if !suivi && (t.ends_with(b"\n") || (t.is_empty() && !suite_a)) {
        v.push(Segment {
            numero: v.len() as u64,
            decalage: t.len() as u64,
            longueur: 0,
            ligne,
            suite: false,
            texte: String::new(),
            modifie: true,
        });
    }
    v
}

/// Ce qui empêche de modifier un passage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refus {
    /// Plus que l'éditeur ne tient (`depot::TAILLE_MAX`).
    TropGros,
    /// Des octets qui ne sont pas de l'UTF-8 : les montrer les abîmerait.
    PasUtf8,
    /// Trop de retouches en attente (`RETOUCHES_MAX`).
    Plein,
    Change,
}

impl From<Change> for Refus {
    fn from(_: Change) -> Refus {
        Refus::Change
    }
}

/// Un passage à modifier : segments `va..=vb` du document, octets
/// `vs..ve`, et leur texte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    pub va: u64,
    pub vb: u64,
    pub vs: u64,
    pub ve: u64,
    /// Ligne (depuis 0) où il commence.
    pub ligne: u64,
    pub texte: String,
}

/// Un morceau du document : des octets du fichier, ou le texte d'une
/// retouche, avec son décalage dans le document.
#[derive(Debug, Clone, Copy)]
enum Morceau {
    Fichier { o: u64, n: u64, v: u64 },
    Retouche { i: usize, v: u64 },
}

/// Où se trouve un segment du document.
enum Lieu {
    /// Segment `s` du fichier.
    Fichier(u64),
    /// Dans la retouche `i`.
    Retouche(usize),
}

#[derive(Clone)]
pub struct Document {
    pub lecteur: Arc<Lecteur>,
    retouches: Vec<Retouche>,
    passe: Vec<Vec<Retouche>>,
    futur: Vec<Vec<Retouche>>,
}

impl Document {
    pub fn ouvrir(chemin: &Path) -> io::Result<Document> {
        Ok(Document::de(Arc::new(Lecteur::ouvrir(chemin)?)))
    }

    pub fn de(lecteur: Arc<Lecteur>) -> Document {
        Document {
            lecteur,
            retouches: Vec::new(),
            passe: Vec::new(),
            futur: Vec::new(),
        }
    }

    /// Le document tel qu'il est, sans l'historique (pour un fil).
    pub fn instantane(&self) -> Document {
        Document {
            lecteur: self.lecteur.clone(),
            retouches: self.retouches.clone(),
            passe: Vec::new(),
            futur: Vec::new(),
        }
    }

    /// Des modifications attendent d'être enregistrées.
    pub fn modifie(&self) -> bool {
        !self.retouches.is_empty()
    }

    pub fn retouches(&self) -> usize {
        self.retouches.len()
    }

    pub fn peut_annuler(&self) -> bool {
        !self.passe.is_empty()
    }

    pub fn peut_refaire(&self) -> bool {
        !self.futur.is_empty()
    }

    /// L'index du fichier, compté comme le document.
    pub fn etat(&self) -> Index {
        let mut e = self.lecteur.etat();
        let (s, l) = self.retouches.iter().fold((0i64, 0i64), |(s, l), r| {
            (s + r.d_segments(), l + r.d_lignes())
        });
        e.segments = (e.segments as i64 + s).max(0) as u64;
        e.lignes = (e.lignes as i64 + l).max(0) as u64;
        e
    }

    /// Taille du document, en octets.
    pub fn taille(&self) -> u64 {
        let d: i64 = self.retouches.iter().map(Retouche::d_octets).sum();
        (self.lecteur.taille as i64 + d).max(0) as u64
    }

    fn morceaux(&self) -> Vec<Morceau> {
        let mut v = Vec::with_capacity(self.retouches.len() * 2 + 1);
        let (mut o, mut vd) = (0u64, 0u64);
        for (i, r) in self.retouches.iter().enumerate() {
            if r.os > o {
                v.push(Morceau::Fichier {
                    o,
                    n: r.os - o,
                    v: vd,
                });
                vd += r.os - o;
            }
            v.push(Morceau::Retouche { i, v: vd });
            vd += r.texte.len() as u64;
            o = r.oe;
        }
        if self.lecteur.taille > o {
            v.push(Morceau::Fichier {
                o,
                n: self.lecteur.taille - o,
                v: vd,
            });
        }
        v
    }

    fn longueur(&self, m: Morceau) -> u64 {
        match m {
            Morceau::Fichier { n, .. } => n,
            Morceau::Retouche { i, .. } => self.retouches[i].texte.len() as u64,
        }
    }

    fn debut(m: Morceau) -> u64 {
        match m {
            Morceau::Fichier { v, .. } | Morceau::Retouche { v, .. } => v,
        }
    }

    /// Où est le segment `v` du document.
    fn situer(&self, v: u64) -> Lieu {
        let mut ds = 0i64;
        for (i, r) in self.retouches.iter().enumerate() {
            let va = (r.a as i64 + ds) as u64;
            if v < va {
                return Lieu::Fichier((v as i64 - ds) as u64);
            }
            if v < va + r.vue.len() as u64 {
                return Lieu::Retouche(i);
            }
            ds += r.d_segments();
        }
        Lieu::Fichier((v as i64 - ds) as u64)
    }

    /// `n` segments du document à partir de `premier` (moins en fin, ou si
    /// l'index n'y est pas encore).
    pub fn segments(&self, premier: u64, n: usize) -> Result<Vec<Segment>, Change> {
        let mut out: Vec<Segment> = Vec::with_capacity(n);
        let mut v = premier;
        let (mut ds, mut dl, mut db) = (0i64, 0i64, 0i64);
        let decaler = |x: i64, d: i64| (x + d).max(0) as u64;
        let mut avant: Option<&Retouche> = None;
        for r in &self.retouches {
            if out.len() >= n {
                return Ok(out);
            }
            let va = decaler(r.a as i64, ds);
            if v < va {
                let s = decaler(v as i64, -ds);
                let k = ((r.a - s) as usize).min(n - out.len());
                let lus = self.lecteur.segments(s, k)?;
                let eu = lus.len();
                out.extend(lus.into_iter().map(|mut x| {
                    if let Some(p) = avant {
                        p.recaler(&mut x);
                    }
                    x.numero = decaler(x.numero as i64, ds);
                    x.ligne = decaler(x.ligne as i64, dl);
                    x.decalage = decaler(x.decalage as i64, db);
                    x
                }));
                v += eu as u64;
                if eu < k {
                    return Ok(out);
                }
            }
            let k = r.vue.len() as u64;
            if v >= va && v < va + k {
                for x in &r.vue[(v - va) as usize..] {
                    if out.len() >= n {
                        return Ok(out);
                    }
                    let mut x = x.clone();
                    x.numero += va;
                    x.ligne += decaler(r.ligne_a as i64, dl);
                    x.decalage += decaler(r.os as i64, db);
                    out.push(x);
                    v += 1;
                }
            }
            ds += r.d_segments();
            dl += r.d_lignes();
            db += r.d_octets();
            avant = Some(r);
        }
        if out.len() < n {
            let s = decaler(v as i64, -ds);
            out.extend(
                self.lecteur
                    .segments(s, n - out.len())?
                    .into_iter()
                    .map(|mut x| {
                        if let Some(p) = avant {
                            p.recaler(&mut x);
                        }
                        x.numero = decaler(x.numero as i64, ds);
                        x.ligne = decaler(x.ligne as i64, dl);
                        x.decalage = decaler(x.decalage as i64, db);
                        x
                    }),
            );
        }
        Ok(out)
    }

    /// Le segment du document qui contient l'octet `o` du document.
    pub fn segment_de(&self, o: u64) -> Result<Option<u64>, Change> {
        let (mut ds, mut db) = (0i64, 0i64);
        for r in &self.retouches {
            let vs = (r.os as i64 + db) as u64;
            let va = (r.a as i64 + ds) as u64;
            if o < vs {
                return Ok(self
                    .lecteur
                    .segment_de((o as i64 - db) as u64)?
                    .map(|s| ((s.min(r.a.saturating_sub(1))) as i64 + ds) as u64));
            }
            if o < vs + r.texte.len() as u64 || r.texte.is_empty() && o == vs {
                let rel = o - vs;
                let fin = |k: usize| {
                    r.vue
                        .get(k + 1)
                        .map_or(r.texte.len() as u64, |x| x.decalage)
                };
                let k = (0..r.vue.len())
                    .find(|&k| rel < fin(k))
                    .unwrap_or(r.vue.len().saturating_sub(1));
                return Ok(Some(va + k as u64));
            }
            ds += r.d_segments();
            db += r.d_octets();
        }
        Ok(self
            .lecteur
            .segment_de((o as i64 - db).max(0) as u64)?
            .map(|s| (s as i64 + ds) as u64))
    }

    /// Le premier segment de la ligne `l` (depuis 0) du document.
    pub fn segment_de_ligne(&self, l: u64) -> Result<Option<u64>, Change> {
        let (mut ds, mut dl) = (0i64, 0i64);
        for r in &self.retouches {
            let la = (r.ligne_a as i64 + dl) as u64;
            let va = (r.a as i64 + ds) as u64;
            // La ligne commence dans le fichier, avant la retouche.
            if l < la || (l == la && r.suite_a) {
                return Ok(self
                    .lecteur
                    .segment_de_ligne((l as i64 - dl) as u64)?
                    .map(|s| (s as i64 + ds) as u64));
            }
            if l <= la + r.sauts {
                // Pas dans son texte : la ligne commence juste après elle.
                let k = r
                    .vue
                    .iter()
                    .position(|x| x.ligne == l - la && !x.suite)
                    .unwrap_or(r.vue.len());
                return Ok(Some(va + k as u64));
            }
            ds += r.d_segments();
            dl += r.d_lignes();
        }
        Ok(self
            .lecteur
            .segment_de_ligne((l as i64 - dl).max(0) as u64)?
            .map(|s| (s as i64 + ds) as u64))
    }

    /// Le texte des segments `de..=a`, lignes rejointes, au plus `max`
    /// octets. `None` : plus long que `max`.
    pub fn texte(&self, de: u64, a: u64, max: usize) -> Result<Option<String>, Change> {
        let mut s = String::new();
        let mut n = de;
        while n <= a {
            let v = self.segments(n, ((a - n + 1) as usize).min(4096))?;
            if v.is_empty() {
                break;
            }
            for seg in &v {
                if seg.numero > a {
                    break;
                }
                if seg.numero > de && !seg.suite {
                    s.push('\n');
                }
                s.push_str(&seg.texte);
                if s.len() > max {
                    return Ok(None);
                }
            }
            n = v.last().map_or(a + 1, |x| x.numero + 1);
        }
        Ok(Some(s))
    }

    /// Les octets `de..a` du document.
    pub fn octets(&self, de: u64, a: u64) -> Result<Vec<u8>, Change> {
        let mut out = Vec::with_capacity((a.saturating_sub(de)) as usize);
        for m in self.morceaux() {
            let (v0, n) = (Self::debut(m), self.longueur(m));
            if v0 + n <= de || v0 >= a {
                continue;
            }
            let (x, y) = (de.max(v0) - v0, a.min(v0 + n) - v0);
            match m {
                Morceau::Fichier { o, .. } => {
                    let deja = out.len();
                    out.resize(deja + (y - x) as usize, 0);
                    let lus = self.lecteur.lire_a(&mut out[deja..], o + x)?;
                    if lus < (y - x) as usize {
                        return Err(Change);
                    }
                }
                Morceau::Retouche { i, .. } => {
                    out.extend_from_slice(&self.retouches[i].texte[x as usize..y as usize]);
                }
            }
        }
        Ok(out)
    }

    /// Cherche `motif` (casse ASCII ignorée) dans le document, à partir de
    /// l'octet `depuis`, vers la fin ou (`avant`) vers le début. Une
    /// occurrence à cheval entre le fichier et une retouche n'est pas vue.
    pub fn chercher(
        &self,
        motif: &str,
        depuis: u64,
        avant: bool,
        arret: &AtomicBool,
    ) -> Result<Option<u64>, Change> {
        if self.retouches.is_empty() {
            return self.lecteur.chercher(motif, depuis, avant, arret);
        }
        let m: Vec<u8> = motif.bytes().map(|b| b.to_ascii_lowercase()).collect();
        if m.is_empty() {
            return Ok(None);
        }
        let mut morceaux = self.morceaux();
        if avant {
            morceaux.reverse();
        }
        for mc in morceaux {
            let (v0, n) = (Self::debut(mc), self.longueur(mc));
            if (!avant && v0 + n <= depuis) || (avant && v0 >= depuis) {
                continue;
            }
            let trouve = match mc {
                Morceau::Fichier { o, n, v } => self
                    .lecteur
                    .chercher_entre(&m, o, o + n, (depuis.max(v) - v).min(n) + o, avant, arret)?
                    .map(|x| x - o + v),
                Morceau::Retouche { i, v } => {
                    let t = self.retouches[i].texte.to_ascii_lowercase();
                    let finder = memchr::memmem::Finder::new(&m);
                    let rel = (depuis.max(v) - v).min(t.len() as u64) as usize;
                    if avant {
                        finder
                            .find_iter(&t)
                            .take_while(|&x| x < rel)
                            .last()
                            .map(|x| v + x as u64)
                    } else {
                        finder.find(&t[rel..]).map(|x| v + (rel + x) as u64)
                    }
                }
            };
            if trouve.is_some() {
                return Ok(trouve);
            }
            if arret.load(Ordering::Relaxed) {
                return Ok(None);
            }
        }
        Ok(None)
    }

    /// Le passage des segments `va..=vb`, pour l'éditer : il commence et
    /// finit sur des caractères entiers, sans le `\r` d'une fin de ligne.
    pub fn passage(&self, va: u64, vb: u64) -> Result<Passage, Refus> {
        let sa = self.segments(va, 1)?.pop().ok_or(Change)?;
        let mut fin = self.segments(vb, 2)?;
        let suivant_suite = fin.get(1).map(|x| x.suite);
        let sb = fin.drain(..).next().ok_or(Change)?;
        let suite_car = |b: u8| b & 0xC0 == 0x80;
        let mut vs = sa.decalage;
        if sa.suite {
            let t = self.octets(vs, vs + 3)?;
            vs += t.iter().take_while(|b| suite_car(**b)).count() as u64;
        }
        let mut ve = sb.decalage + sb.longueur as u64;
        let t = self.octets(ve, ve + 3)?;
        ve += t.iter().take_while(|b| suite_car(**b)).count() as u64;
        let ve = ve.max(vs);
        if ve - vs > TAILLE_MAX {
            return Err(Refus::TropGros);
        }
        let mut b = self.octets(vs, ve)?;
        // Fin de ligne : le `\r` d'un `\r\n` reste au fichier.
        let fin_de_ligne = suivant_suite != Some(true);
        let ve = if fin_de_ligne && b.last() == Some(&b'\r') {
            b.pop();
            ve - 1
        } else {
            ve
        };
        let texte = String::from_utf8(b).map_err(|_| Refus::PasUtf8)?;
        Ok(Passage {
            va,
            vb,
            vs,
            ve,
            ligne: sa.ligne,
            texte,
        })
    }

    /// Remplace le passage par `nouveau`. Rend faux si rien n'a changé.
    pub fn remplacer(&mut self, p: &Passage, nouveau: &[u8]) -> Result<bool, Refus> {
        if p.texte.as_bytes() == nouveau {
            return Ok(false);
        }
        let attente: usize = self.retouches.iter().map(|r| r.texte.len()).sum();
        if attente + nouveau.len() > RETOUCHES_MAX {
            return Err(Refus::Plein);
        }
        let morceaux = self.morceaux();
        // Octets du fichier couverts, et ce qui reste des retouches
        // entamées.
        let dans = |x: u64, fin: bool| {
            morceaux.iter().copied().find(|&m| {
                let (v0, n) = (Self::debut(m), self.longueur(m));
                if fin {
                    v0 < x && x <= v0 + n
                } else {
                    v0 <= x && x < v0 + n
                }
            })
        };
        // Retouches entamées : leurs bouts gardés sont pris ici.
        let mut entamees = Vec::new();
        let (mut os, mut texte) = match dans(p.vs, false) {
            Some(Morceau::Retouche { i, v }) => {
                entamees.push(i);
                let r = &self.retouches[i];
                (r.os, r.texte[..(p.vs - v) as usize].to_vec())
            }
            Some(Morceau::Fichier { o, v, .. }) => (o + p.vs - v, Vec::new()),
            None => (self.lecteur.taille, Vec::new()),
        };
        texte.extend_from_slice(nouveau);
        let (mut oe, suite) = match (p.ve == p.vs, dans(p.ve, true)) {
            (true, _) => match dans(p.vs, false) {
                Some(Morceau::Retouche { i, v }) => {
                    entamees.push(i);
                    let r = &self.retouches[i];
                    (r.oe, r.texte[(p.vs - v) as usize..].to_vec())
                }
                _ => (os, Vec::new()),
            },
            (false, Some(Morceau::Retouche { i, v })) => {
                entamees.push(i);
                let r = &self.retouches[i];
                (r.oe, r.texte[(p.ve - v) as usize..].to_vec())
            }
            (false, Some(Morceau::Fichier { o, v, .. })) => (o + p.ve - v, Vec::new()),
            (false, None) => (self.lecteur.taille, Vec::new()),
        };
        texte.extend_from_slice(&suite);
        // Segments du fichier couverts.
        let segment = |v: u64| match self.situer(v) {
            Lieu::Fichier(s) => (s, s),
            Lieu::Retouche(i) => (self.retouches[i].a, self.retouches[i].b),
        };
        let (mut a, mut b) = (segment(p.va).0, segment(p.vb).1);
        // Les retouches couvertes ou touchées se fondent dans la nouvelle.
        let mut garde = Vec::with_capacity(self.retouches.len() + 1);
        let mut avant: Vec<u8> = Vec::new();
        let mut apres: Vec<u8> = Vec::new();
        let debuts: Vec<u64> = morceaux
            .iter()
            .filter_map(|m| match *m {
                Morceau::Retouche { v, .. } => Some(v),
                Morceau::Fichier { .. } => None,
            })
            .collect();
        for (i, (r, &rv)) in self.retouches.iter().zip(&debuts).enumerate() {
            let rfin = rv + r.texte.len() as u64;
            if r.oe < os || r.os > oe {
                garde.push(r.clone());
            } else if entamees.contains(&i) {
                a = a.min(r.a);
                b = b.max(r.b);
            } else if rfin <= p.vs {
                // Juste avant, sans octet du fichier entre les deux.
                avant = r.texte.to_vec();
                os = os.min(r.os);
                a = a.min(r.a);
            } else if rv >= p.ve {
                apres = r.texte.to_vec();
                oe = oe.max(r.oe);
                b = b.max(r.b);
            } else {
                // Couverte : ses bouts gardés sont déjà dans `texte`.
                a = a.min(r.a);
                b = b.max(r.b);
            }
        }
        if !avant.is_empty() || !apres.is_empty() {
            avant.extend_from_slice(&texte);
            avant.extend_from_slice(&apres);
            texte = avant;
        }
        let premier = self.lecteur.segments(a, 1)?.pop().ok_or(Change)?;
        let origine = if oe - os <= (TAILLE_MAX * 4) {
            Some(self.lecteur_octets(os, oe)?)
        } else {
            None
        };
        let sauts_avant = match &origine {
            Some(o) => memchr::memchr_iter(b'\n', o).count() as u64,
            None => {
                let fin = self.lecteur.segments(b, 1)?.pop().ok_or(Change)?;
                fin.ligne - premier.ligne
            }
        };
        self.passe.push(self.retouches.clone());
        self.futur.clear();
        if origine.as_deref() != Some(texte.as_slice()) {
            let suivi = self
                .lecteur
                .segments(b + 1, 1)?
                .first()
                .is_some_and(|x| x.suite);
            let vue = decouper(&texte, premier.suite, suivi);
            let r = Retouche {
                a,
                b,
                os,
                oe,
                sauts: memchr::memchr_iter(b'\n', &texte).count() as u64,
                texte: texte.into(),
                vue: Arc::new(vue),
                ligne_a: premier.ligne,
                suite_a: premier.suite,
                sauts_avant,
                suivi,
            };
            let k = garde.partition_point(|x| x.os < r.os);
            garde.insert(k, r);
        }
        self.retouches = garde;
        Ok(true)
    }

    fn lecteur_octets(&self, de: u64, a: u64) -> Result<Vec<u8>, Change> {
        let mut b = vec![0u8; (a - de) as usize];
        let n = self.lecteur.lire_a(&mut b, de)?;
        if n < b.len() {
            return Err(Change);
        }
        Ok(b)
    }

    pub fn annuler(&mut self) -> bool {
        match self.passe.pop() {
            Some(r) => {
                self.futur.push(std::mem::replace(&mut self.retouches, r));
                true
            }
            None => false,
        }
    }

    pub fn refaire(&mut self) -> bool {
        match self.futur.pop() {
            Some(r) => {
                self.passe.push(std::mem::replace(&mut self.retouches, r));
                true
            }
            None => false,
        }
    }

    /// Écrit le document à la place du fichier : en flux vers un fichier
    /// temporaire du même dossier, puis renommé. `ecrits` avance pendant
    /// l'écriture ; `arret` l'interrompt (le fichier reste intact).
    pub fn enregistrer(&self, ecrits: &AtomicU64, arret: &AtomicBool) -> io::Result<()> {
        let cible = std::fs::canonicalize(&self.lecteur.chemin)?;
        let change = || io::Error::other("le fichier a changé sur le disque");
        if self.lecteur.change() {
            return Err(change());
        }
        let dossier = cible
            .parent()
            .ok_or_else(|| io::Error::other("pas de dossier"))?;
        let total = self.taille();
        if let Some(libre) = place_libre(dossier)
            && libre < total + (1 << 20)
        {
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                format!("{total} octets à écrire, {libre} libres"),
            ));
        }
        let mut tmp = tempfile::Builder::new()
            .prefix(".hyprnote-")
            .tempfile_in(dossier)?;
        {
            let mut w = io::BufWriter::with_capacity(BLOC, tmp.as_file_mut());
            let mut b = vec![0u8; BLOC];
            for m in self.morceaux() {
                if arret.load(Ordering::Relaxed) {
                    return Err(io::Error::from(io::ErrorKind::Interrupted));
                }
                match m {
                    Morceau::Fichier { o, n, .. } => {
                        let mut x = 0;
                        while x < n {
                            if arret.load(Ordering::Relaxed) {
                                return Err(io::Error::from(io::ErrorKind::Interrupted));
                            }
                            let k = ((n - x) as usize).min(BLOC);
                            let lus = self
                                .lecteur
                                .lire_a(&mut b[..k], o + x)
                                .map_err(|_| change())?;
                            if lus < k {
                                return Err(change());
                            }
                            w.write_all(&b[..k])?;
                            x += k as u64;
                            ecrits.fetch_add(k as u64, Ordering::Relaxed);
                        }
                    }
                    Morceau::Retouche { i, .. } => {
                        let t = &self.retouches[i].texte;
                        w.write_all(t)?;
                        ecrits.fetch_add(t.len() as u64, Ordering::Relaxed);
                    }
                }
            }
            w.flush()?;
        }
        tmp.as_file()
            .set_permissions(std::fs::metadata(&cible)?.permissions())?;
        tmp.as_file().sync_all()?;
        // Changé pendant l'écriture : ne rien écraser.
        if self.lecteur.change() {
            return Err(change());
        }
        tmp.persist(&cible).map_err(|e| e.error)?;
        Ok(())
    }
}

/// Octets libres pour un utilisateur ordinaire dans ce dossier.
fn place_libre(dossier: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dossier.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY : chemin terminé par un nul, structure à nous.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn fichier(contenu: &[u8]) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(contenu).unwrap();
        f.flush().unwrap();
        f
    }

    fn ouvrir(f: &tempfile::NamedTempFile) -> Document {
        let d = Document::ouvrir(f.path()).unwrap();
        for _ in 0..1000 {
            if d.lecteur.etat().fini {
                return d;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("index jamais fini");
    }

    /// Le document se lit comme `attendu` : octets, segments recollés,
    /// lignes, et chaque ligne retrouvée par son numéro.
    fn verifier(d: &Document, attendu: &str) {
        assert_eq!(d.taille(), attendu.len() as u64);
        assert_eq!(d.octets(0, d.taille()).unwrap(), attendu.as_bytes());
        let e = d.etat();
        let tout = d.segments(0, e.segments as usize + 5).unwrap();
        assert_eq!(tout.len() as u64, e.segments, "segments comptés");
        let mut recolle = String::new();
        for (k, s) in tout.iter().enumerate() {
            assert_eq!(s.numero, k as u64);
            if k > 0 && !s.suite {
                recolle.push('\n');
            }
            recolle.push_str(&s.texte);
        }
        let lignes: Vec<&str> = attendu
            .strip_suffix('\n')
            .unwrap_or(attendu)
            .split('\n')
            .collect();
        assert_eq!(recolle, lignes.join("\n"));
        assert_eq!(e.lignes, lignes.len() as u64, "lignes comptées");
        // Numéros de ligne et décalages suivent le document.
        let mut ligne = 0;
        for (k, s) in tout.iter().enumerate() {
            if k > 0 && !s.suite {
                ligne += 1;
            }
            assert_eq!(s.ligne, ligne, "ligne du segment {k}");
            let proche = |j: usize| tout.get(j).is_some_and(|x| x.modifie);
            let voir = k % 23 == 0 || proche(k) || (k > 0 && proche(k - 1));
            if !s.suite && voir {
                assert_eq!(d.segment_de_ligne(ligne).unwrap(), Some(k as u64));
                let o = attendu
                    .split_inclusive('\n')
                    .take(ligne as usize)
                    .map(str::len)
                    .sum::<usize>() as u64;
                assert_eq!(s.decalage, o, "décalage de la ligne {ligne}");
                assert_eq!(
                    d.segment_de(o).unwrap(),
                    Some(k as u64),
                    "segment_de({o}) ; autour : {:?} ; retouches : {:?}",
                    &tout[k.saturating_sub(1)..(k + 2).min(tout.len())],
                    d.retouches
                        .iter()
                        .map(|r| (r.a, r.b, r.os, r.oe, r.texte.len(), r.vue.len()))
                        .collect::<Vec<_>>()
                );
            }
        }
    }

    /// Un générateur sans dépendance.
    struct Hasard(u64);
    impl Hasard {
        fn n(&mut self, max: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) % max.max(1)
        }
        fn texte(&mut self) -> String {
            let mut t = String::new();
            for _ in 0..self.n(6) {
                match self.n(5) {
                    0 => t.push('\n'),
                    1 => t.push('é'),
                    2 => t.push_str(&"ab".repeat(self.n(1500) as usize)),
                    _ => t.push_str("mot "),
                }
            }
            t
        }
    }

    #[test]
    fn modifications_au_hasard() {
        // Plus de graines : HYPRNOTE_GRAINES=1-40 cargo test …
        let graines = std::env::var("HYPRNOTE_GRAINES")
            .ok()
            .and_then(|g| {
                let (a, b) = g.split_once('-')?;
                Some(a.parse::<u64>().ok()?..=b.parse::<u64>().ok()?)
            })
            .unwrap_or(7..=7);
        for g in graines {
            au_hasard(g);
        }
    }

    fn au_hasard(graine: u64) {
        let mut attendu = String::new();
        for i in 0..400 {
            attendu.push_str(&format!("ligne {i} "));
            if i % 37 == 0 {
                attendu.push_str(&"é".repeat(3000));
            }
            attendu.push('\n');
        }
        attendu.push_str("fin\n");
        let f = fichier(attendu.as_bytes());
        let mut d = ouvrir(&f);
        verifier(&d, &attendu);
        let mut h = Hasard(graine);
        let mut historique = vec![attendu.clone()];
        // Ce qu'« refaire » rétablirait, le plus ancien d'abord.
        let mut defait: Vec<String> = Vec::new();
        for tour in 0..120 {
            let n = d.etat().segments;
            // Jamais le dernier segment : la ligne vide d'après un saut
            // final n'existe pas dans le fichier.
            let va = h.n(n - 1);
            let vb = (va + h.n(4)).min(n - 2);
            let p = d.passage(va, vb).unwrap();
            assert_eq!(
                p.texte.as_bytes(),
                &attendu.as_bytes()[p.vs as usize..p.ve as usize],
                "graine {graine}, tour {tour} : passage"
            );
            let nouveau = h.texte();
            if !d.remplacer(&p, nouveau.as_bytes()).unwrap() {
                continue;
            }
            defait.clear();
            attendu.replace_range(p.vs as usize..p.ve as usize, &nouveau);
            verifier(&d, &attendu);
            historique.push(attendu.clone());
            if h.n(10) == 0 {
                assert!(d.annuler());
                defait.extend(historique.pop());
                attendu = historique.last().unwrap().clone();
                verifier(&d, &attendu);
            }
        }
        // Tout annuler revient au fichier, tout refaire à la fin.
        let fin = defait.first().unwrap_or(&attendu).clone();
        while d.annuler() {}
        verifier(&d, &historique[0]);
        assert!(!d.modifie());
        while d.refaire() {}
        verifier(&d, &fin);
        // Enregistré : le fichier est le document.
        let ecrits = AtomicU64::new(0);
        d.enregistrer(&ecrits, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read_to_string(f.path()).unwrap(), fin);
        assert_eq!(ecrits.load(Ordering::Relaxed), fin.len() as u64);
        verifier(&ouvrir(&f), &fin);
    }

    #[test]
    fn recherche_dans_les_retouches() {
        let t = "un\ndeux\ntrois\nquatre\n".repeat(1000);
        let f = fichier(t.as_bytes());
        let mut d = ouvrir(&f);
        let p = d.passage(2001, 2001).unwrap();
        assert_eq!(p.texte, "deux");
        d.remplacer(&p, "Aiguille".as_bytes()).unwrap();
        let a = AtomicBool::new(false);
        let o = d.chercher("aiguille", 0, false, &a).unwrap().unwrap();
        assert_eq!(d.segment_de(o).unwrap(), Some(2001));
        assert_eq!(d.chercher("aiguille", o + 1, false, &a).unwrap(), None);
        assert_eq!(
            d.chercher("aiguille", d.taille(), true, &a).unwrap(),
            Some(o)
        );
        // Après la retouche, le fichier : décalages du document.
        let q = d.chercher("quatre", o, false, &a).unwrap().unwrap();
        assert_eq!(&d.octets(q, q + 6).unwrap(), b"quatre");
        assert_eq!(d.segment_de(q).unwrap(), Some(2003));
    }

    #[test]
    fn crlf_et_refus() {
        let mut t = "a\r\nb\r\n".repeat(10);
        t.push('\u{FFFD}');
        let f = fichier(t.as_bytes());
        let mut d = ouvrir(&f);
        let p = d.passage(0, 1).unwrap();
        // Le \r final reste au fichier, celui du milieu vient avec.
        assert_eq!(p.texte, "a\r\nb");
        d.remplacer(&p, b"x\r\ny\r\nz").unwrap();
        d.enregistrer(&AtomicU64::new(0), &AtomicBool::new(false))
            .unwrap();
        let ecrit = std::fs::read(f.path()).unwrap();
        assert!(ecrit.starts_with(b"x\r\ny\r\nz\r\na\r\n"));
        // Des octets invalides : refusé.
        let g = fichier(b"ok\n\xff\xfe\n");
        let d = ouvrir(&g);
        assert_eq!(d.passage(1, 1), Err(Refus::PasUtf8));
        // Changé sur le disque : rien d'écrit.
        let h = fichier(b"un\ndeux\n");
        let mut d = ouvrir(&h);
        let p = d.passage(0, 0).unwrap();
        d.remplacer(&p, b"UN").unwrap();
        std::fs::write(h.path(), b"autre\n").unwrap();
        assert!(
            d.enregistrer(&AtomicU64::new(0), &AtomicBool::new(false))
                .is_err()
        );
        assert_eq!(std::fs::read(h.path()).unwrap(), b"autre\n");
    }
}
