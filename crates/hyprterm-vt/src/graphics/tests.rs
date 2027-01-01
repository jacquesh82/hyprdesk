// Traduction de kitty_tests/graphics.py — Copyright (C) 2018-2026 Kovid Goyal
// <kovid at kovidgoyal.net>, GPLv3.
//
// Omis : les tests du cache sur disque, des images indexées (f=8, f=16), du
// rendu en pause et du cache de conversion, sans objet ici.

use super::animation::{Surface, compose};
use super::*;
use crate::parser::{Handler, Parser};
use crate::screen::{Screen, ScreenEvent};
use std::io::Write;

const PNG_DATA: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+P+/HgAFhAJ/wlseKgAAAABJRU5ErkJggg==";
const CW: usize = 10;
const CH: usize = 20;
const GENERIC_ERROR: &str = "EBADF:Failed to read image file";

fn b64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            if i <= c.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Réponse découpée : code, message, clés.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Response {
    keys: String,
    code: String,
    msg: String,
}

impl Response {
    fn text(&self) -> String {
        if self.msg.is_empty() {
            self.code.clone()
        } else {
            format!("{}:{}", self.code, self.msg)
        }
    }

    fn key(&self, k: &str) -> Option<u32> {
        self.keys
            .split(',')
            .find_map(|p| p.strip_prefix(k)?.strip_prefix('=')?.parse().ok())
    }
}

struct T {
    s: Screen,
    /// Dernier identifiant donné par `put_image`.
    iid: u32,
}

fn t() -> T {
    sized(5, 5, 5, CW, CH)
}

fn sized(lines: usize, columns: usize, scrollback: usize, cw: usize, ch: usize) -> T {
    let mut s = Screen::new(lines, columns, scrollback);
    s.cell_width = cw;
    s.cell_height = ch;
    s.set_graphics_io(io::system());
    T { s, iid: 0 }
}

/// `put_helpers` : 10 colonnes, 5 lignes.
fn put_t() -> T {
    sized(5, 10, 5, CW, CH)
}

fn parse(s: &mut Screen, data: &[u8]) {
    Parser::new().feed(data, s);
}

impl T {
    fn raw(&mut self, cmd: &str, payload: impl AsRef<[u8]>) -> String {
        let payload = payload.as_ref();
        let mut data = format!("\x1b_G{cmd}");
        if !payload.is_empty() {
            data += ";";
            data += &b64(payload);
        }
        data += "\x1b\\";
        self.s.take_response();
        parse(&mut self.s, data.as_bytes());
        String::from_utf8(self.s.take_response()).unwrap()
    }

    fn cmd(&mut self, cmd: &str, payload: impl AsRef<[u8]>) -> Option<Response> {
        let r = self.raw(cmd, payload);
        if r.is_empty() {
            return None;
        }
        let r = r.strip_prefix("\x1b_G").unwrap();
        let r = r.strip_suffix("\x1b\\").unwrap();
        let (keys, msg) = r.split_once(';').unwrap();
        let (code, msg) = msg.split_once(':').unwrap_or((msg, ""));
        Some(Response {
            keys: keys.to_owned(),
            code: code.to_owned(),
            msg: msg.to_owned(),
        })
    }

    /// `pl` : texte de la réponse, image 1 si la commande n'en dit rien.
    fn pl(&mut self, payload: impl AsRef<[u8]>, cmd: &str) -> Option<String> {
        let cmd = if cmd.contains("i=") {
            cmd.to_owned()
        } else {
            format!("{cmd},i=1")
        };
        self.cmd(&cmd, payload).map(|r| r.text())
    }

    /// `sl` : charge l'image 1 et vérifie ses données.
    fn sl(&mut self, payload: impl AsRef<[u8]>, cmd: &str, expected: &[u8]) {
        assert_eq!(self.pl(payload, cmd).as_deref(), Some("OK"), "{cmd}");
        let img = self.image(1);
        assert!(*img.root.as_ref().unwrap().data == *expected, "{cmd}");
        if let Some(s) = cmd.split(',').find_map(|k| k.strip_prefix("s=")) {
            assert_eq!(img.width.to_string(), s);
        }
    }

    /// `li` : commande sur une image 4 × 3 en RVB.
    fn li(&mut self, cmd: &str, payload: impl AsRef<[u8]>) -> Option<Response> {
        let mut full = cmd.to_owned();
        for (k, v) in [("s", "4"), ("v", "3"), ("f", "24"), ("i", "1"), ("a", "f")] {
            if !cmd.split(',').any(|p| p.split('=').next() == Some(k)) {
                full += &format!(",{k}={v}");
            }
        }
        self.cmd(full.trim_start_matches(','), payload)
    }

    fn li_ok(&mut self, cmd: &str, payload: impl AsRef<[u8]>) {
        let r = self.li(cmd, payload);
        assert_eq!(
            r.as_ref().map(Response::text).as_deref(),
            Some("OK"),
            "{cmd}"
        );
    }

    fn g(&self) -> &GraphicsManager {
        self.s.graphics()
    }

    fn count(&self) -> usize {
        let g = self.g();
        let total: usize = g.images.values().map(Image::cache_bytes).sum();
        assert_eq!(g.cache_bytes, total);
        let used: usize = g.images.values().map(|i| i.used_storage).sum();
        assert_eq!(g.used_storage, used);
        g.images.len()
    }

    fn cache(&self) -> usize {
        self.count();
        self.g().cache_bytes
    }

    fn image(&self, id: u32) -> &Image {
        let g = self.g();
        &g.images[&g.by_client_id(id).expect("image")]
    }

    fn numbered(&self, number: u32) -> &Image {
        let g = self.g();
        &g.images[&g.by_client_number(number).expect("image")]
    }

    /// Images d'animation : durée, identifiant, données recomposées.
    fn frames(&self, id: u32) -> Vec<(u32, u32, Vec<u8>)> {
        let img = self.image(id);
        img.extra
            .iter()
            .map(|f| (f.gap, f.id, img.coalesce(f).unwrap().data.to_vec()))
            .collect()
    }

    fn root(&self, id: u32) -> Vec<u8> {
        let img = self.image(id);
        img.coalesce(img.root.as_ref().unwrap())
            .unwrap()
            .data
            .to_vec()
    }

    fn displayed(&self, id: u32) -> Vec<u8> {
        self.image(id).displayed.as_ref().unwrap().data.to_vec()
    }

    /// `put_image` : nouvelle image `w` × `h` posée au curseur.
    fn put_image(&mut self, w: usize, h: usize, extra: &str) -> (u32, Option<String>) {
        self.iid += 1;
        let id = self.iid;
        (id, self.put_image_id(id, w, h, extra))
    }

    fn put_image_id(&mut self, id: u32, w: usize, h: usize, extra: &str) -> Option<String> {
        let sep = if extra.is_empty() { "" } else { "," };
        let id = if id == 0 {
            String::new()
        } else {
            format!(",i={id}")
        };
        let action = if extra.contains("a=") { "" } else { "a=T," };
        self.cmd(
            &format!("{action}f=24,s={w},v={h}{id}{sep}{extra}"),
            vec![b'x'; w * h * 3],
        )
        .map(|r| r.text())
    }

    /// `put_ref` : code et clés de la réponse.
    fn put_ref(&mut self, id: u32, extra: &str) -> (String, String) {
        let r = self.cmd(&format!("a=p,i={id},{extra}"), "").unwrap();
        (r.code, r.keys)
    }

    fn layers(&self) -> Vec<ImagePlacement> {
        self.s.image_placements(0)
    }

    /// Rectangle source rapporté à la taille de l'image : gauche, haut,
    /// droite, bas.
    fn src(&self, p: &ImagePlacement) -> [f32; 4] {
        let px = self.s.image_pixels(p.image).unwrap();
        let (w, h) = (px.width as f32, px.height as f32);
        let r = p.source;
        [r.x / w, r.y / h, (r.x + r.width) / w, (r.y + r.height) / h]
    }

    fn index(&mut self, n: usize) {
        for _ in 0..n {
            self.s.index();
        }
    }

    fn reverse_index(&mut self, n: usize) {
        for _ in 0..n {
            self.s.reverse_index();
        }
    }

    fn text(&self, y: usize) -> String {
        crate::line::line_as_string(self.s.linebuf().line(y), &self.s.store.text)
    }

    fn history_text(&self, y: usize) -> String {
        crate::line::line_as_string(&self.s.history.line(y), &self.s.store.text)
    }

    fn draw(&mut self, text: &str) {
        parse(&mut self.s, text.as_bytes());
    }

    fn cursor(&self) -> (usize, usize) {
        (self.s.cursor.x, self.s.cursor.y)
    }

    /// Lignes (historique négatif) des placements visibles, vue remontée de
    /// `by` lignes.
    fn ref_rows(&self, by: usize) -> Vec<i64> {
        let mut v: Vec<i64> = self
            .s
            .image_placements(by)
            .iter()
            .map(|p| (p.dest.y / self.s.cell_height as f32).round() as i64 - by as i64)
            .collect();
        v.sort_unstable();
        v
    }
}

#[track_caller]
fn close(a: [f32; 4], b: [f32; 4]) {
    for (x, y) in a.iter().zip(&b) {
        assert!((x - y).abs() < 1e-3, "{a:?} != {b:?}");
    }
}

/// Compare un rectangle à l'écran : gauche, haut, droite, bas en cellules.
#[track_caller]
fn dest(t: &T, p: &ImagePlacement, cells: [f32; 4]) {
    let (cw, ch) = (t.s.cell_width as f32, t.s.cell_height as f32);
    let d = p.dest;
    close(
        [
            d.x / cw,
            d.y / ch,
            (d.x + d.width) / cw,
            (d.y + d.height) / ch,
        ],
        cells,
    );
}

fn byte_block(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

const ABC: &[u8] = b"abcdefghijklabcdefghijklabcdefghijkl";

fn some(s: &str) -> Option<String> {
    Some(s.to_owned())
}

#[test]
fn suppressing_gr_command_responses() {
    let mut t = t();
    assert_eq!(
        t.pl("abcd", "s=10,v=10,q=1"),
        some("ENODATA:Insufficient image data: 4 < 400")
    );
    assert_eq!(t.pl("abcd", "s=10,v=10,q=2"), None);
    assert_eq!(t.pl("abcd", "s=1,v=1,a=q,q=1"), None);
    // Chargement par morceaux.
    assert_eq!(t.pl("abcd", "s=2,v=2,m=1,q=1"), None);
    assert_eq!(t.pl("efgh", "m=1"), None);
    assert_eq!(t.pl("ijkl", "m=1"), None);
    assert_eq!(t.pl("mnop", "m=0"), None);
    // Erreurs.
    assert_eq!(t.pl("abcd", "s=2,v=2,m=1,q=1"), None);
    assert_eq!(
        t.pl("mnop", "m=0"),
        some("ENODATA:Insufficient image data: 8 < 16")
    );
    assert_eq!(t.pl("abcd", "s=2,v=2,m=1,q=2"), None);
    assert_eq!(t.pl("mnop", "m=0"), None);

    // Images d'animation.
    let mut t = self::t();
    let two = [b'2'; 12];
    assert_eq!(t.li("", ABC).unwrap().code, "ENOENT");
    assert_eq!(t.li("q=2", ABC), None);
    assert_eq!(t.li("a=t,q=1", ABC), None);
    assert_eq!(t.li("z=77,m=1,q=1", two), None);
    assert_eq!(t.li("m=1", two), None);
    assert_eq!(t.li("", two), None);
    assert_eq!(t.li("z=77,m=1,q=1", two), None);
    assert_eq!(t.li("", two).unwrap().code, "ENODATA");
    assert_eq!(t.li("z=77,m=1,q=2", two), None);
    assert_eq!(t.li("", two), None);
}

#[test]
fn transient_graphics_image() {
    let mut t = t();
    assert_eq!(t.pl("abc", "s=1,v=1,f=24,N=1"), some("OK"));
    assert!(t.image(1).root.as_ref().unwrap().transient);
    assert_eq!(t.root(1), b"abc");
    assert_eq!(t.pl("def", "s=1,v=1,f=24,i=2"), some("OK"));
    assert!(!t.image(2).root.as_ref().unwrap().transient);
}

#[test]
fn load_images() {
    let mut t = t();
    // Question sans chargement.
    assert_eq!(t.pl("abcd", "s=1,v=1,a=q"), some("OK"));
    assert_eq!(t.count(), 0);

    // Questions sur les fonctions.
    let q = |t: &mut T, e: &str, keys: &str| t.raw(&format!("a=q,i=31,e={e}{keys}"), "");
    let r = |keys: &str| format!("\x1b_Gi=31{keys};OK\x1b\\");
    for (e, keys, expected) in [
        ("T", ",s=1,v=1,f=24,U=1", ",e=T,f=24,s=1,v=1,U=1"),
        (
            "T",
            ",s=1,v=1,f=24,t=d,C=1,z=-3,N=1",
            ",e=T,t=d,f=24,s=1,v=1,N=1,C=1,z=-3",
        ),
        // Les clés se lisent selon l'action demandée.
        ("p", ",c=2,r=3,U=1,C=1,s=1", ",e=p,c=2,r=3,C=1,U=1"),
        (
            "f",
            ",c=2,r=3,z=40,X=1,f=8,s=1",
            ",e=f,s=1,c=2,r=3,z=40,X=1",
        ),
        ("a", ",s=3,v=1,r=2,c=1,z=-1", ",e=a,s=3,v=1,r=2,c=1,z=-1"),
        ("c", ",r=1,c=2,w=3,X=1,C=1,U=1", ",e=c,r=1,c=2,w=3,X=1,C=1"),
        ("d", ",d=F,p=2,s=1", ",e=d,d=F,p=2"),
        // Les valeurs non prises en charge sont tues.
        ("T", ",s=1,v=1,f=24,C=7,N=6,U=2", ",e=T,f=24,s=1,v=1"),
        ("t", ",f=42,s=100000", ",e=t"),
        ("a", ",s=4", ",e=a"),
        ("x", ",s=1,v=1,f=24,U=1", ""),
    ] {
        assert_eq!(q(&mut t, e, keys), r(expected));
    }
    // Une question ne dérange pas un chargement en cours.
    assert_eq!(t.pl("ab", "i=99,s=1,v=1,f=24,m=1"), None);
    assert_eq!(q(&mut t, "T", ",U=1"), r(",e=T,U=1"));
    assert_eq!(t.pl("c", "i=99,m=0"), some("OK"));
    assert_eq!(t.count(), 1);
    t.s.reset();
    assert_eq!(t.count(), 0);
    assert_eq!(q(&mut t, "T", ",U=1,q=1"), "");

    // Chargement simple.
    t.sl("abcd", "s=1,v=1,f=32", b"abcd");
    t.sl("abc", "s=1,v=1,f=24", b"abc");

    // Par morceaux.
    assert_eq!(t.pl("abcd", "s=2,v=2,m=1"), None);
    assert_eq!(t.pl("efgh", "m=1"), None);
    assert_eq!(t.pl("ijkl", "m=1"), None);
    assert_eq!(t.pl("mnop", "m=0"), some("OK"));
    assert_eq!(t.root(1), b"abcdefghijklmnop");

    // Interrompu par une suppression, puis repris.
    assert_eq!(t.pl("abcd", "s=2,v=2,m=1"), None);
    assert_eq!(t.pl("efgh", "m=1"), None);
    t.raw("a=d", "");
    assert_eq!(t.pl("abcd", "s=2,v=2,m=1"), None);
    assert_eq!(t.pl("efgh", "m=1"), None);
    assert_eq!(t.pl("ijkl", "m=1"), None);
    assert_eq!(t.pl("1234", "m=0"), some("OK"));
    assert_eq!(t.root(1), b"abcdefghijkl1234");

    let data = byte_block(32 * 1024);
    t.sl(&data, "s=1024,v=8", &data);

    // Compressé, d'un bloc puis en deux morceaux.
    let packed = zlib(&data);
    t.sl(&packed, "s=1024,v=8,o=z", &data);
    let (a, b) = packed.split_at(packed.len() / 2);
    assert_eq!(t.pl(a, "s=1024,v=8,o=z,m=1"), None);
    assert_eq!(t.pl(b, "m=0"), some("OK"));
    assert_eq!(t.root(1), data);
    t.s.reset();
    assert_eq!(t.cache(), 0);
}

#[cfg(unix)]
mod files {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    fn temp(prefix: &str, data: &[u8]) -> tempfile::NamedTempFile {
        let mut f = tempfile::Builder::new().prefix(prefix).tempfile().unwrap();
        f.write_all(data).unwrap();
        f.flush().unwrap();
        f
    }

    fn name(p: &Path) -> &[u8] {
        p.as_os_str().as_bytes()
    }

    /// Objet de mémoire partagée, supprimé par le lecteur.
    fn shm(name: &str, data: &[u8]) -> String {
        use rustix::shm::{Mode, OFlags};
        let name = name.replace("kitty", &format!("hyprterm-{}", std::process::id()));
        let fd = rustix::shm::open(
            &*name,
            OFlags::CREATE | OFlags::EXCL | OFlags::RDWR,
            Mode::RUSR | Mode::WUSR,
        )
        .unwrap();
        std::fs::File::from(fd).write_all(data).unwrap();
        name
    }

    fn assert_unlinked(name: &str) {
        assert!(
            rustix::shm::unlink(name).is_err(),
            "{name} n'a pas été supprimé"
        );
    }

    #[test]
    fn load_images_from_files() {
        let mut t = t();
        let data = byte_block(32 * 1024);
        let packed = zlib(&data);
        for (prefix, kept) in [("tty-graphics-protocol-", false), ("", true)] {
            let f = temp(prefix, &data);
            t.sl(name(f.path()), "s=1024,v=8,t=f", &data);
            assert!(f.path().exists());
            std::fs::write(f.path(), &packed).unwrap();
            t.sl(name(f.path()), "s=1024,v=8,t=t,o=z", &data);
            assert_eq!(f.path().exists(), kept);
        }
        let n = shm("/kitty-test-shm", &data);
        t.sl(&n, "s=1024,v=8,t=s", &data);
        assert_unlinked(&n);
        t.s.reset();
        assert_eq!(t.cache(), 0);
    }

    #[test]
    fn load_images_from_file_edge_cases() {
        let mut t = t();
        let data = byte_block(32 * 1024);
        let window: Vec<u8> = [b"xxx", &data[..], b"yyyyy"].concat();
        let generic = some(GENERIC_ERROR);
        {
            let f = temp("tty-graphics-protocol-", &window);
            let p = name(f.path()).to_vec();
            let sz = data.len();
            t.sl(&p, &format!("s=1024,v=8,t=f,S={sz},O=3"), &data);
            // Plus court qu'annoncé : même échec que tous les autres.
            std::fs::write(f.path(), &data[..128]).unwrap();
            assert_eq!(t.pl(&p, &format!("s=1024,v=8,t=f,S={sz}")), generic);
            assert_eq!(t.pl(&p, "s=1024,v=8,t=f"), generic);
            assert_eq!(t.pl(&p, "s=1024,v=8,t=f,O=4096"), generic);
        }
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("fifo");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )
        .unwrap();
        let small = dir.path().join("small");
        std::fs::write(&small, &data[..7]).unwrap();
        let missing = dir.path().join("does-not-exist");
        for p in [&fifo, &missing, dir.path(), &small] as [&Path; 4] {
            assert_eq!(t.pl(name(p), "s=1024,v=8,t=f"), generic, "{p:?}");
        }

        let sz = data.len();
        let n = shm("/kitty-test-shm-offset", &window);
        t.sl(&n, &format!("s=1024,v=8,t=s,S={sz},O=3"), &data);
        assert_unlinked(&n);
        let n = shm("/kitty-test-shm-truncated", &data[..64]);
        assert_eq!(t.pl(&n, &format!("s=1024,v=8,t=s,S={sz}")), generic);
        assert_unlinked(&n);
        for n in ["/hyprterm-shm-missing", "hyprterm-shm-missing-no-slash"] {
            assert_eq!(t.pl(n, "s=1024,v=8,t=s"), generic);
        }
        let n = shm("kitty-test-shm-no-leading-slash", &data);
        t.sl(&n, "s=1024,v=8,t=s", &data);
        assert_unlinked(&n);
        t.s.reset();
        assert_eq!(t.cache(), 0);
    }

    #[test]
    fn graphics_file_reading_policy() {
        let mut t = t();
        for p in [
            "/proc/self/cmdline",
            "/proc/does-not-exist",
            "/sys/kernel/does-not-exist",
            "/dev/null",
            "/dev/does-not-exist",
            "/dev/shm",
            "",
        ] {
            assert_eq!(t.pl(p, "s=1024,v=8,t=f"), some(GENERIC_ERROR), "{p}");
        }
        // Un lien n'ouvre pas ce que son but interdit.
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink("/proc/self/cmdline", &link).unwrap();
        assert_eq!(t.pl(name(&link), "s=1,v=1,f=24,t=f"), some(GENERIC_ERROR));
        // Sans accès aux fichiers, même réponse.
        let f = temp("", &byte_block(32 * 1024));
        t.sl(name(f.path()), "s=1024,v=8,t=f", &byte_block(32 * 1024));
        t.s.set_graphics_io(Box::new(io::Unsupported));
        assert_eq!(t.pl(name(f.path()), "s=1024,v=8,t=f"), some(GENERIC_ERROR));
    }
}

fn png(color: png::ColorType, w: u32, h: u32, data: &[u8], palette: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(color);
    e.set_depth(png::BitDepth::Eight);
    if let Some(p) = palette {
        e.set_palette(p);
    }
    let mut w = e.write_header().unwrap();
    w.write_image_data(data).unwrap();
    w.finish().unwrap();
    out
}

#[test]
fn load_png() {
    let mut t = t();
    let (w, h) = (5, 3);
    let rgba = byte_block((w * h * 4) as usize);
    t.sl(png(png::ColorType::Rgba, w, h, &rgba, None), "f=100", &rgba);
    let rgb = byte_block((w * h * 3) as usize);
    t.sl(
        png(png::ColorType::Rgb, w, h, &rgb, None),
        "f=100",
        &load::rgb_to_rgba(&rgb),
    );
    let gray = byte_block((w * h) as usize);
    let expanded: Vec<u8> = gray.iter().flat_map(|&v| [v, v, v, 255]).collect();
    t.sl(
        png(png::ColorType::Grayscale, w, h, &gray, None),
        "f=100",
        &expanded,
    );
    let palette: Vec<u8> = gray.iter().flat_map(|&v| [v, v, v]).collect();
    t.sl(
        png(png::ColorType::Indexed, w, h, &gray, Some(palette)),
        "f=100",
        &expanded,
    );
    assert_eq!((t.image(1).width, t.image(1).height), (w, h));
    assert!(
        t.pl([b'a'; 20], "f=100,S=20")
            .unwrap()
            .starts_with("EBADPNG:")
    );
    t.s.reset();
    assert_eq!(t.cache(), 0);
}

#[test]
fn load_png_simple() {
    let mut t = t();
    let data = command::base64_decode(PNG_DATA.as_bytes());
    t.sl(&data, "f=100", b"\x00\xff\xff\x7f");
    // Un PNG compressé en plus : S donne sa taille décompressée.
    t.sl(
        zlib(&data),
        &format!("f=100,o=z,S={}", data.len()),
        b"\x00\xff\xff\x7f",
    );
    assert!(t.pl([b'x'; 25], "f=100").unwrap().starts_with("EBADPNG:"));
    // Plus gros que le tampon de départ.
    assert!(
        t.pl(vec![b'x'; 150_000], "f=100")
            .unwrap()
            .starts_with("EBADPNG:")
    );
    // Tronqué au milieu des données.
    let full = png(png::ColorType::Rgba, 3, 3, &byte_block(36), None);
    assert!(
        t.pl(&full[..full.len() - 16], "f=100")
            .unwrap()
            .starts_with("EBADPNG:")
    );
}

#[test]
fn gr_operations_with_numbers() {
    let mut t = t();
    let ids = |r: Option<Response>| {
        let r = r.unwrap();
        (r.code, r.keys)
    };
    let ok = |keys: &str| ("OK".to_owned(), keys.to_owned());
    assert_eq!(t.cmd("s=1,v=1,f=24,I=1,i=3", "abc").unwrap().code, "EINVAL");
    assert_eq!(ids(t.cmd("s=1,v=1,f=24,I=1", "abc")), ok("i=1,I=1"));
    assert_eq!(t.numbered(1).client_id, 1);
    assert_eq!(ids(t.cmd("s=1,v=1,f=24,I=1", "abc")), ok("i=2,I=1"));
    assert_eq!(t.numbered(1).client_id, 2);
    assert_eq!(ids(t.cmd("s=1,v=1,f=24,I=1", "abc")), ok("i=3,I=1"));
    assert_eq!(ids(t.cmd("s=1,v=1,f=24,i=5", "abc")), ok("i=5"));
    assert_eq!(ids(t.cmd("s=1,v=1,f=24,I=3", "abc")), ok("i=4,I=3"));

    // Par morceaux.
    assert_eq!(t.cmd("s=2,v=2,m=1,I=93", "abcd"), None);
    assert_eq!(t.cmd("m=1", "efgh"), None);
    assert_eq!(t.cmd("m=1", "ijkx"), None);
    assert_eq!(ids(t.cmd("m=0", "mnop")), ok("i=6,I=93"));
    assert_eq!(t.numbered(93).client_id, 6);
    assert_eq!(t.root(6), b"abcdefghijkxmnop");

    // Placement et suppression.
    assert_eq!(ids(t.cmd("a=p,c=2,r=2,I=93", "")), ok("i=6,I=93"));
    assert_eq!(t.cmd("a=p,c=2,r=2,I=94", "").unwrap().code, "ENOENT");
    let count = t.count();
    for i in 1..=5 {
        t.put_ref(i, "");
    }
    t.raw("a=d,d=N,I=94", "");
    assert_eq!(t.count(), count);
    t.raw("a=d,d=N,I=93", "");
    assert_eq!(t.count(), count - 1);
    t.raw("a=d,d=N,I=1", "");
    assert_eq!(t.count(), count - 2);
    t.cmd("s=1,v=1,f=24,I=1117", "abc");
    let first = t.numbered(1117).internal_id;
    t.cmd("s=1,v=1,f=24,I=1117", "abc");
    assert_ne!(first, t.numbered(1117).internal_id);
    let count = t.count();
    t.raw("a=d,d=N,I=1117", "");
    assert_eq!(t.numbered(1117).internal_id, first);
    assert_eq!(t.count(), count - 1);
    t.s.reset();
    assert_eq!(t.cache(), 0);
}

#[test]
fn image_put() {
    let mut t = put_t();
    assert_eq!(t.put_image(CW, CH, "").1, some("OK"));
    let l0 = t.layers();
    assert_eq!(l0.len(), 1);
    close(t.src(&l0[0]), [0.0, 0.0, 1.0, 1.0]);
    dest(&t, &l0[0], [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(t.cursor(), (1, 0));
    let (code, keys) = t.put_ref(1, "c=10,r=1,x=2,y=1,w=3,h=5,X=3,Y=1,z=-1,p=17");
    assert_eq!((&*code, &*keys), ("OK", "i=1,p=17"));
    let l2 = t.layers();
    assert_eq!(l2.len(), 2);
    assert_eq!(l2[1], l0[0]);
    close(t.src(&l2[0]), [0.2, 0.05, 0.5, 0.3]);
    dest(&t, &l2[0], [1.3, 0.05, 11.0, 1.0]);
    assert_eq!(t.cursor(), (0, 1));
    assert_eq!(t.put_image(10, 20, "C=1").1, some("OK"));
    assert_eq!(t.cursor(), (0, 1));
    t.s.reset();
    assert_eq!(t.cache(), 0);
    assert_eq!(t.put_image(2 * CW, 2 * CH, "c=3").1, some("OK"));
    assert_eq!(t.cursor(), (3, 2));
    dest(&t, &t.layers()[0], [0.0, 0.0, 3.0, 3.0]);
}

#[test]
fn image_put_taller_than_screen() {
    let mut t = sized(5, 10, 100, CW, CH);
    t.draw("abc\r\n");
    let (lines, rows) = (5, 20);
    assert_eq!(t.put_image(CW, CH, "c=1,r=20").1, some("OK"));
    assert_eq!(t.cursor(), (1, lines - 1));
    dest(&t, &t.layers()[0], [0.0, -15.0, 1.0, 5.0]);
    assert_eq!(t.history_text(rows - lines), "abc");
    assert_eq!(t.text(lines - 1), "");
    // Le texte suivant vient sous l'image.
    t.draw("\r\nxyz");
    assert_eq!(t.text(lines - 1), "xyz");
    dest(&t, &t.layers()[0], [0.0, -16.0, 1.0, 4.0]);
    // Un nombre de lignes énorme ne bloque pas.
    t.s.reset();
    t.draw("abc");
    assert_eq!(t.put_image(CW, CH, "c=1,r=2147483648").1, some("OK"));
    assert_eq!(t.s.cursor.y, lines - 1);
    assert_eq!(t.history_text(0), "");
}

#[test]
fn graphics_put_with_pixel_offsets() {
    let mut t = put_t();
    assert_eq!(t.put_image(10, 20, "X=5,Y=5").1, some("OK"));
    assert_eq!(t.cursor(), (2, 1));
}

/// Ordre du dessin (`test_image_layer_grouping`, sans les groupes, qui sont
/// l'affaire du rendu).
#[test]
fn image_layer_order() {
    let mut t = put_t();
    t.put_image_id(1, 10, 20, "");
    t.put_ref(1, "c=2,r=1,p=2");
    t.put_ref(1, "c=2,r=1,p=3,z=-2");
    t.put_ref(1, "c=2,r=1,p=4,z=-2");
    t.put_image_id(2, 8, 16, "z=-1");
    let one = ImageId(t.image(1).internal_id);
    let two = ImageId(t.image(2).internal_id);
    let order: Vec<_> = t.layers().iter().map(|p| (p.z, p.image)).collect();
    assert_eq!(order, [(-2, one), (-2, one), (-1, two), (0, one), (0, one)]);
}

/// Positions (colonne, ligne) des placements visibles, triées.
fn positions(t: &T) -> Vec<(i64, i64)> {
    let mut v: Vec<_> = t
        .layers()
        .iter()
        .map(|p| ((p.dest.x / CW as f32) as i64, (p.dest.y / CH as f32) as i64))
        .collect();
    v.sort_unstable();
    v
}

#[test]
fn image_parents() {
    let mut t = put_t();
    let r = |code: &str, keys: &str| (code.to_owned(), keys.to_owned());
    assert_eq!(t.put_image_id(1, 10, 20, ""), some("OK"));
    assert_eq!(t.put_ref(1, "p=1"), r("OK", "i=1,p=1"));
    assert_eq!(positions(&t), [(0, 0), (1, 0)]);
    // Parents inexistants, ou soi-même.
    assert_eq!(t.put_ref(1, "p=33,P=1,Q=2"), r("ENOPARENT", "i=1,p=33"));
    assert_eq!(t.put_ref(1, "p=33,P=33"), r("ENOPARENT", "i=1,p=33"));
    assert_eq!(t.put_ref(1, "p=1,P=1,Q=1"), r("EINVAL", "i=1,p=1"));

    assert_eq!(t.put_image_id(2, 10, 20, ""), some("OK"));
    assert_eq!(positions(&t), [(0, 0), (1, 0), (2, 0)]);
    let before = t.cursor();
    assert_eq!(t.put_ref(1, "p=2,P=2,V=3"), r("OK", "i=1,p=2"));
    assert_eq!(before, t.cursor(), "un enfant ne bouge pas le curseur");
    assert_eq!(positions(&t), [(0, 0), (1, 0), (2, 0), (2, 3)]);
    assert_eq!(t.put_ref(2, "p=3,P=2,V=4"), r("OK", "i=2,p=3"));
    assert_eq!(t.put_ref(2, "p=4,P=2,Q=3,H=-1"), r("OK", "i=2,p=4"));
    let all = [(0, 0), (1, 0), (1, 4), (2, 0), (2, 3), (2, 4)];
    assert_eq!(positions(&t), all);
    // Cycle.
    assert_eq!(t.put_ref(2, "p=3,P=2,Q=4"), r("ECYCLE", "i=2,p=3"));
    assert_eq!(positions(&t), all);
    // Profondeur bornée.
    let deep = (5..12).find(|i| {
        let code = t.put_ref(2, &format!("p={i},P=2,Q={},H=-1", i - 1)).0;
        assert!(["OK", "ETOODEEP"].contains(&&*code));
        code == "ETOODEEP"
    });
    assert_eq!(deep, Some(11));
    // Supprimer un parent supprime ses descendants.
    t.raw("a=d,d=i,i=2,p=3", "");
    assert_eq!(positions(&t), [(0, 0), (1, 0), (2, 0), (2, 3)]);
    // Et les images restées sans placement.
    assert_eq!(t.put_ref(2, "p=3,P=2,V=4"), r("OK", "i=2,p=3"));
    assert_eq!(t.put_image_id(3, 10, 20, "p=97,P=2,Q=3"), some("OK"));
    assert_eq!(
        positions(&t),
        [(0, 0), (1, 0), (2, 0), (2, 3), (2, 4), (2, 4)]
    );
    assert_eq!(t.count(), 3);
    t.raw("a=d,d=i,i=2", "");
    assert_eq!(positions(&t), [(0, 0), (1, 0)]);
    assert_eq!(t.count(), 2);
    // Un placement virtuel ne peut pas être relatif.
    assert_eq!(t.put_ref(1, "p=11,P=1,U=1"), r("EINVAL", "i=1,p=11"));

    // Enfants d'une image posée par des cellules.
    let mut t = put_t();
    t.put_image_id(42, 20, 20, "c=4,r=2,U=1");
    assert!(positions(&t).is_empty());
    assert_eq!(t.put_ref(42, "p=11,P=42,V=2,H=1"), r("OK", "i=42,p=11"));
    assert!(positions(&t).is_empty());
    let cells = "\u{10eeee}\u{305}\u{305}\u{10eeee}\u{305}\u{30d}";
    t.draw("\x1b[38;5;42m");
    t.draw(&format!("\x1b[2;2H{cells}\x1b[H{cells}"));
    assert_eq!(positions(&t), [(0, 0), (1, 1), (1, 2)]);
    t.draw("\x1b[H\x1b[J");
    assert!(positions(&t).is_empty());
    t.draw(&format!("\x1b[3;3H{cells}"));
    assert_eq!(positions(&t), [(2, 2), (3, 4)]);
}

/// Case U+10EEEE suivie de signes diacritiques.
fn ph(marks: &[u32]) -> String {
    std::iter::once(0x10_eeee)
        .chain(marks.iter().copied())
        .map(|c| char::from_u32(c).unwrap())
        .collect()
}

const R0: u32 = 0x305;
const R1: u32 = 0x30d;
const R2: u32 = 0x30e;
const R3: u32 = 0x310;

#[track_caller]
fn sources(t: &T, expected: &[[f32; 4]]) {
    let l = t.layers();
    assert_eq!(l.len(), expected.len(), "{l:?}");
    for (p, e) in l.iter().zip(expected) {
        close(t.src(p), *e);
    }
}

#[test]
fn unicode_placeholders() {
    let mut t = put_t();
    t.put_image_id(42, 20, 20, "c=4,r=2,U=1");
    t.put_image_id(42 << 16 | 43 << 8 | 44, 10, 20, "c=4,r=2,U=1");
    sources(&t, &[]);
    // Identifiant en couleur de la palette ; deux cases voisines, puis deux
    // qui ne le sont pas.
    t.draw("\x1b[38;5;42m");
    for c in [0, 1, 0, 2] {
        t.draw(&ph(&[R0, [R0, R1, R2][c]]));
    }
    sources(
        &t,
        &[
            [0.0, 0.0, 0.5, 0.5],
            [0.0, 0.0, 0.25, 0.5],
            [0.5, 0.0, 0.75, 0.5],
        ],
    );
    t.draw("\x1b[2K\r");
    sources(&t, &[]);
    // Identifiants sur 24 bits. La seconde image est ajustée en hauteur et
    // centrée : ses deux colonnes la couvrent toute.
    t.draw(&format!("\x1b[38;2;0;0;42m{}", ph(&[R0, R0])));
    t.draw(&format!(
        "\x1b[38;2;42;43;44m{}{}",
        ph(&[R0, R1]),
        ph(&[R0, R2])
    ));
    sources(&t, &[[0.0, 0.0, 0.25, 0.5], [0.0, 0.0, 1.0, 0.5]]);
    t.draw("\x1b[2K\r\x1b[38;5;42m");
    // Colonnes et rangées sous-entendues.
    for marks in [&[R0, R0][..], &[R0], &[], &[R0], &[R1], &[], &[], &[R1, R3]] {
        t.draw(&ph(marks));
    }
    sources(&t, &[[0.0, 0.0, 1.0, 0.5], [0.0, 0.5, 1.0, 1.0]]);
    t.s.reset();
    sources(&t, &[]);
}

#[test]
fn unicode_placeholders_3rd_combining_char() {
    const B42: u32 = 0x59c;
    let mut t = put_t();
    t.put_image_id(42, 20, 20, "c=4,r=2,U=1");
    t.put_image_id((42 << 24) + 43, 20, 10, "c=4,r=1,U=1");
    // L'image 43 n'existe pas.
    t.draw("\x1b[38;2;0;0;43m");
    t.draw(&[ph(&[R0]), ph(&[]), ph(&[]), ph(&[])].concat());
    sources(&t, &[]);
    t.draw("\x1b[2K\r\x1b[38;2;0;0;42m");
    t.draw(&[ph(&[R0, R0, R0]), ph(&[R0, R1, R0])].concat());
    t.draw("\x1b[38;2;0;0;43m");
    t.draw(&[ph(&[R0, R0, B42]), ph(&[R0, R1, B42]), ph(&[R0]), ph(&[])].concat());
    let expected = [[0.0, 0.0, 0.5, 0.5], [0.0, 0.0, 1.0, 1.0]];
    sources(&t, &expected);
    // Couleurs de la palette : seize bits d'identifiant.
    t.draw("\x1b[2K\r\x1b[38;5;42m");
    t.draw(&[ph(&[R0, R0, R0]), ph(&[])].concat());
    t.draw("\x1b[38;5;43m");
    t.draw(&[ph(&[R0, R0, B42]), ph(&[]), ph(&[R0]), ph(&[])].concat());
    sources(&t, &expected);
}

#[test]
fn unicode_placeholders_multiple_placements() {
    let mut t = put_t();
    t.put_image_id(42, 20, 20, "c=1,r=1,p=1,U=1");
    t.put_ref(42, "c=2,r=1,p=22,U=1");
    t.put_ref(42, "c=4,r=2,p=44,U=1");
    sources(&t, &[]);
    t.draw("\x1b[38;5;42m");
    for (placement, n) in [(1, 1), (22, 2), (44, 4)] {
        t.draw(&format!("\x1b[58;5;{placement}m{}", ph(&[R0]).repeat(n)));
    }
    sources(
        &t,
        &[
            [0.0, 0.0, 1.0, 1.5],
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0, 0.5],
        ],
    );
}

#[test]
fn unicode_placeholders_scroll() {
    // Une image sur huit lignes, dont on fait défiler le milieu.
    let mut t = sized(8, 10, 5, 5, 10);
    t.put_image_id(42, 5, 80, "c=1,r=8,U=1");
    t.draw("\x1b[38;5;42m");
    for (y, mark) in [0x305, 0x30d, 0x30e, 0x310, 0x312, 0x33d, 0x33e, 0x33f]
        .into_iter()
        .enumerate()
    {
        t.draw(&format!("\x1b[{};1H{}", y + 1, ph(&[mark])));
    }
    // (tranche de l'image, ligne de l'écran)
    let slices = |t: &T| {
        let mut v: Vec<_> = t
            .layers()
            .iter()
            .map(|p| {
                let [l, top, r, bottom] = t.src(p);
                close([l, r, bottom - top, 0.0], [0.0, 1.0, 0.125, 0.0]);
                ((top * 8.0).round() as i32, (p.dest.y / 10.0).round() as i32)
            })
            .collect();
        v.sort_unstable();
        v
    };
    assert_eq!(slices(&t), (0..8).map(|i| (i, i)).collect::<Vec<_>>());
    t.draw("\x1b[3;6r\x1b[6;1H");
    t.index(2);
    assert_eq!(slices(&t), [(0, 0), (1, 1), (4, 2), (5, 3), (6, 6), (7, 7)]);
    t.draw("\x1b[3;1H");
    t.reverse_index(3);
    assert_eq!(slices(&t), [(0, 0), (1, 1), (4, 5), (6, 6), (7, 7)]);
}

#[test]
fn unicode_placeholders_reverse_scroll() {
    let mut t = sized(4, 10, 5, 5, 10);
    t.put_image_id(42, 5, 10, "c=1,r=1,U=1");
    let cell = format!("\x1b[38;5;42m\x1b[4;1H{}", ph(&[R0]));
    t.draw(&cell);
    assert_eq!(t.ref_rows(0), [3]);
    t.draw("\x1b[H");
    t.reverse_index(1);
    assert!(t.ref_rows(0).is_empty());
    t.draw("\x1b[4;1H");
    t.index(1);
    assert!(t.ref_rows(0).is_empty());
    // De même par CSI T.
    t.s.reset();
    t.draw(&cell);
    assert_eq!(t.ref_rows(0), [3]);
    t.draw("\x1b[2T");
    assert!(t.ref_rows(0).is_empty());
    t.draw("\x1b[4;1H");
    t.index(2);
    assert!(t.ref_rows(0).is_empty());
}

#[test]
fn unicode_placeholders_history_margins() {
    let mut t = sized(6, 10, 5, 5, 10);
    t.put_image_id(42, 5, 20, "c=1,r=2,U=1");
    let cells = format!(
        "\x1b[38;5;42m\x1b[3;1H{}\x1b[4;1H{}\x1b[39m",
        ph(&[R0]),
        ph(&[R1])
    );
    let index_lines = |t: &mut T, row: usize, n: usize| {
        t.draw(&format!("\x1b[{row}H"));
        for _ in 0..n {
            t.draw("plain");
            t.index(1);
            t.draw("\r");
        }
    };
    for region in [true, false] {
        t.s.reset();
        let bottom = if region { 5 } else { 6 };
        t.draw(&format!("\x1b[1;{bottom}r{cells}"));
        index_lines(&mut t, bottom, 5);
        assert_eq!(t.ref_rows(5).len(), 2);
        index_lines(&mut t, bottom, 6);
        assert!(t.ref_rows(5).is_empty(), "region={region}");
    }
    // Un défilement inverse ne bouge pas l'historique.
    t.s.reset();
    t.draw(&cells);
    index_lines(&mut t, 6, 5);
    assert_eq!(t.ref_rows(5), [-3, -2]);
    t.draw("\x1b[H");
    t.reverse_index(1);
    assert_eq!(t.ref_rows(5), [-3, -2]);
}

#[test]
fn unicode_placeholders_history_fill() {
    let mut t = sized(6, 10, 5, 5, 10);
    t.put_image_id(42, 5, 10, "c=1,r=1,U=1");
    let in_history = |t: &T| {
        let mut v = t.ref_rows(t.s.history.count());
        v.retain(|&r| r < 0);
        v
    };
    for region in [false, true] {
        t.s.reset();
        if region {
            t.draw("\x1b[1;5r");
        }
        let bottom = if region { 5 } else { 6 };
        t.draw(&format!("plain\r\n\x1b[38;5;42m{}\x1b[39m", ph(&[R0])));
        t.draw(&format!("\x1b[{bottom}H"));
        t.index(2);
        assert_eq!(t.history_text(0), ph(&[R0]));
        assert_eq!(in_history(&t), [-1]);
        t.draw("\x1b[1+T");
        assert_eq!(t.text(0), ph(&[R0]));
        assert!(in_history(&t).is_empty(), "region={region}");
        assert_eq!(t.ref_rows(0), [0], "region={region}");
    }

    // Placement ordinaire passé dans l'historique.
    let classic = || {
        let mut t = sized(6, 10, 5, 5, 10);
        t.put_image(5, 10, "");
        t.draw("img\x1b[6H");
        t.index(1);
        assert_eq!(t.ref_rows(1), [-1]);
        t
    };
    let mut t = classic();
    t.draw("\x1b[H");
    t.reverse_index(1);
    assert!(t.ref_rows(0).is_empty());
    assert_eq!(t.ref_rows(1), [-1]);

    // Une fenêtre agrandie reprend des lignes à l'historique.
    let mut t = classic();
    t.s.fill_enlarged_window = true;
    t.draw("\x1b[2H");
    t.s.resize(7, 10);
    assert_eq!(t.text(0), " img");
    assert_eq!(t.ref_rows(0), [0]);
}

#[test]
fn gr_scroll() {
    let mut t = put_t();
    let (lines, ynum) = (5, 5);
    t.put_image_id(0, 10, 20, "");
    assert_eq!(t.layers().len(), 1);
    t.index(lines);
    assert_eq!((t.layers().len(), t.count()), (0, 1));
    for _ in 0..ynum - 1 {
        t.index(1);
        assert_eq!((t.layers().len(), t.count()), (0, 1));
    }
    t.index(1);
    assert_eq!(t.count(), 0);

    // Avec des marges : ce qui est hors de la zone ne bouge pas.
    t.s.reset();
    t.put_image(CW, CH, "");
    t.index(lines - 1);
    t.put_image(CW, CH, "");
    t.draw("\x1b[2;4r");
    assert_eq!(t.count(), 2);
    for _ in 0..lines + ynum {
        t.index(1);
        assert_eq!(t.count(), 2);
    }
    t.reverse_index(lines);
    // Rognée par le haut.
    t.put_image_id(0, CW, 2 * CH, "z=-1");
    assert_eq!(t.count(), 3);
    close(t.src(&t.layers()[0]), [0.0, 0.0, 1.0, 1.0]);
    t.index(2);
    assert_eq!(t.layers().len(), 3);
    close(t.src(&t.layers()[0]), [0.0, 0.5, 1.0, 1.0]);
    t.index(1);
    assert_eq!(t.count(), 2);
    // Puis par le bas.
    t.reverse_index(lines);
    t.put_image_id(0, CW, 2 * CH, "z=-1");
    assert_eq!(t.count(), 3);
    close(t.src(&t.layers()[0]), [0.0, 0.0, 1.0, 1.0]);
    while t.s.cursor.y != 1 {
        t.reverse_index(1);
    }
    t.reverse_index(2);
    close(t.src(&t.layers()[0]), [0.0, 0.0, 1.0, 0.5]);
    t.reverse_index(1);
    assert_eq!(t.count(), 2);

    // Une image réduite est rognée, pas déformée (kitty #10377).
    t.s.reset();
    t.draw("\x1b[1;3r");
    t.put_image_id(0, CW, 4 * CH, "c=1,r=2");
    assert_eq!(t.count(), 1);
    close(t.src(&t.layers()[0]), [0.0, 0.0, 1.0, 1.0]);
    dest(&t, &t.layers()[0], [0.0, 0.0, 1.0, 2.0]);
    while t.s.cursor.y != 2 {
        t.index(1);
    }
    t.index(1);
    let l = t.layers();
    assert_eq!(l.len(), 1);
    close(t.src(&l[0]), [0.0, 0.5, 1.0, 1.0]);
    dest(&t, &l[0], [0.0, 0.0, 1.0, 1.0]);
    t.index(1);
    assert_eq!(t.count(), 0);
    // De même en bas.
    t.s.reset();
    t.draw("\x1b[1;3r");
    t.index(1);
    t.put_image_id(0, CW, 4 * CH, "c=1,r=2");
    while t.s.cursor.y != 0 {
        t.reverse_index(1);
    }
    t.reverse_index(1);
    let l = t.layers();
    assert_eq!(l.len(), 1);
    close(t.src(&l[0]), [0.0, 0.0, 1.0, 0.5]);
    dest(&t, &l[0], [0.0, 2.0, 1.0, 3.0]);
    t.reverse_index(1);
    assert_eq!(t.count(), 0);
    // Hauteur déduite des proportions.
    t.s.reset();
    t.draw("\x1b[1;3r");
    t.put_image_id(0, 2 * CW, 4 * CH, "c=1");
    dest(&t, &t.layers()[0], [0.0, 0.0, 1.0, 2.0]);
    while t.s.cursor.y != 2 {
        t.index(1);
    }
    t.index(1);
    let l = t.layers();
    close(t.src(&l[0]), [0.0, 0.5, 1.0, 1.0]);
    dest(&t, &l[0], [0.0, 0.0, 1.0, 1.0]);
    t.index(1);
    assert_eq!(t.count(), 0);
    t.s.reset();
    assert_eq!(t.cache(), 0);
}

#[test]
fn gr_reset() {
    let mut t = put_t();
    t.put_image(CW, CH, "");
    assert_eq!(t.layers().len(), 1);
    t.s.reset();
    assert_eq!(t.count(), 0);
    t.put_image(CW, CH, "");
    assert_eq!(t.count(), 1);
    t.index(5);
    t.s.reset();
    assert_eq!(t.count(), 1);
}

#[test]
fn gr_delete() {
    let mut t = put_t();
    let del = |t: &mut T, cmd: &str| {
        t.raw(&format!("a=d{cmd}"), "");
        t.count()
    };
    let (id, _) = t.put_image(CW, CH, "a=t");
    assert_eq!(t.count(), 1);
    assert_eq!(del(&mut t, &format!(",d=I,i={id}")), 0);
    let (a, _) = t.put_image(CW, CH, "a=t");
    let (b, _) = t.put_image(CW, CH, "a=t");
    assert_eq!(t.count(), 2);
    assert_eq!(del(&mut t, &format!(",d=R,x={a},y={b}")), 0);

    t.put_image(CW, CH, "");
    assert_eq!(del(&mut t, ""), 1);
    assert_eq!(t.layers().len(), 0);
    assert_eq!(del(&mut t, ",d=A"), 1);
    t.s.reset();
    assert_eq!(t.count(), 0);
    t.put_image(CW, CH, "");
    assert_eq!(t.count(), 1);
    assert_eq!(del(&mut t, ",d=A"), 0);
    assert_eq!(t.cache(), 0);
    let (id, _) = t.put_image(CW, CH, "");
    assert_eq!(del(&mut t, &format!(",d=I,i={id},p=7")), 1);
    assert_eq!(del(&mut t, &format!(",d=I,i={id}")), 0);
    let (id, _) = t.put_image(CW, CH, "p=9");
    assert_eq!(del(&mut t, &format!(",d=I,i={id},p=9")), 0);
    t.s.reset();
    t.put_image(CW, CH, "");
    t.put_image(CW, CH, "");
    assert_eq!(del(&mut t, ",d=C"), 2);
    t.draw("\x1b[H");
    assert_eq!(del(&mut t, ",d=C"), 1);
    assert_eq!(del(&mut t, ",d=P,x=2,y=1"), 0);
    t.put_image(CW, CH, "z=9");
    assert_eq!(del(&mut t, ",d=Z,z=9"), 0);
    for id in 1..=3 {
        t.put_image_id(id, CW, CH, "");
    }
    assert_eq!(del(&mut t, ",d=R,y=2"), 1);
    assert_eq!(del(&mut t, ",d=R,x=3,y=3"), 0);
    assert_eq!(t.cache(), 0);

    // Poser, supprimer, reposer.
    let id = 999_999;
    let keys = format!("i={id}");
    let r = |code: &str| (code.to_owned(), keys.clone());
    assert_eq!(t.put_image_id(id, CW, CH, ""), some("OK"));
    assert_eq!(t.put_ref(id, "c=0"), r("OK"));
    assert_eq!(del(&mut t, &format!(",d=i,i={id}")), 1);
    assert_eq!(t.put_ref(id, "c=0"), r("OK"));
    del(&mut t, &format!(",d=I,i={id}"));
    assert_eq!(t.put_ref(id, "c=0"), r("ENOENT"));
    assert_eq!(t.count(), 0);

    // Supprimer les placements sans libérer l'image.
    t.s.reset();
    t.put_image_id(id, CW, CH, "");
    t.put_image_id(id + 1, CW, CH, "");
    assert_eq!(del(&mut t, &format!(",d=i,i={id}")), 2);
    assert_eq!(del(&mut t, &format!(",d=I,i={}", id + 1)), 1);
}

#[test]
fn animation_frame_delete_dependents() {
    let mut t = t();
    let load = |t: &mut T| {
        t.li_ok("a=t", ABC);
        for i in *b"234" {
            t.li_ok("", [i; 36]);
        }
    };
    let control = |t: &mut T, cmd: &str| assert_eq!(t.cmd(cmd, ""), None);
    // L'image affichée supprimée, la suivante prend sa place.
    load(&mut t);
    control(&mut t, "a=a,i=1,c=3");
    assert_eq!(t.displayed(1), [b'3'; 36]);
    control(&mut t, "a=d,d=f,i=1,r=3");
    assert_eq!(t.image(1).current_frame_index, 2);
    assert_eq!(t.displayed(1), [b'4'; 36]);
    let data: Vec<_> = t.frames(1).into_iter().map(|f| f.2).collect();
    assert_eq!(data, [vec![b'2'; 36], vec![b'4'; 36]]);
    t.s.reset();
    // La première.
    load(&mut t);
    control(&mut t, "a=a,i=1,c=1");
    control(&mut t, "a=d,d=f,i=1,r=1");
    assert_eq!(t.image(1).current_frame_index, 0);
    assert_eq!(t.displayed(1), [b'2'; 36]);
    t.s.reset();
    // La dernière.
    load(&mut t);
    control(&mut t, "a=a,i=1,c=4");
    control(&mut t, "a=d,d=f,i=1,r=4");
    assert_eq!(t.image(1).current_frame_index, 2);
    assert_eq!(t.displayed(1), [b'3'; 36]);
    t.s.reset();

    // Les images posées sur une supprimée gardent leurs pixels.
    t.li_ok("a=t", ABC);
    t.li_ok("", [b'2'; 36]);
    t.li_ok("c=2,s=2,v=2", [b'4'; 12]);
    let expected = b"444444222222444444222222222222222222";
    assert_eq!(t.frames(1)[1].2, expected);
    control(&mut t, "a=d,d=f,i=1,r=2");
    assert_eq!(t.frames(1).len(), 1);
    assert_eq!(t.frames(1)[0].2, expected);
    t.s.reset();
    t.li_ok("a=t", ABC);
    t.li_ok("c=1,s=2,v=2", [b'4'; 12]);
    let expected = t.frames(1)[0].2.clone();
    control(&mut t, "a=d,d=f,i=1,r=1");
    assert_eq!(t.root(1), expected);
    assert!(t.frames(1).is_empty());
    t.s.reset();
    assert_eq!(t.cache(), 0);

    // Sans dépasser le quota.
    t.s.set_graphics_storage_limit(36 * 2);
    t.li_ok("a=t", ABC);
    for _ in 0..10 {
        t.li_ok("c=1,s=2,v=2", [b'4'; 12]);
    }
    let (root, frames, size) = (t.root(1), t.frames(1), t.cache());
    control(&mut t, "a=d,d=f,i=1,r=1");
    assert_eq!((root, frames, size), (t.root(1), t.frames(1), t.cache()));
    t.s.reset();
    assert_eq!(t.cache(), 0);
}

#[test]
fn animation_frame_loading() {
    let mut t = t();
    let ok = |t: &mut T, cmd: &str, payload: &[u8], frame: u32| {
        let r = t.li(cmd, payload).unwrap();
        assert_eq!((r.text().as_str(), r.key("i")), ("OK", Some(1)), "{cmd}");
        assert_eq!(r.key("r"), Some(frame), "{cmd}");
    };
    let f = |gap: u32, id: u32, data: &[u8]| (gap, id, data.to_vec());
    assert_eq!(t.li("", ABC).unwrap().code, "ENOENT");
    t.li_ok("a=t", ABC);
    assert_eq!(t.cache(), 36);

    assert_eq!(t.li("z=77,m=1", [b'2'; 12]), None);
    assert_eq!(t.li("z=77,m=1", [b'2'; 12]), None);
    ok(&mut t, "z=77", &[b'2'; 12], 2);
    assert_eq!(t.frames(1), [f(77, 2, &[b'2'; 36])]);
    // Retouches.
    ok(&mut t, "r=2", &[b'3'; 36], 2);
    assert_eq!(t.frames(1), [f(77, 2, &[b'3'; 36])]);
    let expand = |s: &str| -> Vec<u8> { s.bytes().flat_map(|b| [b; 3]).collect() };
    ok(&mut t, "r=2,s=2,v=2", &[b'4'; 12], 2);
    assert_eq!(t.frames(1), [f(77, 2, &expand("443344333333"))]);
    ok(&mut t, "r=2,s=2,v=2,x=1,y=1", &[b'5'; 12], 2);
    assert_eq!(t.frames(1), [f(77, 2, &expand("443345533553"))]);
    ok(&mut t, "r=2", &[b'3'; 36], 2);
    // X choisit le mélange : des pixels transparents ne font rien sans lui
    // (kitty #10379).
    let clear = [0; 48];
    ok(&mut t, "r=2,f=32", &clear, 2);
    ok(&mut t, "r=2,f=32,C=1", &clear, 2);
    assert_eq!(t.frames(1), [f(77, 2, &[b'3'; 36])]);
    ok(&mut t, "r=2,f=32,X=1", &clear, 2);
    assert_eq!(t.frames(1), [f(77, 2, &[0; 36])]);
    ok(&mut t, "r=2", &[b'3'; 36], 2);
    // Sur une image précédente.
    let mixed = b"444444333333444444333333333333333333";
    ok(&mut t, "c=2,s=2,v=2,z=101", &[b'4'; 12], 3);
    assert_eq!(t.frames(1), [f(77, 2, &[b'3'; 36]), f(101, 3, mixed)]);
    // Durées.
    let control = |t: &mut T, cmd: &str| assert_eq!(t.cmd(cmd, ""), None);
    let root_gap = |t: &T| t.image(1).root.as_ref().unwrap().gap;
    assert_eq!(root_gap(&t), 0);
    control(&mut t, "a=a,i=1,r=1,z=13");
    assert_eq!(root_gap(&t), 13);
    control(&mut t, "a=a,i=1,r=2,z=43");
    assert_eq!(t.frames(1)[0].0, 43);
    // Image courante.
    assert_eq!(t.image(1).current_frame_index, 0);
    control(&mut t, "a=a,i=1,c=2");
    assert_eq!(t.image(1).current_frame_index, 1);

    // Suppressions.
    ok(&mut t, "", &[b'5'; 36], 4);
    assert_eq!(
        t.frames(1),
        [
            f(43, 2, &[b'3'; 36]),
            f(101, 3, mixed),
            f(40, 4, &[b'5'; 36])
        ]
    );
    assert_eq!(t.image(1).current_frame_index, 1);
    control(&mut t, "a=d,d=f,i=1,r=1");
    assert_eq!(t.image(1).current_frame_index, 0);
    assert_eq!(t.root(1), [b'3'; 36]);
    assert_eq!(t.frames(1), [f(101, 3, mixed), f(40, 4, &[b'5'; 36])]);
    control(&mut t, "a=a,i=1,c=3");
    assert_eq!(t.image(1).current_frame_index, 2);
    control(&mut t, "a=d,d=f,i=1,r=2");
    assert_eq!(t.image(1).current_frame_index, 1);
    assert_eq!(t.root(1), [b'3'; 36]);
    assert_eq!(t.frames(1), [f(40, 4, &[b'5'; 36])]);
    control(&mut t, "a=d,d=f,i=1");
    assert_eq!(t.image(1).current_frame_index, 0);
    assert_eq!(t.root(1), [b'5'; 36]);
    assert!(t.frames(1).is_empty());
    control(&mut t, "a=d,d=f,i=1");
    assert_eq!(t.root(1), [b'5'; 36]);
    assert_eq!(t.count(), 1);
    control(&mut t, "a=d,d=F,i=1");
    assert_eq!((t.count(), t.cache()), (0, 0));

    // Composition.
    t.li_ok("a=t", ABC);
    assert_eq!(t.cache(), 36);
    ok(&mut t, "", &[b'2'; 36], 2);
    ok(&mut t, "", &[b'3'; 36], 3);
    assert_eq!(t.cmd("a=c,i=11", "").unwrap().code, "ENOENT");
    assert_eq!(t.cmd("a=c,i=1,r=1,c=2", "").unwrap().code, "OK");
    assert_eq!(t.frames(1), [f(40, 2, ABC), f(40, 3, &[b'3'; 36])]);
    let r = t.cmd("a=c,i=1,r=2,c=3,w=1,h=2,x=1,y=1", "").unwrap();
    assert_eq!(r.code, "OK");
    let composed = [&[b'3'; 12][..], b"333abc333333", b"333abc333333"].concat();
    assert_eq!(t.frames(1)[1], f(40, 3, &composed));

    // Composer dans une image la rend entière, au bon format.
    let mut u = self::t();
    u.li_ok("a=t,f=32", [0; 48]);
    u.li_ok("c=1,s=2,v=2,f=24", [b'R'; 12]);
    let before = u.frames(1)[0].2.clone();
    assert_eq!(before.len(), 48);
    let r = u.cmd("a=c,i=1,r=1,c=2,w=1,h=1,x=3,y=2", "").unwrap();
    assert_eq!(r.code, "OK");
    assert_eq!(u.frames(1)[0].2, before);

    // Décalages qui déborderaient 32 bits.
    for k in ["x", "y", "X", "Y"] {
        let r = t.cmd(&format!("a=c,i=1,r=1,c=2,{k}=4294967295"), "");
        assert_eq!(r.unwrap().code, "EINVAL", "{k}");
    }
}

/// Pose `over` (largeur `w`) en (`x`, `y`) sur une toile 2 × 2 noire.
fn canvas(over: &[u8], w: u32, x: u32, y: u32) -> Vec<u8> {
    let mut data = vec![0; 12];
    let h = (over.len() / 3) as u32 / w;
    compose(
        &mut Surface {
            data: &mut data[..],
            stride: 2,
            opaque: true,
            x,
            y,
        },
        &Surface {
            data: over,
            stride: w,
            opaque: true,
            x: 0,
            y: 0,
        },
        w,
        h,
        false,
    );
    data
}

#[test]
fn graphics_compose_canvas_bounds() {
    let overlay: Vec<u8> = (1..13).collect();
    assert_eq!(canvas(&overlay, 2, 0, 0), overlay);
    let big: Vec<u8> = (0..48).map(|i| i + 1).collect();
    assert_eq!(canvas(&big, 4, 0, 0), [&big[..6], &big[12..18]].concat());
    assert_eq!(canvas(&overlay, 2, 1000, 1000), [0; 12]);
    assert_eq!(canvas(&overlay, 2, u32::MAX, u32::MAX), [0; 12]);
    let mut expected = vec![0; 12];
    expected[9..].copy_from_slice(&overlay[..3]);
    assert_eq!(canvas(&overlay, 2, 1, 1), expected);
}

#[test]
fn animation_frame_long_reference_chain() {
    let mut t = t();
    t.li_ok("a=t", ABC);
    assert_eq!(t.cache(), 36);
    assert_eq!(t.li("c=1", [b'2'; 36]).unwrap().key("r"), Some(2));
    assert_eq!(t.cache(), 72);
    // La chaîne de l'image 2 est déjà trop longue : la 3 est entière.
    let r = t.li("c=2,s=2,v=2", [b'4'; 12]).unwrap();
    assert_eq!(r.key("r"), Some(3));
    let data = b"444444222222444444222222222222222222";
    assert_eq!(
        t.frames(1),
        [(40, 2, vec![b'2'; 36]), (40, 3, data.to_vec())]
    );
    assert_eq!(t.cache(), 108);
}

#[test]
fn animation_frame_chunked_loading() {
    let mut t = t();
    t.li_ok("a=t", ABC);
    let chunked = |t: &mut T, c: u8, cont: &str, cmd: &str| {
        assert_eq!(t.li(&format!("{cmd},m=1"), [c; 12]), None);
        assert_eq!(t.cmd(&format!("{cont}m=1"), [c; 12]), None);
        t.cmd(&format!("{cont}m=0"), [c; 12])
    };
    let ok = |r: Option<Response>, frame: u32| {
        let r = r.unwrap();
        assert_eq!(
            (r.text().as_str(), r.key("i"), r.key("r")),
            ("OK", Some(1), Some(frame))
        );
    };
    ok(chunked(&mut t, b'2', "", "z=77"), 2);
    assert_eq!(t.root(1), ABC);
    assert_eq!(t.frames(1), [(77, 2, vec![b'2'; 36])]);
    // r= n'est que dans la première commande.
    ok(chunked(&mut t, b'3', "", "r=2"), 2);
    assert_eq!(t.frames(1), [(77, 2, vec![b'3'; 36])]);
    ok(chunked(&mut t, b'4', "a=f,", ""), 3);
    ok(chunked(&mut t, b'5', "a=f,", "r=3"), 3);
    assert_eq!(t.root(1), ABC);
    assert_eq!(
        t.frames(1),
        [(77, 2, vec![b'3'; 36]), (40, 3, vec![b'5'; 36])]
    );
    ok(chunked(&mut t, b'6', "a=f,i=1,", "r=3"), 3);
    // q=1 tait les succès, pas les échecs ; q=2 tait tout.
    assert_eq!(chunked(&mut t, b'7', "a=f,", "q=1"), None);
    assert_eq!(t.li("m=1,q=1", [b'8'; 12]), None);
    let r = t.cmd("a=f,m=0", "").unwrap();
    assert_eq!((&*r.code, r.key("i")), ("ENODATA", Some(1)));
    assert_eq!(t.li("m=1,q=2", [b'8'; 12]), None);
    assert_eq!(t.cmd("a=f,m=0", ""), None);
}

#[test]
fn graphics_quota_enforcement() {
    let mut t = t();
    t.s.set_graphics_storage_limit(36 * 2);
    t.li_ok("a=T", ABC);
    t.li_ok("a=T,i=2", ABC);
    assert_eq!((t.cache(), t.count()), (72, 2));
    t.li_ok("a=T,i=3", ABC);
    assert_eq!((t.cache(), t.count()), (72, 2));
    for i in 0..8 {
        t.li_ok("i=2", [b'0' + i; 36]);
    }
    assert_eq!(t.li("i=2", [b'x'; 36]).unwrap().code, "ENOSPC");
    // Une retouche ne compte pas.
    t.li_ok("r=2,s=2,v=2,i=2", [b'4'; 12]);
    t.s.reset();
    assert_eq!((t.count(), t.cache()), (0, 0));
}

#[test]
fn transient_image_preferential_eviction() {
    let mut t = t();
    t.s.set_graphics_storage_limit(36 * 2);
    t.li_ok("a=T,i=1", ABC);
    t.li_ok("a=T,i=2,N=1", ABC);
    assert_eq!(t.count(), 2);
    t.li_ok("a=T,i=3", ABC);
    assert_eq!(t.count(), 2);
    assert_eq!(t.g().by_client_id(2), None);
    assert!(t.g().by_client_id(1).is_some() && t.g().by_client_id(3).is_some());
}

// Propres à ce portage {{{

#[test]
fn malformed_commands() {
    let mut t = t();
    for (cmd, msg) in [
        ("b=1", "invalid key character: 0x62"),
        ("a", "no = after key"),
        ("a+t", "no = after key, found: 0x2b instead"),
        ("a=w", "unknown flag value for action: 0x77"),
        ("o=x", "unknown flag value for compressed: 0x78"),
        ("a=", "expecting a flag value"),
        ("s=", "expecting an integer value"),
        ("s=x", "expecting an integer value for key: s"),
        ("z=-", "expecting an integer value"),
        ("s=4294967296", "number is too large"),
        ("z=2147483648", "number is too large"),
        // Dix chiffres au plus : le onzième est de trop.
        (
            "s=12345678901",
            "expecting a , or semi-colon after a value, found: 0x31",
        ),
        (
            "s=1x",
            "expecting a , or semi-colon after a value, found: 0x78",
        ),
    ] {
        t.s.take_events();
        assert_eq!(t.raw(cmd, "abcd"), "");
        assert_eq!(
            t.s.take_events(),
            [ScreenEvent::ParseError(format!(
                "Malformed GraphicsCommand control block, {msg}"
            ))],
            "{cmd}"
        );
    }
    let (g, data) = GraphicsCommand::parse(b"Gz=-2147483648,a=T;YWI=").unwrap();
    assert_eq!(
        (g.z_index, g.action, &data[..]),
        (i32::MIN, b'T', &b"ab"[..])
    );
    // Remplissage absent, puis octet étranger.
    assert_eq!(command::base64_decode(b"YWI"), b"ab");
    assert_eq!(command::base64_decode(b"YWJj!YWJj"), b"abc");
}

#[test]
fn bounded_loads() {
    let mut t = t();
    assert!(t.pl("", "s=10001,v=1").unwrap().starts_with("EINVAL:"));
    assert!(t.pl("", "s=0,v=1").unwrap().starts_with("EINVAL:"));
    assert_eq!(
        t.pl("a", "s=1,v=1,f=8"),
        some("EINVAL:Unknown image format: 8")
    );
    assert_eq!(t.pl([0; 64], "s=1,v=1,f=32"), some("EFBIG:Too much data"));
    // Bombe : bien plus que la taille annoncée.
    let bomb = zlib(&vec![0; 4 << 20]);
    assert!(t.pl(&bomb, "s=2,v=2,o=z").unwrap().starts_with("E"));
    // Trop court, tronqué, corrompu.
    for data in [zlib(&[0; 8]), zlib(&byte_block(16))[..9].to_vec()] {
        assert!(t.pl(&data, "s=2,v=2,o=z").unwrap().starts_with("EINVAL:"),);
    }
    assert!(t.pl("abcd", "s=2,v=2,o=z").unwrap().starts_with("EINVAL:"));
    // Un PNG aux dimensions énormes est refusé avant d'allouer.
    let mut big = png(png::ColorType::Rgba, 1, 1, &[0; 4], None);
    big[16..20].copy_from_slice(&20_000u32.to_be_bytes());
    assert!(t.pl(&big, "f=100").unwrap().starts_with('E'));
    assert_eq!(t.g().load.buf.capacity(), 0);
}

#[test]
fn no_panic_on_extreme_values() {
    let mut t = put_t();
    t.put_image_id(1, 10, 20, "");
    let big = u32::MAX;
    for extra in [
        format!("c={big},r={big}"),
        format!("c={big}"),
        format!("r={big}"),
        format!("x={big},y={big},w={big},h={big}"),
        format!("X={big},Y={big}"),
        format!("p=1,P=1,H={},V={}", i32::MIN, i32::MAX),
        format!("p=2,P=1,Q=1,H={},V={}", i32::MIN, i32::MAX),
        format!("U=1,c={big},r={big}"),
    ] {
        t.put_ref(1, &extra);
        t.draw(&format!("\x1b[38;5;1m{}", ph(&[0x1d244, 0x1d244, 0x1d244])));
        t.layers();
        t.s.resize(3, 4);
        t.index(3);
        t.reverse_index(3);
        t.s.resize(5, 10);
        t.s.image_placements(usize::MAX);
    }
    t.li_ok("a=t", ABC);
    t.li(&format!("x={big},y={big}"), ABC);
    t.li(&format!("r=1,x={big},y={big}"), ABC);
    t.li(&format!("r={big},c={big}"), ABC);
    t.cmd(
        &format!("a=a,i=1,c={big},r={big},z={},v={big}", i32::MIN),
        "",
    );
    t.cmd(&format!("a=d,d=f,i=1,r={big}"), "");
    for d in "aAcCfFiInNpPqQrRxXyYzZ".chars() {
        t.cmd(&format!("a=d,d={d},x={big},y={big}"), "");
        t.cmd(&format!("a=d,d={d},x=0,y=0,i=1"), "");
    }
}

/// Commandes au hasard, mêlées à du texte et à des défilements : rien ne
/// doit paniquer, et les comptes doivent rester justes.
#[test]
fn random_commands() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut rnd = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut t = put_t();
    t.s.set_graphics_storage_limit(4000);
    for _ in 0..20_000 {
        match rnd(12) {
            0 => t.index(rnd(4) as usize),
            1 => t.reverse_index(rnd(4) as usize),
            2 => {
                let (a, b) = (1 + rnd(5), 1 + rnd(5));
                t.draw(&format!("\x1b[{a};{b}r\x1b[{b};{a}H"));
            }
            3 => {
                let seq = [
                    "\x1b[2J",
                    "\x1b[3J",
                    "\x1b[2+T",
                    "\x1b[?1049h",
                    "\x1b[?1049l",
                ];
                t.draw(seq[rnd(5) as usize]);
            }
            4 => t.s.resize(1 + rnd(8) as usize, 1 + rnd(12) as usize),
            5 => {
                let marks = [R0, R1, R2, 0x1d244];
                let m: Vec<u32> = (0..rnd(4)).map(|_| marks[rnd(4) as usize]).collect();
                t.draw(&format!("\x1b[38;5;{}m{}", rnd(4), ph(&m)));
            }
            6 => {
                t.s.cell_width = rnd(30) as usize;
                let now = Instant::now() + std::time::Duration::from_secs(rnd(5));
                t.s.tick_animations(now);
            }
            _ => {
                let action = ["t", "T", "T", "q", "p", "d", "f", "f", "a", "c"];
                let mut cmd = format!("a={}", action[rnd(10) as usize]);
                for k in "fmiIpqwhxyvsScrXYzCUPQNHV".chars() {
                    if rnd(4) != 0 {
                        continue;
                    }
                    let v = match rnd(10) {
                        0 => rnd(1 << 31),
                        _ => rnd(5),
                    };
                    let v = if k == 'f' {
                        [24, 32, 100][rnd(3) as usize]
                    } else {
                        v
                    };
                    cmd += &format!(",{k}={v}");
                }
                if rnd(3) == 0 {
                    let d = b"aicnpqrxyzfAICNPQRXYZF"[rnd(22) as usize];
                    cmd += &format!(",d={}", char::from(d));
                }
                if rnd(2) == 0 {
                    cmd += ",f=24,s=2,v=3,i=1";
                }
                t.raw(&cmd, vec![b'x'; 18]);
            }
        }
        t.s.image_placements(rnd(6) as usize);
        t.count();
    }
}

#[test]
fn animation_advances() {
    use std::time::Duration;
    let mut t = t();
    t.li_ok("a=T,C=1", ABC);
    t.li_ok("z=50", [b'2'; 36]);
    t.li_ok("z=-1", [b'3'; 36]);
    t.li_ok("z=70", [b'4'; 36]);
    assert_eq!(t.s.next_animation_deadline(), None);
    t.cmd("a=a,i=1,r=1,z=30", "");
    t.cmd("a=a,i=1,s=3,v=3", "");
    let first = t.layers()[0];
    let mut seen = Vec::new();
    let mut at = t.s.next_animation_deadline().unwrap();
    assert!(!t.s.tick_animations(at - Duration::from_millis(1)));
    while let Some(next) = t.s.next_animation_deadline() {
        seen.push((t.displayed(1)[0], (next - at).as_millis()));
        at = next;
        assert!(t.s.tick_animations(at));
    }
    // L'image sans durée est sautée ; deux boucles, arrêt sur la dernière.
    assert_eq!(
        seen,
        [(b'a', 0), (b'2', 50), (b'4', 70), (b'a', 30), (b'2', 50)]
    );
    assert_eq!(t.displayed(1), [b'4'; 36]);
    let last = t.layers()[0];
    assert_eq!(first.image, last.image);
    assert_ne!(first.revision, last.revision);
    let px = t.s.image_pixels(last.image).unwrap();
    assert_eq!((px.width, px.height, px.revision), (4, 3, last.revision));
    assert_eq!(px.rgba[..8], [b'4', b'4', b'4', 255, b'4', b'4', b'4', 255]);
    assert!(Arc::ptr_eq(
        &px.rgba,
        &t.s.image_pixels(last.image).unwrap().rgba
    ));
    // Hors de la vue, rien ne tourne.
    t.cmd("a=a,i=1,s=3,v=1", "");
    assert!(t.s.next_animation_deadline().is_some());
    t.s.scrolled_by = 0;
    t.draw("\x1b[5H");
    t.index(5);
    assert_eq!(t.s.next_animation_deadline(), None);
    t.s.scrolled_by = 5;
    assert!(t.s.next_animation_deadline().is_some());
}

#[test]
fn alternate_screen_has_its_own_images() {
    let mut t = put_t();
    t.put_image(CW, CH, "");
    let main = t.layers();
    t.draw("\x1b[?1049h");
    assert!(t.layers().is_empty());
    t.put_image(CW, CH, "");
    let alt = t.layers();
    assert_eq!(alt.len(), 1);
    assert_ne!(main[0].image, alt[0].image);
    assert!(t.s.image_pixels(main[0].image).is_some());
    t.draw("\x1b[?1049l");
    assert_eq!(t.layers(), main);
    t.draw("\x1b[?1049h");
    assert!(t.layers().is_empty());
    assert!(t.s.image_pixels(alt[0].image).is_none());
}

#[test]
fn cell_size_change_rescales() {
    let mut t = put_t();
    t.put_image(20, 40, "");
    assert_eq!(t.layers()[0].dest.height, 40.0);
    t.put_ref(1, "c=2,r=1");
    t.s.cell_width = 20;
    t.s.cell_height = 40;
    let l = t.layers();
    // À la taille naturelle, puis en cellules.
    assert_eq!((l[0].dest.width, l[0].dest.height), (20.0, 40.0));
    assert_eq!((l[1].dest.width, l[1].dest.height), (40.0, 40.0));
    // L'étendue en cellules a suivi : la première n'a plus qu'une ligne.
    t.index(5);
    t.raw("a=d,d=y,y=1", "");
    let img = t.image(1);
    assert_eq!(img.refs.values().next().unwrap().effective_num_rows, 1);
}

#[test]
fn erase_removes_images() {
    let mut t = put_t();
    t.put_image(CW, CH, "");
    t.draw("\x1b[2J");
    assert_eq!(t.count(), 0);
    t.put_image(CW, CH, "");
    t.draw("\x1b[5H");
    t.index(5);
    t.draw("\x1b[2J");
    assert_eq!(t.count(), 1);
    t.draw("\x1b[3J");
    assert_eq!(t.count(), 0);
}

// }}}
