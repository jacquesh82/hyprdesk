//! Gros fichiers en lecture (MLG-711) : au-delà de ce que l'éditeur
//! charge (`depot::TAILLE_MAX`), un fichier se lit par morceaux, jamais
//! en entier. Il peut dépasser la mémoire.
//!
//! - Le fichier est lu par `pread` (`FileExt::read_at`), pas projeté en
//!   mémoire : un fichier qui rétrécit pendant la lecture rend une lecture
//!   courte, pas un SIGBUS. Le cache de pages du noyau fait le reste.
//! - Une ligne se montre en **segments** d'au plus [`SEGMENT`] octets : un
//!   JSON minifié d'un gigaoctet sur une seule ligne reste lisible.
//! - Un index clairsemé (un point tous les [`PAS`] segments : décalage,
//!   numéro de ligne) se construit dans un fil, avec avancement ; on lit
//!   et on défile pendant ce temps.
//! - La recherche avance (ou recule) en flux, par blocs, sans index.
//!
//! Sans iced : l'application tient la fenêtre de segments à l'écran.

use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Octets d'une ligne montrés d'un tenant ; une ligne plus longue se coupe.
pub const SEGMENT: usize = 2048;
/// Un point d'index tous les `PAS` segments.
pub const PAS: u64 = 1024;
/// Taille des lectures du fil d'index et de la recherche.
pub(crate) const BLOC: usize = 1 << 20;

/// Un point d'index : où commence le segment `k * PAS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub decalage: u64,
    /// Numéro de la ligne (depuis 0) à laquelle il appartient.
    pub ligne: u64,
    /// Il continue une ligne commencée plus haut.
    pub suite: bool,
}

/// Ce que le fil d'index a vu.
#[derive(Debug, Clone, Default)]
pub struct Index {
    pub points: Vec<Point>,
    /// Segments comptés.
    pub segments: u64,
    /// Lignes comptées (une ligne finale sans saut compte).
    pub lignes: u64,
    /// Octets parcourus.
    pub lus: u64,
    pub fini: bool,
    pub erreur: Option<String>,
}

/// Un segment lu, prêt à montrer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub numero: u64,
    pub decalage: u64,
    /// Octets du segment dans le fichier (sans le saut de ligne).
    pub longueur: usize,
    pub ligne: u64,
    pub suite: bool,
    /// Le texte, en UTF-8 (octets invalides remplacés).
    pub texte: String,
    /// Il vient d'une modification pas encore enregistrée (MLG-712).
    pub modifie: bool,
}

/// Le fichier a changé (taille ou date) depuis son ouverture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change;

pub struct Lecteur {
    pub chemin: PathBuf,
    fichier: File,
    pub taille: u64,
    date: Option<SystemTime>,
    index: Arc<Mutex<Index>>,
    arret: Arc<AtomicBool>,
    /// Dernier segment lu : on repart de lui plutôt que du point d'index.
    curseur: Mutex<Option<(u64, Point)>>,
}

impl Drop for Lecteur {
    fn drop(&mut self) {
        self.arret.store(true, Ordering::Relaxed);
    }
}

/// Fin du segment qui commence en `debut` dans `b` (décalé de `base` dans
/// le fichier) : le saut de ligne s'il vient dans les `SEGMENT` octets, sinon
/// la coupe. `None` : `b` ne va pas assez loin pour le dire (et ce n'est pas
/// la fin du fichier).
pub(crate) fn fin_segment(b: &[u8], debut: usize, eof: bool) -> Option<(usize, bool)> {
    let borne = (debut + SEGMENT + 1).min(b.len());
    if let Some(n) = memchr::memchr(b'\n', &b[debut.min(borne)..borne]) {
        // (fin du segment, saut de ligne après)
        return Some((debut + n, true));
    }
    // Coupée : trois octets de plus en vue, pour finir le caractère coupé.
    if debut + SEGMENT + 3 < b.len() || (eof && debut + SEGMENT < b.len()) {
        return Some((debut + SEGMENT, false));
    }
    eof.then_some((b.len(), false))
}

impl Lecteur {
    /// Ouvre et lance l'index. Refuse ce qui n'est pas du texte (octet nul
    /// au début).
    pub fn ouvrir(chemin: &Path) -> io::Result<Lecteur> {
        let fichier = File::open(chemin)?;
        let meta = fichier.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("pas un fichier"));
        }
        let mut tete = vec![0; 8192];
        let n = fichier.read_at(&mut tete, 0)?;
        if tete[..n].contains(&0) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "pas du texte"));
        }
        let l = Lecteur {
            chemin: chemin.to_path_buf(),
            fichier,
            taille: meta.len(),
            date: meta.modified().ok(),
            index: Arc::new(Mutex::new(Index {
                points: vec![Point {
                    decalage: 0,
                    ligne: 0,
                    suite: false,
                }],
                ..Index::default()
            })),
            arret: Arc::new(AtomicBool::new(false)),
            curseur: Mutex::new(None),
        };
        let (f, index, arret, taille) = (
            l.fichier.try_clone()?,
            l.index.clone(),
            l.arret.clone(),
            l.taille,
        );
        std::thread::Builder::new()
            .name("hyprnote-index".into())
            .spawn(move || indexer(f, taille, &index, &arret))?;
        Ok(l)
    }

    /// L'index tel qu'il est (copie des compteurs, pas des points).
    pub fn etat(&self) -> Index {
        self.index
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone_sans_points()
    }

    /// Le fichier sur le disque est-il celui qu'on lit ?
    pub fn change(&self) -> bool {
        match std::fs::metadata(&self.chemin) {
            Ok(m) => m.len() != self.taille || m.modified().ok() != self.date,
            Err(_) => true,
        }
    }

    fn point(&self, numero: u64) -> Option<(u64, Point)> {
        let i = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let k = (numero / PAS) as usize;
        let k = k.min(i.points.len().saturating_sub(1));
        i.points.get(k).map(|p| (k as u64 * PAS, *p))
    }

    /// Lit `n` segments à partir du segment `premier` (moins en fin de
    /// fichier, ou si l'index n'y est pas encore).
    pub fn segments(&self, premier: u64, n: usize) -> Result<Vec<Segment>, Change> {
        if self.change() {
            return Err(Change);
        }
        // Plus loin que l'index : attendre qu'il y arrive plutôt que de
        // parcourir le fichier jusque-là (le fil de l'interface attendrait).
        {
            let i = self.index.lock().unwrap_or_else(|e| e.into_inner());
            if !i.fini && premier >= i.segments {
                return Ok(Vec::new());
            }
        }
        let Some((mut numero, mut p)) = self.point(premier) else {
            return Ok(Vec::new());
        };
        // Repartir du dernier segment lu, s'il est entre le point et le but.
        if let Some((c, q)) = *self.curseur.lock().unwrap_or_else(|e| e.into_inner())
            && c > numero
            && c <= premier
        {
            (numero, p) = (c, q);
        }
        let mut v = Vec::with_capacity(n);
        let mut tampon: Vec<u8> = Vec::new();
        let mut base = p.decalage;
        while v.len() < n && p.decalage < self.taille {
            let debut = (p.decalage - base) as usize;
            let Some((fin, saut)) =
                fin_segment(&tampon, debut, base + tampon.len() as u64 >= self.taille)
            else {
                // Lire plus loin : garder depuis le début du segment.
                tampon.drain(..debut);
                base = p.decalage;
                let deja = tampon.len();
                let voulu = (SEGMENT + 1).max(64 * 1024);
                tampon.resize(deja + voulu, 0);
                let lus = self.lire_a(&mut tampon[deja..], base + deja as u64)?;
                tampon.truncate(deja + lus);
                if lus == 0 {
                    // Plus court qu'annoncé : il a rétréci.
                    return Err(Change);
                }
                continue;
            };
            if numero >= premier {
                v.push(Segment {
                    numero,
                    decalage: p.decalage,
                    longueur: fin - debut,
                    ligne: p.ligne,
                    suite: p.suite,
                    texte: texte_du_segment(&tampon, debut, fin, p.suite),
                    modifie: false,
                });
            }
            let suivant = base + fin as u64 + u64::from(saut);
            p = Point {
                decalage: suivant,
                ligne: p.ligne + u64::from(saut),
                suite: !saut,
            };
            numero += 1;
            if numero <= premier || !v.is_empty() {
                *self.curseur.lock().unwrap_or_else(|e| e.into_inner()) = Some((numero, p));
            }
        }
        Ok(v)
    }

    pub(crate) fn lire_a(&self, b: &mut [u8], o: u64) -> Result<usize, Change> {
        let mut n = 0;
        while n < b.len() {
            match self.fichier.read_at(&mut b[n..], o + n as u64) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Err(Change),
            }
        }
        Ok(n)
    }

    /// Le segment qui contient l'octet `o` ; `None` si l'index n'y est pas
    /// encore arrivé.
    pub fn segment_de(&self, o: u64) -> Result<Option<u64>, Change> {
        let numero = {
            let i = self.index.lock().unwrap_or_else(|e| e.into_inner());
            let k = i.points.partition_point(|p| p.decalage <= o);
            if k == 0 {
                return Ok(None);
            }
            // Au-delà du dernier point d'un index en cours : pas encore sûr.
            if k == i.points.len() && !i.fini && o >= i.lus {
                return Ok(None);
            }
            (k as u64 - 1) * PAS
        };
        // Avancer depuis ce point, un paquet de segments à la fois. Un
        // segment finit où commence le suivant (son saut de ligne compris) ;
        // le dernier du paquet se décide avec le paquet d'après.
        let mut n = numero;
        loop {
            let v = self.segments(n, PAS as usize + 1)?;
            if v.is_empty() {
                return Ok(None);
            }
            for (i, s) in v.iter().enumerate() {
                let fin = match v.get(i + 1) {
                    Some(x) => x.decalage,
                    None if v.len() <= PAS as usize => s.decalage + s.longueur as u64 + 1,
                    None => break,
                };
                if o < fin {
                    return Ok(Some(s.numero));
                }
            }
            if v.len() <= PAS as usize {
                return Ok(None);
            }
            n = v[v.len() - 1].numero;
        }
    }

    /// Le premier segment de la ligne `l` (depuis 0) ; `None` si l'index
    /// n'y est pas encore arrivé.
    pub fn segment_de_ligne(&self, l: u64) -> Result<Option<u64>, Change> {
        let (numero, lignes) = {
            let i = self.index.lock().unwrap_or_else(|e| e.into_inner());
            // Le premier point d'une ligne ≥ l ; la ligne commence avant lui
            // (ou en lui) : partir du point d'avant.
            let k = i.points.partition_point(|p| p.ligne < l);
            (k.saturating_sub(1) as u64 * PAS, i.lignes)
        };
        if l >= lignes {
            return Ok(None);
        }
        let mut n = numero;
        loop {
            let v = self.segments(n, PAS as usize)?;
            let Some(dernier) = v.last() else {
                return Ok(None);
            };
            if let Some(s) = v.iter().find(|s| s.ligne == l && !s.suite) {
                return Ok(Some(s.numero));
            }
            if dernier.ligne > l {
                return Ok(None);
            }
            n = dernier.numero + 1;
        }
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

    /// Cherche `motif` (casse ASCII ignorée) à partir de l'octet `depuis`,
    /// vers la fin (`avant` faux) ou vers le début. Rend le décalage trouvé.
    pub fn chercher(
        &self,
        motif: &str,
        depuis: u64,
        avant: bool,
        arret: &AtomicBool,
    ) -> Result<Option<u64>, Change> {
        self.chercher_entre(motif.as_bytes(), 0, self.taille, depuis, avant, arret)
    }

    /// Comme [`Lecteur::chercher`], parmi les occurrences entières dans
    /// `de..a` : la première qui commence en `depuis` ou après, ou (`avant`)
    /// la dernière qui commence avant.
    pub fn chercher_entre(
        &self,
        motif: &[u8],
        de: u64,
        a: u64,
        depuis: u64,
        avant: bool,
        arret: &AtomicBool,
    ) -> Result<Option<u64>, Change> {
        let m: Vec<u8> = motif.iter().map(u8::to_ascii_lowercase).collect();
        let a = a.min(self.taille);
        if m.is_empty() || a < de + m.len() as u64 {
            return Ok(None);
        }
        let chevauche = m.len() - 1;
        let finder = memchr::memmem::Finder::new(&m);
        let mut b = vec![0u8; BLOC + chevauche];
        if !avant {
            let mut o = depuis.max(de);
            while o < a {
                if arret.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                let lon = ((a - o) as usize).min(b.len());
                let n = self.lire_a(&mut b[..lon], o)?;
                if n == 0 {
                    break;
                }
                b[..n].make_ascii_lowercase();
                if let Some(i) = finder.find(&b[..n]) {
                    return Ok(Some(o + i as u64));
                }
                if n < m.len() || o + n as u64 >= a {
                    break;
                }
                o += (n - chevauche) as u64;
            }
        } else {
            // Blocs vers le début ; une occurrence commence avant `depuis`.
            let mut fin = depuis.min(a);
            while fin > de {
                if arret.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                let debut = fin.saturating_sub(BLOC as u64).max(de);
                let lon = ((fin - debut) as usize + chevauche).min((a - debut) as usize);
                let n = self.lire_a(&mut b[..lon], debut)?;
                b[..n].make_ascii_lowercase();
                // Les occurrences qui commencent avant `fin`.
                let dernier = finder
                    .find_iter(&b[..n])
                    .take_while(|&i| debut + (i as u64) < fin)
                    .last();
                if let Some(i) = dernier {
                    return Ok(Some(debut + i as u64));
                }
                fin = debut;
            }
        }
        Ok(None)
    }
}

impl Index {
    fn clone_sans_points(&self) -> Index {
        Index {
            points: Vec::new(),
            segments: self.segments,
            lignes: self.lignes,
            lus: self.lus,
            fini: self.fini,
            erreur: self.erreur.clone(),
        }
    }
}

/// Le texte d'un segment, coupé sur des limites de caractères : un
/// segment qui commence au milieu d'un caractère le laisse au précédent,
/// un qui finit au milieu le prend en entier. Deux segments voisins ne
/// montrent jamais le même caractère.
pub(crate) fn texte_du_segment(b: &[u8], debut: usize, fin: usize, coupe: bool) -> String {
    let suite = |i: usize| b.get(i).is_some_and(|c| c & 0xC0 == 0x80);
    let mut d = debut;
    for _ in 0..3 {
        if coupe && d < fin && suite(d) {
            d += 1;
        }
    }
    let mut f = fin;
    for _ in 0..3 {
        if suite(f) {
            f += 1;
        }
    }
    let f = f.min(b.len());
    let mut s = String::from_utf8_lossy(&b[d.min(f)..f]).into_owned();
    if s.ends_with('\r') {
        s.pop();
    }
    s
}

/// Le fil d'index : parcourt le fichier par blocs, note un point tous les
/// `PAS` segments.
fn indexer(mut f: File, taille: u64, index: &Mutex<Index>, arret: &AtomicBool) {
    let mut tampon: Vec<u8> = Vec::with_capacity(BLOC + SEGMENT + 1);
    let mut base = 0u64; // décalage de tampon[0]
    let mut debut = 0usize; // segment courant, dans le tampon
    let mut p = Point {
        decalage: 0,
        ligne: 0,
        suite: false,
    };
    let mut segments = 0u64;
    let mut nouveaux = Vec::new();
    let mut eof = false;
    let mut bloc = vec![0u8; BLOC];
    loop {
        if arret.load(Ordering::Relaxed) {
            return;
        }
        match fin_segment(&tampon, debut, eof) {
            Some((fin, saut)) if debut < tampon.len() || (eof && debut < tampon.len()) => {
                segments += 1;
                p = Point {
                    decalage: base + fin as u64 + u64::from(saut),
                    ligne: p.ligne + u64::from(saut),
                    suite: !saut,
                };
                debut = fin + usize::from(saut);
                if segments.is_multiple_of(PAS) && p.decalage < taille {
                    nouveaux.push(p);
                }
            }
            _ if eof => break,
            _ => {
                // Bloc suivant ; garder le segment commencé.
                tampon.drain(..debut);
                base += debut as u64;
                debut = 0;
                let n = loop {
                    match f.read(&mut bloc) {
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        r => break r,
                    }
                };
                match n {
                    Ok(0) => eof = true,
                    Ok(n) => tampon.extend_from_slice(&bloc[..n]),
                    Err(e) => {
                        let mut i = index.lock().unwrap_or_else(|e| e.into_inner());
                        i.erreur = Some(e.to_string());
                        return;
                    }
                }
                let mut i = index.lock().unwrap_or_else(|e| e.into_inner());
                i.points.append(&mut nouveaux);
                i.segments = segments;
                i.lignes = p.ligne + u64::from(p.suite);
                i.lus = base;
            }
        }
    }
    let mut i = index.lock().unwrap_or_else(|e| e.into_inner());
    i.points.append(&mut nouveaux);
    i.segments = segments;
    // Une dernière ligne sans saut compte ; celle qui suit un saut final, non.
    i.lignes = p.ligne + u64::from(p.suite || p.decalage < taille);
    i.lus = taille;
    i.fini = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn attendre(l: &Lecteur) -> Index {
        for _ in 0..500 {
            let e = l.etat();
            if e.fini {
                return e;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("index jamais fini");
    }

    fn fichier(contenu: &[u8]) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(contenu).unwrap();
        f.flush().unwrap();
        f
    }

    #[test]
    fn lignes_et_index() {
        let mut t = String::new();
        for i in 0..5000 {
            t.push_str(&format!("ligne {i} é\n"));
        }
        let f = fichier(t.as_bytes());
        let l = Lecteur::ouvrir(f.path()).unwrap();
        let e = attendre(&l);
        assert_eq!((e.segments, e.lignes), (5000, 5000));
        let v = l.segments(4998, 10).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].texte, "ligne 4998 é");
        assert_eq!((v[0].ligne, v[0].suite), (4998, false));
        // Au milieu, depuis un point d'index, puis en revenant en arrière.
        assert_eq!(l.segments(2049, 1).unwrap()[0].texte, "ligne 2049 é");
        assert_eq!(l.segments(3, 1).unwrap()[0].texte, "ligne 3 é");
        assert_eq!(l.segment_de_ligne(1234).unwrap(), Some(1234));
        let o = t.find("ligne 4321 ").unwrap() as u64;
        assert_eq!(l.segment_de(o + 3).unwrap(), Some(4321));
        assert_eq!(
            l.texte(10, 11, 1000).unwrap().as_deref(),
            Some("ligne 10 é\nligne 11 é")
        );
        assert_eq!(l.texte(0, 4999, 100).unwrap(), None);
    }

    #[test]
    fn ligne_geante_en_segments() {
        // Une ligne de 40 000 « é » (80 000 octets), puis une courte, sans
        // saut final.
        let mut t = "é".repeat(40_000);
        t.push_str("\nfin");
        let f = fichier(t.as_bytes());
        let l = Lecteur::ouvrir(f.path()).unwrap();
        let e = attendre(&l);
        assert_eq!(e.lignes, 2);
        let v = l.segments(0, 100).unwrap();
        assert_eq!(v.len() as u64, e.segments);
        assert!(v[1].suite && !v[0].suite && v.iter().all(|s| s.ligne == 0 || s.texte == "fin"));
        // Recollés, les segments rendent la ligne, sans caractère perdu ni
        // doublé.
        let ligne: String = v
            .iter()
            .filter(|s| s.ligne == 0)
            .map(|s| s.texte.as_str())
            .collect();
        assert_eq!(ligne, "é".repeat(40_000));
        assert_eq!(v.last().unwrap().texte, "fin");
        assert_eq!(l.segment_de_ligne(1).unwrap(), Some(e.segments - 1));
    }

    #[test]
    fn loin_dans_une_ligne_geante() {
        // Une seule ligne de 5 Mo : des milliers de segments, plusieurs
        // points d'index ; lire près de la fin part du dernier point.
        let t: String = (0..5_000_000)
            .map(|i| (b'a' + (i % 26) as u8) as char)
            .collect();
        let f = fichier(t.as_bytes());
        let l = Lecteur::ouvrir(f.path()).unwrap();
        let e = attendre(&l);
        assert_eq!(e.segments, (5_000_000usize).div_ceil(SEGMENT) as u64);
        let v = l.segments(e.segments - 3, 10).unwrap();
        assert_eq!(v.len(), 3, "fin de fichier");
        assert_eq!(v[0].numero, e.segments - 3);
        assert_eq!(v[0].decalage, (e.segments - 3) * SEGMENT as u64);
        let milieu = l.segments(PAS * 2 + 5, 2).unwrap();
        assert_eq!(milieu[0].decalage, (PAS * 2 + 5) * SEGMENT as u64);
    }

    #[test]
    fn recherche_en_flux() {
        let mut t = "x".repeat(3 << 20);
        t.insert_str(10, "Aiguille");
        t.insert_str(2 << 20, "AIGUILLE");
        let f = fichier(t.as_bytes());
        let l = Lecteur::ouvrir(f.path()).unwrap();
        let a = AtomicBool::new(false);
        assert_eq!(l.chercher("aiguille", 0, false, &a).unwrap(), Some(10));
        assert_eq!(
            l.chercher("aiguille", 11, false, &a).unwrap(),
            Some(2 << 20)
        );
        assert_eq!(l.chercher("aiguille", 2 << 20, true, &a).unwrap(), Some(10));
        assert_eq!(
            l.chercher("aiguille", t.len() as u64, true, &a).unwrap(),
            Some(2 << 20)
        );
        assert_eq!(l.chercher("absent", 0, false, &a).unwrap(), None);
    }

    #[test]
    fn fichier_qui_change_ou_binaire() {
        let f = fichier(b"a\nb\nc\n");
        let l = Lecteur::ouvrir(f.path()).unwrap();
        attendre(&l);
        assert_eq!(l.segments(0, 10).unwrap().len(), 3);
        std::fs::write(f.path(), b"a\n").unwrap();
        assert_eq!(l.segments(0, 10), Err(Change));
        let b = fichier(b"\x7fELF\0\0");
        assert!(Lecteur::ouvrir(b.path()).is_err());
    }
}
