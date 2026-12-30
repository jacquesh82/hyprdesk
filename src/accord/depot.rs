//! Page du téléphone : prendre la photo de la mire et l'envoyer au bureau.
//!
//! Le serveur ne vit que le temps de l'accord, ne répond qu'au réseau local,
//! exige le jeton du QR (neuf à chaque fois), et n'accepte qu'une chose : une
//! image, bornée en taille, gardée en mémoire et jamais écrite sur le disque.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

use super::PHOTO_MAX;
use crate::panorama::cast::{Reply, Request, lan_ip, parse_head, private};

/// Port de la page ; déjà pris, le système en choisit un autre.
const PORT: u16 = 8548;
/// Temps laissé à l'envoi d'une photo.
const DELAI: Duration = Duration::from_secs(90);

#[derive(Debug, Clone)]
pub enum Evenement {
    /// Adresse de la page, à montrer en QR.
    Pret(String),
    /// Le téléphone a ouvert la page.
    Ouvert,
    Photo(Arc<Vec<u8>>),
    /// Pas de réseau local, port refusé.
    Impossible(String),
}

/// Jeton d'un accord.
pub fn jeton() -> String {
    (0..24)
        .map(|_| char::from_digit(rand::random_range(0..36u32), 36).unwrap_or('0'))
        .collect()
}

/// Sert la page tant que le flux est écouté.
// `Subscription::run_with` donne une référence au type gardé : `&String`.
#[allow(clippy::ptr_arg)]
pub fn flux(jeton: &String) -> impl Stream<Item = Evenement> + use<> {
    let jeton = jeton.clone();
    iced::stream::channel(
        8,
        async move |mut out: iced::futures::channel::mpsc::Sender<Evenement>| {
            let ecoute = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)).await {
                Ok(l) => Ok(l),
                Err(_) => TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await,
            };
            let (ecoute, port) = match ecoute.and_then(|l| l.local_addr().map(|a| (l, a.port()))) {
                Ok(l) => l,
                Err(e) => {
                    let _ = out.send(Evenement::Impossible(e.to_string())).await;
                    return std::future::pending().await;
                }
            };
            let depart = match lan_ip() {
                Some(ip) => Evenement::Pret(format!("http://{ip}:{port}/?k={jeton}")),
                None => Evenement::Impossible(
                    crate::i18n::tr("aucun réseau local pour joindre le téléphone").to_string(),
                ),
            };
            let _ = out.send(depart).await;
            // Un navigateur ouvre des connexions d'avance, sans rien y dire :
            // elles ne doivent pas faire attendre la photo. Tout s'arrête avec
            // le flux (JoinSet).
            let mut services = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    Some(recu) = services.join_next(), if !services.is_empty() => {
                        if let Ok(Some(e)) = recu {
                            let _ = out.send(e).await;
                        }
                    }
                    venu = ecoute.accept(), if services.len() < 6 => {
                        let Ok((mut s, pair)) = venu else {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue;
                        };
                        let jeton = jeton.clone();
                        services.spawn(async move {
                            tokio::time::timeout(DELAI, servir(&mut s, pair, &jeton))
                                .await
                                .ok()
                                .flatten()
                        });
                    }
                }
            }
        },
    )
}

/// En-têtes d'une requête, et le début du corps lu avec eux.
async fn lire_tete(s: &mut TcpStream) -> Option<(Request, Vec<u8>)> {
    let mut lu = Vec::with_capacity(4096);
    let mut bloc = [0u8; 4096];
    loop {
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut bloc))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            return None;
        }
        lu.extend_from_slice(&bloc[..n]);
        if let Some(i) = lu.windows(4).position(|w| w == b"\r\n\r\n") {
            let r = parse_head(&String::from_utf8_lossy(&lu[..i]))?;
            return Some((r, lu.split_off(i + 4)));
        }
        if lu.len() > 32 * 1024 {
            return None;
        }
    }
}

async fn servir(s: &mut TcpStream, pair: SocketAddr, jeton: &str) -> Option<Evenement> {
    if !private(pair.ip()) {
        return None;
    }
    let (r, mut corps) = lire_tete(s).await?;
    if r.query("k") != Some(jeton) {
        Reply::empty("403 Forbidden").send(s).await;
        return None;
    }
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/") => {
            Reply::new("200 OK", "text/html; charset=utf-8", page())
                .send(s)
                .await;
            Some(Evenement::Ouvert)
        }
        ("POST", "/photo") => {
            let taille: usize = r.header("content-length").and_then(|v| v.parse().ok())?;
            if taille == 0 || taille > PHOTO_MAX {
                Reply::empty("413 Payload Too Large").send(s).await;
                return None;
            }
            corps.truncate(taille);
            let mut bloc = vec![0u8; 64 * 1024];
            while corps.len() < taille {
                let n = s.read(&mut bloc).await.ok()?;
                if n == 0 {
                    return None;
                }
                let reste = taille - corps.len();
                corps.extend_from_slice(&bloc[..n.min(reste)]);
            }
            Reply::empty("200 OK").send(s).await;
            Some(Evenement::Photo(Arc::new(corps)))
        }
        _ => {
            Reply::empty("404 Not Found").send(s).await;
            None
        }
    }
}

/// Page du téléphone. La photo est ramenée à 4096 px et en JPEG par le
/// téléphone lui-même, qui sait lire ses propres formats (HEIC).
fn page() -> String {
    let tr = crate::i18n::tr;
    let js = |s: &str| {
        serde_json::to_string(tr(s))
            .unwrap_or_default()
            .replace('<', "\\u003c")
    };
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{titre}</title><style>
body{{font:17px/1.45 system-ui,sans-serif;background:#16171c;color:#eee;margin:0;padding:28px 22px;max-width:34em}}
h1{{font-size:1.35em;margin:0 0 .6em}}li{{margin:.5em 0}}ol{{padding-left:1.3em}}
label{{display:block;text-align:center;background:#f0a848;color:#1a1208;font-weight:600;border-radius:14px;padding:18px;margin:26px 0 14px}}
label.second{{background:#2b2d36;color:#eee;margin-top:0}}
input{{position:absolute;opacity:0;width:1px;height:1px}}#etat{{min-height:3em}}
</style></head><body><h1>{titre}</h1><ol><li>{un}</li><li>{deux}</li><li>{trois}</li></ol>
<label>{prendre}<input type="file" accept="image/*" capture="environment"></label>
<label class="second">{choisir}<input type="file" accept="image/*"></label>
<p id="etat" role="status"></p><script>
const etat=document.getElementById('etat');
async function reduire(f){{try{{const b=await createImageBitmap(f);const k=Math.min(1,4096/Math.max(b.width,b.height));
const c=document.createElement('canvas');c.width=Math.round(b.width*k);c.height=Math.round(b.height*k);
c.getContext('2d').drawImage(b,0,0,c.width,c.height);
return await new Promise(r=>c.toBlob(j=>r(j||f),'image/jpeg',0.93))}}catch(e){{return f}}}}
for(const i of document.querySelectorAll('input'))i.onchange=async()=>{{const f=i.files[0];i.value='';if(!f)return;
etat.textContent={envoi};
try{{const r=await fetch('/photo'+location.search,{{method:'POST',body:await reduire(f)}});
etat.textContent=r.ok?{recue}:{refusee}}}catch(e){{etat.textContent={refusee}}}}};
</script></body></html>"#,
        titre = tr("Accorder deux écrans"),
        un = tr("Placez-vous là où vous travaillez, les deux écrans devant vous."),
        deux = tr(
            "Cadrez les huit codes et les deux échelles de gris, sans reflet ni zoom numérique."
        ),
        trois = tr("Attendez la mise au point, puis prenez la photo."),
        prendre = tr("Prendre la photo"),
        choisir = tr("Choisir une photo"),
        envoi = js("Envoi…"),
        recue = js("Photo reçue : la suite est sur l'écran."),
        refusee = js("Envoi refusé. L'accord est-il encore ouvert sur le bureau ?"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    async fn demander(texte: &[u8]) -> (Option<Evenement>, String) {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let adresse = l.local_addr().unwrap();
        let texte = texte.to_vec();
        let client = tokio::spawn(async move {
            let mut c = TcpStream::connect(adresse).await.unwrap();
            c.write_all(&texte).await.unwrap();
            let mut out = Vec::new();
            let _ = c.read_to_end(&mut out).await;
            String::from_utf8_lossy(&out).into_owned()
        });
        let (mut s, pair) = l.accept().await.unwrap();
        let e = servir(&mut s, pair, "bon").await;
        drop(s);
        (e, client.await.unwrap())
    }

    #[tokio::test]
    async fn sans_le_jeton_rien_n_entre() {
        for r in [
            "GET / HTTP/1.1\r\n\r\n",
            "GET /?k=faux HTTP/1.1\r\n\r\n",
            "POST /photo?k=faux HTTP/1.1\r\nContent-Length: 3\r\n\r\nabc",
        ] {
            let (e, rep) = demander(r.as_bytes()).await;
            assert!(e.is_none());
            assert!(rep.starts_with("HTTP/1.1 403"), "{rep}");
        }
    }

    #[tokio::test]
    async fn la_photo_arrive_entiere_et_bornee() {
        let (e, rep) =
            demander(b"POST /photo?k=bon HTTP/1.1\r\nContent-Length: 5\r\n\r\nphoto-en-trop").await;
        assert!(rep.starts_with("HTTP/1.1 200"), "{rep}");
        assert!(matches!(e, Some(Evenement::Photo(p)) if p.as_slice() == b"photo"));
        let trop = format!(
            "POST /photo?k=bon HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            PHOTO_MAX + 1
        );
        let (e, rep) = demander(trop.as_bytes()).await;
        assert!(e.is_none() && rep.starts_with("HTTP/1.1 413"), "{rep}");
    }

    #[tokio::test]
    async fn la_page_s_ouvre_avec_le_jeton() {
        let (e, rep) = demander(b"GET /?k=bon HTTP/1.1\r\n\r\n").await;
        assert!(matches!(e, Some(Evenement::Ouvert)));
        assert!(rep.contains("capture=\"environment\""));
    }
}
