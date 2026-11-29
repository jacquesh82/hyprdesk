//! Portail Usb servi par le socle `hyprdesk-portal` (FDO.36, MLG-433) :
//! `AcquireDevices` ouvre la carte de [`crate::portal_usb_carte`] (le
//! périphérique nommé, l'application, « Autoriser » ou « Refuser », « Se
//! souvenir de ce choix »), avec la propriété `version`. Les accords retenus
//! sont rangés au magasin de permissions ([`crate::portal_usb::TABLE_RETENUE`])
//! et rendent la carte inutile la fois suivante. La logique pure est dans
//! [`crate::portal_usb`] ; les descripteurs, c'est le frontend qui les ouvre.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use zbus::object_server::ObjectServer;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::portal_socle::{abandon, demandeur, fermeture, publier_request, retirer_request};
use crate::portal_usb::{self as pu, Demande, Périphérique};

/// La réponse de la carte sans la montrer (les tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SansCarte {
    /// « Autoriser » : ces périphériques (leur rang dans la demande), avec
    /// « Se souvenir de ce choix » coché ou non.
    Autoriser(Vec<usize>, bool),
    /// « Refuser ».
    Refuser,
    /// Attend l'abandon de la demande (`Request.Close`, départ).
    Attendre,
}

/// Ce que l'utilisateur a choisi sur la carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choix {
    /// Les périphériques autorisés, par leur rang dans la demande.
    pub autorisés: Vec<usize>,
    /// « Se souvenir de ce choix ».
    pub retenir: bool,
}

/// L'implémentation du portail Usb servie par le socle.
pub struct Usb {
    /// `None` : la carte, en vraie fenêtre (le socle).
    pub sans_carte: Option<SansCarte>,
    /// Le magasin de permissions (son nom sur le bus).
    pub magasin: String,
    n: AtomicU64,
}

impl Default for Usb {
    fn default() -> Self {
        Usb {
            sans_carte: None,
            magasin: crate::permission_store::NOM.to_string(),
            n: AtomicU64::new(0),
        }
    }
}

impl Usb {
    /// Une instance qui répond sans carte, avec ce magasin (les tests).
    pub fn essai(s: SansCarte, magasin: &str) -> Self {
        Usb {
            sans_carte: Some(s),
            magasin: magasin.to_string(),
            ..Default::default()
        }
    }

    /// Tous les périphériques demandés sont-ils couverts par un accord
    /// retenu pour `app_id` ? Un magasin injoignable ne dit rien : la carte.
    async fn tous_retenus(
        &self,
        conn: &zbus::Connection,
        app_id: &str,
        v: &[Périphérique],
    ) -> bool {
        if app_id.is_empty() || v.is_empty() {
            return false;
        }
        for p in v {
            if !p.retenable() {
                return false;
            }
            match crate::permission_store::valeurs_sur(
                conn,
                &self.magasin,
                pu::TABLE_RETENUE,
                &p.clé(),
                app_id,
            )
            .await
            {
                Ok(Some(valeurs)) if pu::couvre(&valeurs, p) => {}
                Ok(_) => return false,
                Err(e) => {
                    tracing::warn!("portail usb : {e}");
                    return false;
                }
            }
        }
        true
    }

    /// Range au magasin les accords que l'utilisateur a demandé de retenir.
    async fn retenir(&self, conn: &zbus::Connection, app_id: &str, accordés: &[&Périphérique]) {
        for p in accordés.iter().filter(|p| p.retenable()) {
            if let Err(e) = crate::permission_store::ranger_sur(
                conn,
                &self.magasin,
                pu::TABLE_RETENUE,
                &p.clé(),
                app_id,
                &pu::valeurs_retenues(p),
            )
            .await
            {
                tracing::warn!("portail usb : accord non retenu : {e}");
            }
        }
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Usb")]
impl Usb {
    /// La version de l'interface, sous le nom de la spec
    /// ([`crate::portal_socle::VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        crate::portal_socle::version_de(pu::USB)
    }

    /// Une application demande à ouvrir des périphériques USB : la carte
    /// (ou un accord retenu), réponse 0 avec `devices`, le sous-ensemble
    /// accordé ; 1 refusé ; 2 abandonné.
    #[allow(clippy::too_many_arguments)]
    async fn acquire_devices(
        &self,
        handle: OwnedObjectPath,
        parent_window: String,
        app_id: String,
        devices: Vec<Demande>,
        _options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let v = pu::lire(&devices);
        tracing::info!(
            "portail usb : demande {n} de {app_id} (parent {parent_window}) : {}",
            pu::résumé(&v)
        );
        if v.is_empty() {
            return (pu::ACCORDÉ, pu::résultats(&[]));
        }
        if self.tous_retenus(conn, &app_id, &v).await {
            tracing::info!("portail usb : demande {n} : accordée (accord retenu)");
            return (pu::ACCORDÉ, pu::résultats(&v));
        }
        // L'objet Request au handle : `Close` de l'application, ou son
        // départ du bus, ferme la carte (réponse « autre »).
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail usb : objet Request {handle} : {e}");
                return (pu::AUTRE, HashMap::new());
            }
        };
        let fini = fermeture(abandon(conn, &handle.as_ref(), fermer));
        let choix = match &self.sans_carte {
            Some(SansCarte::Autoriser(rangs, retenir)) => Some(Some(Choix {
                autorisés: rangs.clone(),
                retenir: *retenir,
            })),
            Some(SansCarte::Refuser) => Some(None),
            Some(SansCarte::Attendre) => {
                fini.await;
                None
            }
            None => {
                let apps = crate::launch::installed_apps();
                let app = crate::portal_access::nom_de_l_application(&app_id, &apps);
                let qui = demandeur(conn, handle.as_str(), &app_id, &parent_window).await;
                crate::portal_usb_carte::demander(
                    crate::portal_usb_carte::Entrée {
                        app,
                        retenable: !app_id.is_empty() && v.iter().any(Périphérique::retenable),
                        périphériques: v.clone(),
                        qui,
                    },
                    fini,
                )
                .await
            }
        };
        retirer_request(server, &handle.as_ref()).await;
        match choix {
            Some(Some(c)) => {
                let accordés: Vec<&Périphérique> =
                    c.autorisés.iter().filter_map(|&i| v.get(i)).collect();
                if accordés.is_empty() {
                    tracing::info!("portail usb : demande {n} : rien d'autorisé");
                    return (pu::REFUSÉ, HashMap::new());
                }
                if c.retenir && !app_id.is_empty() {
                    self.retenir(conn, &app_id, &accordés).await;
                }
                tracing::info!(
                    "portail usb : demande {n} : {} sur {} accordé(s){}",
                    accordés.len(),
                    v.len(),
                    if c.retenir { ", retenu(s)" } else { "" }
                );
                (pu::ACCORDÉ, pu::résultats(accordés))
            }
            Some(None) => {
                tracing::info!("portail usb : demande {n} : refusée");
                (pu::REFUSÉ, HashMap::new())
            }
            None => {
                tracing::info!("portail usb : demande {n} abandonnée");
                (pu::AUTRE, HashMap::new())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use zbus::zvariant::{ObjectPath, Value};

    /// Un faux magasin de permissions : `Lookup` et `SetPermission` sur des
    /// tables en mémoire (aucun accord réel n'est donné ni retiré).
    #[derive(Default)]
    struct FauxMagasin {
        tables: Mutex<HashMap<(String, String), ParApp>>,
    }

    /// Une entrée du magasin : application → valeurs.
    type ParApp = HashMap<String, Vec<String>>;

    /// La réponse de `FinishAcquireDevices` : par périphérique, son
    /// résultat ; et si tout est rendu.
    type Fins = (Vec<(String, HashMap<String, OwnedValue>)>, bool);

    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "org.freedesktop.portal.Error")]
    enum ErreurMagasin {
        #[zbus(error)]
        ZBus(zbus::Error),
        NotFound(String),
    }

    #[zbus::interface(name = "org.freedesktop.impl.portal.PermissionStore")]
    impl FauxMagasin {
        fn lookup(
            &self,
            table: String,
            id: String,
        ) -> Result<(HashMap<String, Vec<String>>, OwnedValue), ErreurMagasin> {
            match self.tables.lock().unwrap().get(&(table, id)) {
                Some(m) => Ok((m.clone(), OwnedValue::from(0u32))),
                None => Err(ErreurMagasin::NotFound("absente".into())),
            }
        }

        fn set_permission(
            &self,
            table: String,
            _create: bool,
            id: String,
            app: String,
            permissions: Vec<String>,
        ) {
            self.tables
                .lock()
                .unwrap()
                .entry((table, id))
                .or_default()
                .insert(app, permissions);
        }
    }

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    /// Une demande du frontend : deux périphériques factices, le second en
    /// écriture.
    fn demande() -> Vec<Demande> {
        let un = |id: &str, vid: &str, pid: &str, nom: &str, écriture: bool| {
            let props: HashMap<String, Value> = HashMap::from([
                ("ID_VENDOR_ID".to_string(), Value::from(vid.to_string())),
                ("ID_MODEL_ID".to_string(), Value::from(pid.to_string())),
                (
                    "ID_MODEL_FROM_DATABASE".to_string(),
                    Value::from(nom.to_string()),
                ),
                ("ID_SERIAL".to_string(), Value::from(format!("S{id}"))),
            ]);
            (
                id.to_string(),
                HashMap::from([
                    (
                        "device-file".to_string(),
                        ov(Value::from("/dev/bus/usb/009/009")),
                    ),
                    ("properties".to_string(), ov(Value::from(props))),
                ]),
                HashMap::from([("writable".to_string(), ov(Value::from(écriture)))]),
            )
        };
        vec![
            un("d1", "1209", "0001", "Carte d'essai", false),
            un("d2", "1209", "0002", "Sonde d'essai", true),
        ]
    }

    async fn poser(conn: &zbus::Connection, s: SansCarte, magasin: &str) {
        let serveur = conn.object_server();
        let _ = serveur
            .remove::<Usb, _>(crate::portal_socle::OBJECT_PATH)
            .await;
        serveur
            .at(crate::portal_socle::OBJECT_PATH, Usb::essai(s, magasin))
            .await
            .unwrap();
    }

    /// Les périphériques accordés d'une réponse (`devices`, `a(sa{sv})`).
    fn accordés(r: &HashMap<String, OwnedValue>) -> Vec<(String, bool)> {
        let d: Vec<(String, HashMap<String, OwnedValue>)> =
            r["devices"].try_clone().unwrap().try_into().unwrap();
        d.into_iter()
            .map(|(id, o)| (id, bool::try_from(&o["writable"]).unwrap()))
            .collect()
    }

    /// Le portail Usb sur le bus (MLG-433), sans carte, avec un faux
    /// magasin : propriété `version` ; `AcquireDevices` accordé en partie
    /// (sous-ensemble, `writable`), refusé (1), abandonné par
    /// `Request.Close` (2) ; « Se souvenir » range `yes`/`ro`|`rw`/nom à la
    /// table de hyprdesk, puis la même demande est accordée sans carte (le
    /// socle répondrait sinon « Refuser ») ; une demande d'écriture que le
    /// retenu ne couvre pas repose la question ; l'objet `Request` retiré
    /// après chaque réponse.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn usb_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        // Le faux magasin sur une autre connexion, à son propre nom unique.
        let magasin_conn = zbus::Connection::session().await.unwrap();
        magasin_conn
            .object_server()
            .at(crate::permission_store::CHEMIN, FauxMagasin::default())
            .await
            .unwrap();
        let magasin = magasin_conn.unique_name().unwrap().to_string();
        let chemin = crate::portal_socle::OBJECT_PATH;
        poser(&conn, SansCarte::Autoriser(vec![1], false), &magasin).await;
        let v = zbus::fdo::PropertiesProxy::builder(&conn)
            .destination(dest.clone())
            .unwrap()
            .path(chemin)
            .unwrap()
            .build()
            .await
            .unwrap()
            .get(
                zbus::names::InterfaceName::try_from(pu::USB).unwrap(),
                "version",
            )
            .await
            .unwrap();
        assert_eq!(u32::try_from(v).unwrap(), 1);
        let appel = |jeton: &'static str, devices: Vec<Demande>| {
            let conn = conn.clone();
            let dest = dest.clone();
            async move {
                let handle = ObjectPath::try_from(format!(
                    "/org/freedesktop/portal/desktop/request/org_example/{jeton}"
                ))
                .unwrap();
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        chemin,
                        Some(pu::USB),
                        "AcquireDevices",
                        &(
                            handle.clone(),
                            "",
                            "org.exemple.Sonde",
                            devices,
                            HashMap::<String, OwnedValue>::new(),
                        ),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                // L'objet Request ne reste pas servi après la réponse.
                let close = conn
                    .call_method(
                        Some(dest.as_str()),
                        handle,
                        Some("org.freedesktop.impl.portal.Request"),
                        "Close",
                        &(),
                    )
                    .await;
                assert!(close.is_err());
                r
            }
        };
        // Le second seul autorisé, en écriture comme demandé ; rien retenu.
        let (réponse, r) = appel("u1", demande()).await;
        assert_eq!(réponse, pu::ACCORDÉ);
        assert_eq!(accordés(&r), vec![("d2".to_string(), true)]);
        let rangé = |clé: &'static str| {
            let magasin_conn = magasin_conn.clone();
            async move {
                magasin_conn
                    .object_server()
                    .interface::<_, FauxMagasin>(crate::permission_store::CHEMIN)
                    .await
                    .unwrap()
                    .get()
                    .await
                    .tables
                    .lock()
                    .unwrap()
                    .get(&(pu::TABLE_RETENUE.to_string(), clé.to_string()))
                    .and_then(|m| m.get("org.exemple.Sonde").cloned())
            }
        };
        assert_eq!(rangé("usb:1209/0002/Sd2").await, None);
        // Refusé : 1, rien.
        poser(&conn, SansCarte::Refuser, &magasin).await;
        let (réponse, r) = appel("u2", demande()).await;
        assert_eq!(réponse, pu::REFUSÉ);
        assert!(r.is_empty());
        // Autorisé sans aucun périphérique coché : refusé.
        poser(&conn, SansCarte::Autoriser(vec![], true), &magasin).await;
        let (réponse, _) = appel("u3", demande()).await;
        assert_eq!(réponse, pu::REFUSÉ);
        // Les deux autorisés, retenus : rangés à la table de hyprdesk.
        poser(&conn, SansCarte::Autoriser(vec![0, 1], true), &magasin).await;
        let (réponse, r) = appel("u4", demande()).await;
        assert_eq!(réponse, pu::ACCORDÉ);
        assert_eq!(
            accordés(&r),
            vec![("d1".to_string(), false), ("d2".to_string(), true)]
        );
        assert_eq!(
            rangé("usb:1209/0001/Sd1").await,
            Some(vec!["yes".into(), "ro".into(), "Carte d'essai".into()])
        );
        assert_eq!(
            rangé("usb:1209/0002/Sd2").await,
            Some(vec!["yes".into(), "rw".into(), "Sonde d'essai".into()])
        );
        // La même demande, la carte répondrait « Refuser » : accordée sans
        // elle (accord retenu).
        poser(&conn, SansCarte::Refuser, &magasin).await;
        let (réponse, r) = appel("u5", demande()).await;
        assert_eq!(réponse, pu::ACCORDÉ);
        assert_eq!(accordés(&r).len(), 2);
        // Le premier demandé en écriture : lecture seule retenue, la
        // question revient (ici « Refuser »).
        let mut d = demande();
        d[0].2.insert("writable".into(), ov(Value::from(true)));
        let (réponse, _) = appel("u6", d).await;
        assert_eq!(réponse, pu::REFUSÉ);
        // Abandonné par `Request.Close` : 2.
        poser(&conn, SansCarte::Attendre, &magasin).await;
        let handle = ObjectPath::try_from(
            "/org/freedesktop/portal/desktop/request/org_example/u7".to_string(),
        )
        .unwrap();
        let attente = {
            let conn = conn.clone();
            let dest = dest.clone();
            let handle = handle.clone();
            let mut d = demande();
            d[0].2.insert("writable".into(), ov(Value::from(true)));
            tokio::spawn(async move {
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        chemin,
                        Some(pu::USB),
                        "AcquireDevices",
                        &(
                            handle,
                            "",
                            "org.exemple.Sonde",
                            d,
                            HashMap::<String, OwnedValue>::new(),
                        ),
                    )
                    .await
                    .unwrap()
                    .body()
                    .deserialize()
                    .unwrap();
                r
            })
        };
        let mut fermé = false;
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            if conn
                .call_method(
                    Some(dest.as_str()),
                    handle.clone(),
                    Some("org.freedesktop.impl.portal.Request"),
                    "Close",
                    &(),
                )
                .await
                .is_ok()
            {
                fermé = true;
                break;
            }
        }
        assert!(fermé);
        let (réponse, r) = attente.await.unwrap();
        assert_eq!(réponse, pu::AUTRE);
        assert!(r.is_empty());
    }

    /// Essai manuel du parcours entier avec le vrai frontend
    /// (`/usr/lib/xdg-desktop-portal`, 1.22), sous `dbus-run-session` avec
    /// un bus sans activation et un `XDG_RUNTIME_DIR` à part (dossier
    /// d'essai `HYPRDESK_ESSAI_DONNEES`). L'application d'essai est vue
    /// comme un Flatpak par le crochet d'essai du frontend
    /// (`XDG_DESKTOP_PORTAL_TEST_APP_INFO_KIND=flatpak` et des métadonnées
    /// `[USB Devices] enumerable-devices=vnd:1d6b;` : les seuls
    /// concentrateurs racine du noyau), et le vrai magasin de permissions
    /// tourne sur ce bus, sa base dans le dossier d'essai. `EnumerateDevices`
    /// les liste ; `AcquireDevices` d'un seul, en lecture seule, passe au
    /// socle d'essai : refusé (1), puis autorisé et retenu (0) ;
    /// `FinishAcquireDevices` rend un descripteur ouvert en lecture seule
    /// par le frontend (`O_RDONLY` vérifié), dont on lit le seul descripteur
    /// de périphérique USB (18 octets) ; rien n'est écrit. L'accord retenu
    /// est au magasin, et la même demande passe sans carte. Le frontend et
    /// le magasin sont arrêtés par leur PID.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "essai manuel : vrai frontend, bus privé sans activation, dossiers à part"]
    async fn usb_par_le_frontend() {
        use iced::futures::StreamExt;
        use std::io::Read;
        use std::os::fd::{AsFd, AsRawFd};
        let Some(données) =
            std::env::var_os("HYPRDESK_ESSAI_DONNEES").map(std::path::PathBuf::from)
        else {
            panic!("HYPRDESK_ESSAI_DONNEES : un dossier d'essai à part");
        };
        let racine = données.join("essai-usb");
        let _ = std::fs::remove_dir_all(&racine);
        let (data, config, portails) = (
            racine.join("data"),
            racine.join("config"),
            racine.join("portals"),
        );
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(config.join("xdg-desktop-portal")).unwrap();
        std::fs::create_dir_all(&portails).unwrap();
        std::fs::write(
            portails.join("hyprdesk.portal"),
            crate::filechooser::portal_file(),
        )
        .unwrap();
        std::fs::write(
            config.join("xdg-desktop-portal/hyprdesk-portals.conf"),
            format!("[preferred]\ndefault=none\n{}=hyprdesk\n", pu::USB),
        )
        .unwrap();
        // Le frontend veut l'entrée .desktop d'une application Flatpak.
        std::fs::create_dir_all(data.join("applications")).unwrap();
        std::fs::write(
            data.join("applications/org.exemple.Sonde.desktop"),
            "[Desktop Entry]\nType=Application\nName=Sonde d'essai\nExec=true\n",
        )
        .unwrap();
        let métadonnées = racine.join("flatpak-info");
        std::fs::write(
            &métadonnées,
            "[Application]\nname=org.exemple.Sonde\n\n[Instance]\ninstance-id=4242\n\n[USB Devices]\nenumerable-devices=vnd:1d6b;\n",
        )
        .unwrap();
        // Le vrai magasin de permissions, sur ce bus, sa base dans le
        // dossier d'essai (le frontend en a besoin pour la table `usb`).
        let mut magasin = std::process::Command::new("/usr/lib/xdg-permission-store")
            .arg("--replace")
            .env("XDG_DATA_HOME", &data)
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(racine.join("magasin.log")).unwrap())
            .spawn()
            .unwrap();
        let pid_magasin = magasin.id();
        let socle = zbus::Connection::session().await.unwrap();
        {
            let dbus = zbus::fdo::DBusProxy::new(&socle).await.unwrap();
            for _ in 0..100 {
                if dbus
                    .name_has_owner(crate::permission_store::NOM.try_into().unwrap())
                    .await
                    .unwrap_or(false)
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
        let socle_essai = socle.clone();
        let poser = move |s: SansCarte| {
            let socle = socle_essai.clone();
            async move {
                let serveur = socle.object_server();
                let _ = serveur
                    .remove::<Usb, _>(crate::portal_socle::OBJECT_PATH)
                    .await;
                serveur
                    .at(
                        crate::portal_socle::OBJECT_PATH,
                        Usb::essai(s, crate::permission_store::NOM),
                    )
                    .await
                    .unwrap();
            }
        };
        poser(SansCarte::Refuser).await;
        crate::portal_socle::prendre_le_nom(&socle).await.unwrap();
        let mut frontend = std::process::Command::new("/usr/lib/xdg-desktop-portal")
            .arg("--replace")
            .env("XDG_DATA_HOME", &data)
            .env("XDG_CONFIG_HOME", &config)
            .env("XDG_DESKTOP_PORTAL_DIR", &portails)
            .env("XDG_CURRENT_DESKTOP", "hyprdesk")
            .env("XDG_DESKTOP_PORTAL_TEST_APP_INFO_KIND", "flatpak")
            .env("XDG_DESKTOP_PORTAL_TEST_FLATPAK_METADATA", &métadonnées)
            .env("G_MESSAGES_DEBUG", "all")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(racine.join("frontend.log")).unwrap())
            .spawn()
            .unwrap();
        let pid = frontend.id();
        let résultat = async move {
            let app = zbus::Connection::session().await.unwrap();
            let dbus = zbus::fdo::DBusProxy::new(&app).await.unwrap();
            let mut prêt = false;
            for _ in 0..100 {
                if dbus
                    .name_has_owner("org.freedesktop.portal.Desktop".try_into().unwrap())
                    .await
                    .unwrap_or(false)
                {
                    prêt = true;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            assert!(prêt, "frontend absent du bus");
            // Le frontend n'exporte Usb qu'une fois le backend vu.
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let portail = |m: &'static str| (Some("org.freedesktop.portal.Usb"), m);
            let version: u32 = zbus::fdo::PropertiesProxy::builder(&app)
                .destination("org.freedesktop.portal.Desktop")
                .unwrap()
                .path("/org/freedesktop/portal/desktop")
                .unwrap()
                .build()
                .await
                .unwrap()
                .get(
                    zbus::names::InterfaceName::try_from("org.freedesktop.portal.Usb").unwrap(),
                    "version",
                )
                .await
                .unwrap()
                .try_into()
                .unwrap();
            eprintln!("version du frontend : {version}");
            let (iface, m) = portail("EnumerateDevices");
            let liste: Vec<(String, HashMap<String, OwnedValue>)> = app
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    iface,
                    m,
                    &(HashMap::<String, Value>::new(),),
                )
                .await
                .unwrap()
                .body()
                .deserialize()
                .unwrap();
            assert!(!liste.is_empty(), "aucun concentrateur racine listé");
            let (id, info) = &liste[0];
            let props: HashMap<String, OwnedValue> =
                info["properties"].try_clone().unwrap().try_into().unwrap();
            assert_eq!(<&str>::try_from(&props["ID_VENDOR_ID"]).unwrap(), "1d6b");
            let fichier = <&str>::try_from(&info["device-file"]).unwrap().to_string();
            eprintln!(
                "{} périphérique(s) ; demandé : {id} ({fichier}, {})",
                liste.len(),
                pu::lire(&[(id.clone(), info.clone(), HashMap::new())])[0].nom()
            );
            let envoyeur = app
                .unique_name()
                .unwrap()
                .trim_start_matches(':')
                .replace('.', "_");
            let demander = |jeton: &'static str| {
                let app = app.clone();
                let envoyeur = envoyeur.clone();
                let id = id.clone();
                async move {
                    let chemin =
                        format!("/org/freedesktop/portal/desktop/request/{envoyeur}/{jeton}");
                    let règle = zbus::MatchRule::builder()
                        .msg_type(zbus::message::Type::Signal)
                        .interface("org.freedesktop.portal.Request")
                        .unwrap()
                        .member("Response")
                        .unwrap()
                        .path(chemin.clone())
                        .unwrap()
                        .build();
                    let mut réponses = zbus::MessageStream::for_match_rule(règle, &app, None)
                        .await
                        .unwrap();
                    let accès: HashMap<&str, Value> =
                        HashMap::from([("writable", Value::from(false))]);
                    let opts: HashMap<&str, Value> =
                        HashMap::from([("handle_token", Value::from(jeton))]);
                    let handle: OwnedObjectPath = app
                        .call_method(
                            Some("org.freedesktop.portal.Desktop"),
                            "/org/freedesktop/portal/desktop",
                            Some("org.freedesktop.portal.Usb"),
                            "AcquireDevices",
                            &("", vec![(id.as_str(), accès)], opts),
                        )
                        .await
                        .unwrap()
                        .body()
                        .deserialize()
                        .unwrap();
                    assert_eq!(handle.as_str(), chemin);
                    let m =
                        tokio::time::timeout(std::time::Duration::from_secs(10), réponses.next())
                            .await
                            .expect("pas de réponse")
                            .unwrap()
                            .unwrap();
                    let r: (u32, HashMap<String, OwnedValue>) = m.body().deserialize().unwrap();
                    (r.0, handle)
                }
            };
            // Refusé : 1.
            let (code, _) = demander("usb1").await;
            assert_eq!(code, 1);
            // Autorisé et retenu : 0, puis les descripteurs.
            poser(SansCarte::Autoriser(vec![0], true)).await;
            let (code, handle) = demander("usb2").await;
            assert_eq!(code, 0);
            // Les descripteurs, ouverts par le frontend.
            let m = app
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.Usb"),
                    "FinishAcquireDevices",
                    &(handle, HashMap::<String, Value>::new()),
                )
                .await
                .unwrap();
            let (résultats, fini): Fins = m.body().deserialize().unwrap();
            assert!(fini);
            assert_eq!(résultats.len(), 1);
            assert_eq!(&résultats[0].0, id);
            let r = &résultats[0].1;
            assert!(bool::try_from(&r["success"]).unwrap(), "{r:?}");
            let Value::Fd(fd) = &*r["fd"] else {
                panic!("fd absent : {r:?}");
            };
            let fd: std::os::fd::OwnedFd = fd.as_fd().try_clone_to_owned().unwrap();
            // Ouvert en lecture seule.
            let drapeaux = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
            assert_eq!(drapeaux & libc::O_ACCMODE, libc::O_RDONLY);
            // Le descripteur de périphérique (18 octets, type 1) : lu, rien
            // d'écrit.
            let mut f = std::fs::File::from(fd);
            let mut d = [0u8; 18];
            f.read_exact(&mut d).unwrap();
            assert_eq!((d[0], d[1]), (18, 1));
            eprintln!(
                "descripteur reçu : idVendor {:02x}{:02x}, idProduct {:02x}{:02x}",
                d[9], d[8], d[11], d[10]
            );
            drop(f);
            // Rangés au magasin isolé : l'accord retenu par hyprdesk, et le
            // `yes` que le frontend range de lui-même dans sa table `usb`.
            let p = &pu::lire(&[(id.clone(), info.clone(), HashMap::new())])[0];
            let retenu = crate::permission_store::valeurs_sur(
                &app,
                crate::permission_store::NOM,
                pu::TABLE_RETENUE,
                &p.clé(),
                "org.exemple.Sonde",
            )
            .await
            .unwrap();
            assert_eq!(retenu, Some(pu::valeurs_retenues(p)));
            let frontend_usb = crate::permission_store::valeurs_sur(
                &app,
                crate::permission_store::NOM,
                "usb",
                &p.clé(),
                "org.exemple.Sonde",
            )
            .await
            .unwrap();
            eprintln!("rangé par hyprdesk : {retenu:?} ; par le frontend : {frontend_usb:?}");
            // La carte répondrait « Refuser » : accordé sans elle (retenu).
            poser(SansCarte::Refuser).await;
            let (code, _) = demander("usb3").await;
            assert_eq!(code, 0);
        };
        // Dans une tâche à part : un échec n'empêche pas les arrêts par PID.
        let fin =
            tokio::time::timeout(std::time::Duration::from_secs(30), tokio::spawn(résultat)).await;
        // Le frontend arrêté par son PID, quoi qu'il arrive.
        let _ = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status();
        let _ = frontend.wait();
        let _ = std::process::Command::new("kill")
            .arg(pid_magasin.to_string())
            .status();
        let _ = magasin.wait();
        fin.expect("essai trop long").expect("essai en échec");
    }
}
