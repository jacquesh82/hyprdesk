//! Appels D-Bus courts et bloquants, pour le code hors de tokio (MLG-624).
//!
//! Ils remplacent `busctl`, un outil de systemd absent des systèmes à
//! elogind : le même code sert partout. Chaque appel ouvre sa connexion dans
//! un fil à lui : il peut partir de n'importe où, même d'un fil du runtime
//! du démon (où un `block_on` paniquerait), et un bus muet ne retient
//! personne au-delà de [`DÉLAI`].

use std::future::Future;
use std::time::Duration;

use zbus::proxy::{CacheProperties, MethodFlags};
use zbus::zvariant::{DynamicDeserialize, DynamicType, OwnedValue};

/// Attente au plus d'un appel (celle de `busctl --timeout=3`).
const DÉLAI: Duration = Duration::from_secs(3);
/// Objets relevés au plus par [`arbre`].
const OBJETS_MAX: usize = 4096;

const DBUS: &str = "org.freedesktop.DBus";
const DBUS_CHEMIN: &str = "/org/freedesktop/DBus";

/// Le bus à qui parler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    Session,
    Système,
}

/// Un service qui ne tourne pas est-il démarré pour répondre ?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    Permise,
    Jamais,
}

/// L'objet visé : nom sur le bus, chemin, interface.
#[derive(Debug, Clone, Copy)]
pub struct Cible<'a> {
    pub nom: &'a str,
    pub chemin: &'a str,
    pub iface: &'a str,
}

/// Mène `f` à son terme dans un fil à part.
fn mener<T: Send>(f: impl Future<Output = Result<T, String>> + Send) -> Result<T, String> {
    std::thread::scope(|s| {
        s.spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?
                .block_on(f)
        })
        .join()
        .unwrap_or_else(|_| Err("bus : appel interrompu".into()))
    })
}

async fn borné<T>(
    délai: Duration, f: impl Future<Output = zbus::Result<T>>
) -> Result<T, String> {
    match tokio::time::timeout(délai, f).await {
        Ok(r) => r.map_err(|e| e.to_string()),
        Err(_) => Err(format!("bus : sans réponse après {} s", délai.as_secs())),
    }
}

async fn connexion(bus: Bus) -> Result<zbus::Connection, String> {
    borné(DÉLAI, async {
        match bus {
            Bus::Session => zbus::Connection::session().await,
            Bus::Système => zbus::Connection::system().await,
        }
    })
    .await
}

async fn appel<B, R>(
    délai: Duration,
    conn: &zbus::Connection,
    activation: Activation,
    cible: Cible<'_>,
    méthode: &str,
    corps: &B,
) -> Result<R, String>
where
    B: serde::Serialize + DynamicType,
    R: for<'d> DynamicDeserialize<'d>,
{
    borné(délai, async {
        let p = zbus::proxy::Builder::<zbus::Proxy<'_>>::new(conn)
            .destination(cible.nom)?
            .path(cible.chemin)?
            .interface(cible.iface)?
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        match activation {
            Activation::Permise => p.call(méthode, corps).await,
            Activation::Jamais => p
                .call_with_flags(méthode, MethodFlags::NoAutoStart.into(), corps)
                .await?
                .ok_or(zbus::Error::InvalidReply),
        }
    })
    .await
}

/// Appelle `méthode` et rend sa réponse.
pub fn appeler<B, R>(
    bus: Bus,
    activation: Activation,
    cible: Cible<'_>,
    méthode: &str,
    corps: &B,
) -> Result<R, String>
where
    B: serde::Serialize + DynamicType + Sync,
    R: for<'d> DynamicDeserialize<'d> + Send,
{
    appeler_sous(DÉLAI, bus, activation, cible, méthode, corps)
}

/// [`appeler`], réponse attendue `délai` au plus : pour un geste qui peut
/// demander un mot de passe.
pub fn appeler_sous<B, R>(
    délai: Duration,
    bus: Bus,
    activation: Activation,
    cible: Cible<'_>,
    méthode: &str,
    corps: &B,
) -> Result<R, String>
where
    B: serde::Serialize + DynamicType + Sync,
    R: for<'d> DynamicDeserialize<'d> + Send,
{
    mener(async move {
        let conn = connexion(bus).await?;
        appel(délai, &conn, activation, cible, méthode, corps).await
    })
}

/// Une propriété de l'objet, si elle existe et a le type voulu.
pub fn propriété<T>(bus: Bus, activation: Activation, cible: Cible<'_>, nom: &str) -> Option<T>
where
    T: TryFrom<OwnedValue>,
{
    let valeur: OwnedValue = appeler(
        bus,
        activation,
        Cible {
            iface: "org.freedesktop.DBus.Properties",
            ..cible
        },
        "Get",
        &(cible.iface, nom),
    )
    .ok()?;
    T::try_from(valeur).ok()
}

/// Le nom a-t-il un propriétaire sur le bus de session ? Sans activation.
pub fn a_un_propriétaire(nom: &str) -> bool {
    appeler(
        Bus::Session,
        Activation::Jamais,
        Cible {
            nom: DBUS,
            chemin: DBUS_CHEMIN,
            iface: DBUS,
        },
        "NameHasOwner",
        &nom,
    )
    .unwrap_or(false)
}

/// Le pid du programme qui tient `nom` (unique ou connu) sur le bus de
/// session ; `None` si personne ne le tient. Sans activation.
pub fn pid_du_nom(nom: &str) -> Option<u32> {
    appeler(
        Bus::Session,
        Activation::Jamais,
        Cible {
            nom: DBUS,
            chemin: DBUS_CHEMIN,
            iface: DBUS,
        },
        "GetConnectionUnixProcessID",
        &nom,
    )
    .ok()
}

/// Le pid et le nom court (`/proc/<pid>/comm`) du programme qui tient `nom`.
pub fn teneur(nom: &str) -> Option<(u32, String)> {
    let pid = pid_du_nom(nom)?;
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let comm = comm.trim();
    (!comm.is_empty()).then(|| (pid, comm.to_string()))
}

/// Démarre le service `nom` par le bus de session, et attend qu'il prenne son
/// nom. Déjà là : rien.
pub fn démarrer(nom: &str) -> Result<(), String> {
    appeler_sous::<_, u32>(
        Duration::from_secs(10),
        Bus::Session,
        Activation::Jamais,
        Cible {
            nom: DBUS,
            chemin: DBUS_CHEMIN,
            iface: DBUS,
        },
        "StartServiceByName",
        &(nom, 0u32),
    )
    .map(|_| ())
}

/// Relance le service activable `nom` s'il tourne : SIGTERM à son programme,
/// puis démarrage par le bus une fois le nom libéré. Vaut pour tout init : le
/// bus le lance lui-même, ou le confie à son unité.
pub fn relancer(nom: &str) -> Result<(), String> {
    let Some(pid) = pid_du_nom(nom) else {
        return Ok(());
    };
    // SAFETY : signal au programme qui tient le nom sur le bus de l'utilisateur.
    if unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } == -1 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let fin = std::time::Instant::now() + Duration::from_secs(5);
    while pid_du_nom(nom) == Some(pid) {
        if std::time::Instant::now() >= fin {
            return Err(format!("pid {pid} ne s'arrête pas"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    démarrer(nom)
}

/// Le service répond-il à `Ping` ? Démarré au besoin par le bus.
pub fn répond(nom: &str, chemin: &str) -> bool {
    appeler::<_, ()>(
        Bus::Session,
        Activation::Permise,
        Cible {
            nom,
            chemin,
            iface: "org.freedesktop.DBus.Peer",
        },
        "Ping",
        &(),
    )
    .is_ok()
}

/// Ce qu'un objet dit de lui : ses interfaces et les noms de ses enfants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Introspection {
    pub interfaces: Vec<String>,
    pub enfants: Vec<String>,
}

/// Valeur de l'attribut `name` d'une balise (`interface name="x"`).
fn attribut_name(balise: &str) -> Option<String> {
    let mut reste = balise;
    loop {
        let i = reste.find("name")?;
        let avant = reste[..i].chars().next_back();
        let suite = reste[i + 4..].trim_start();
        if avant.is_some_and(char::is_whitespace)
            && let Some(v) = suite.strip_prefix('=')
        {
            let v = v.trim_start();
            let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            return v[1..].split(q).next().map(str::to_string);
        }
        reste = &reste[i + 4..];
    }
}

/// Lit la réponse XML de `Introspect` : les interfaces de l'objet et ses
/// enfants directs. Ce qu'un enfant décrit de lui-même est ignoré.
pub fn lire_introspection(xml: &str) -> Introspection {
    let mut out = Introspection::default();
    let mut profondeur = 0usize;
    let mut reste = xml;
    while let Some(i) = reste.find('<') {
        reste = &reste[i + 1..];
        if let Some(r) = reste.strip_prefix("!--") {
            reste = r.find("-->").map_or("", |j| &r[j + 3..]);
            continue;
        }
        // Fin de la balise, hors des valeurs entre guillemets.
        let mut guillemet = None;
        let Some(fin) = reste.char_indices().find_map(|(j, c)| match guillemet {
            Some(q) => {
                if c == q {
                    guillemet = None;
                }
                None
            }
            None if matches!(c, '"' | '\'') => {
                guillemet = Some(c);
                None
            }
            None => (c == '>').then_some(j),
        }) else {
            break;
        };
        let balise = &reste[..fin];
        reste = &reste[fin + 1..];
        match balise.split([' ', '\t', '\n', '\r', '/']).next() {
            Some("node") => {
                if profondeur == 1
                    && let Some(n) = attribut_name(balise)
                {
                    out.enfants.push(n);
                }
                if !balise.ends_with('/') {
                    profondeur += 1;
                }
            }
            Some("interface") if profondeur == 1 => out.interfaces.extend(attribut_name(balise)),
            // « /node » : le premier morceau est vide.
            Some("") if balise.trim_end() == "/node" => profondeur = profondeur.saturating_sub(1),
            _ => {}
        }
    }
    out
}

async fn introspecter_par(
    conn: &zbus::Connection,
    activation: Activation,
    nom: &str,
    chemin: &str,
) -> Result<Introspection, String> {
    let xml: String = appel(
        DÉLAI,
        conn,
        activation,
        Cible {
            nom,
            chemin,
            iface: "org.freedesktop.DBus.Introspectable",
        },
        "Introspect",
        &(),
    )
    .await?;
    Ok(lire_introspection(&xml))
}

/// Les interfaces d'un objet du bus de session ; `None` : muet.
pub fn interfaces(activation: Activation, nom: &str, chemin: &str) -> Option<Vec<String>> {
    mener(async move {
        let conn = connexion(Bus::Session).await?;
        introspecter_par(&conn, activation, nom, chemin).await
    })
    .ok()
    .map(|i| i.interfaces)
}

/// Chemin de l'enfant `enfant` de `parent`.
fn sous(parent: &str, enfant: &str) -> String {
    format!("{}/{enfant}", parent.trim_end_matches('/'))
}

/// Les chemins des objets de `nom`, un par ligne, racine comprise. Sans
/// activation : `None` si personne ne tient le nom.
pub fn arbre(nom: &str) -> Option<String> {
    mener(async move {
        let conn = connexion(Bus::Session).await?;
        let mut vus: Vec<String> = vec!["/".into()];
        let mut i = 0;
        while i < vus.len() && vus.len() < OBJETS_MAX {
            let chemin = vus[i].clone();
            match introspecter_par(&conn, Activation::Jamais, nom, &chemin).await {
                Ok(n) => vus.extend(n.enfants.iter().map(|e| sous(&chemin, e))),
                // Personne au bout du nom. Plus bas, un objet retiré
                // pendant la lecture n'arrête pas le relevé.
                Err(e) if i == 0 => return Err(e),
                Err(_) => {}
            }
            i += 1;
        }
        Ok(vus.join("\n"))
    })
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn introspection_lue() {
        let xml = r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN"
"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
<!-- <interface name="commentée"/> -->
<node>
  <interface name="org.freedesktop.impl.portal.FileChooser">
    <method name="OpenFile"><arg type="o" name="handle" direction="in"/></method>
    <property name="version" type="u" access="read"/>
  </interface>
  <interface name='org.freedesktop.DBus.Peer'/>
  <node name="request"/>
  <node name="session">
    <interface name="de.l.enfant"/>
    <node name="petit-enfant"/>
  </node>
  <node name="dernier"/>
</node>"#;
        let i = lire_introspection(xml);
        assert_eq!(
            i.interfaces,
            [
                "org.freedesktop.impl.portal.FileChooser",
                "org.freedesktop.DBus.Peer"
            ]
        );
        assert_eq!(i.enfants, ["request", "session", "dernier"]);
        // La racine peut porter son chemin : elle n'est pas son propre enfant.
        let i = lire_introspection(r#"<node name="/org/x"><node name="y"/></node>"#);
        assert_eq!(i.enfants, ["y"]);
        assert_eq!(lire_introspection(""), Introspection::default());
        assert_eq!(lire_introspection("<node"), Introspection::default());
    }

    #[test]
    fn chemins_des_enfants() {
        assert_eq!(sous("/", "org"), "/org");
        assert_eq!(sous("/org", "freedesktop"), "/org/freedesktop");
    }

    /// Sur un vrai bus, et depuis un fil de tokio : `mener` ne panique pas.
    #[tokio::test]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn appels_sur_le_bus() {
        struct Objet;
        #[zbus::interface(name = "today.mindlog.Essai")]
        impl Objet {
            #[zbus(property, name = "version")]
            fn version(&self) -> u32 {
                4
            }
            fn doubler(&self, n: u32) -> u32 {
                n * 2
            }
        }
        const NOM: &str = "today.mindlog.hyprdesk.Essai";
        // La connexion vit dans un fil à elle : ce test bloque le sien.
        let (prêt, attendre) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                let _conn = zbus::connection::Builder::session()
                    .unwrap()
                    .serve_at("/today/mindlog/essai", Objet)
                    .unwrap()
                    .name(NOM)
                    .unwrap()
                    .build()
                    .await
                    .unwrap();
                prêt.send(()).unwrap();
                std::future::pending::<()>().await;
            });
        });
        attendre.recv().unwrap();

        let cible = Cible {
            nom: NOM,
            chemin: "/today/mindlog/essai",
            iface: "today.mindlog.Essai",
        };
        let v: Option<u32> = propriété(Bus::Session, Activation::Jamais, cible, "version");
        assert_eq!(v, Some(4));
        let absente: Option<u32> = propriété(Bus::Session, Activation::Jamais, cible, "Version");
        assert_eq!(absente, None);
        let d: Result<u32, _> =
            appeler(Bus::Session, Activation::Permise, cible, "Doubler", &21u32);
        assert_eq!(d, Ok(42));
        assert!(a_un_propriétaire(NOM) && !a_un_propriétaire("today.mindlog.Personne"));
        assert_eq!(pid_du_nom(NOM), Some(std::process::id()));
        assert_eq!(pid_du_nom("today.mindlog.Personne"), None);
        assert!(teneur(NOM).is_some_and(|(p, _)| p == std::process::id()));
        assert!(répond(NOM, "/today/mindlog/essai"));
        assert!(!répond("today.mindlog.Personne", "/"));
        let i = interfaces(Activation::Jamais, NOM, "/today/mindlog/essai").unwrap();
        assert!(i.iter().any(|i| i == "today.mindlog.Essai"), "{i:?}");
        let a = arbre(NOM).unwrap();
        assert!(a.lines().any(|l| l == "/today/mindlog/essai"), "{a}");
        assert_eq!(arbre("today.mindlog.Personne"), None);
    }

    /// Un service activable est arrêté puis relancé par le bus, avec un autre
    /// pid ; un service arrêté n'est pas démarré. Le service est posé par
    /// scripts/verify.sh, avant le bus privé.
    #[test]
    #[ignore = "bus privé et service d'essai : scripts/verify.sh"]
    fn relance_sur_le_bus() {
        const NOM: &str = "today.mindlog.hyprdesk.Relance";
        relancer(NOM).unwrap();
        assert_eq!(pid_du_nom(NOM), None, "démarré sans raison");
        démarrer(NOM).unwrap();
        let avant = pid_du_nom(NOM).unwrap();
        relancer(NOM).unwrap();
        let après = pid_du_nom(NOM).unwrap();
        assert_ne!(avant, après);
        // Rien de ces appels ne reste en fond : le démon règle son
        // environnement juste après, tant qu'il n'a qu'un fil.
        let fils = || std::fs::read_dir("/proc/self/task").unwrap().count();
        let au_repos = fils();
        for _ in 0..5 {
            let _ = pid_du_nom(NOM);
        }
        let fin = std::time::Instant::now() + Duration::from_secs(1);
        while fils() > au_repos && std::time::Instant::now() < fin {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(fils() <= au_repos, "fils laissés par un appel");
        // SAFETY : le service d'essai, lancé par ce bus privé.
        unsafe { libc::kill(après as libc::pid_t, libc::SIGTERM) };
    }
}
