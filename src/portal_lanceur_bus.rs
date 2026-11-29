//! Portail DynamicLauncher servi par le socle `hyprdesk-portal` (FDO.33,
//! MLG-430) : `PrepareInstall` (la carte de [`crate::portal_lanceur_carte`])
//! et `RequestInstallToken`, avec les propriétés `version` et
//! `SupportedLauncherTypes`. La logique pure est dans
//! [`crate::portal_lanceur`].
//!
//! `Install` et `Uninstall` sont au frontend, comme le veut la spec : il
//! garde le jeton rendu après la carte, puis écrit le `.desktop` et l'icône
//! sous `$XDG_DATA_HOME` ; le Lanceur et le dock de hyprdesk les voient
//! aussitôt (`launch::apps_changes`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use zbus::object_server::ObjectServer;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::portal_lanceur as pl;
use crate::portal_socle::{abandon, demandeur, fermeture, publier_request, retirer_request};

/// La réponse de la carte sans la montrer (les tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SansCarte {
    /// « Ajouter » avec le nom proposé.
    Ajouter,
    /// « Ajouter » avec ce nom saisi.
    Renommer(String),
    /// « Annuler ».
    Annuler,
    /// Attend l'abandon de la demande (`Request.Close`, départ).
    Attendre,
}

/// L'implémentation du portail DynamicLauncher servie par le socle.
pub struct Lanceurs {
    /// `None` : la carte, en vraie fenêtre (le socle).
    pub sans_carte: Option<SansCarte>,
    n: AtomicU64,
}

impl Default for Lanceurs {
    fn default() -> Self {
        Lanceurs {
            sans_carte: None,
            n: AtomicU64::new(0),
        }
    }
}

impl Lanceurs {
    /// Une instance qui répond sans carte (les tests).
    pub fn sans_carte(s: SansCarte) -> Self {
        Lanceurs {
            sans_carte: Some(s),
            ..Default::default()
        }
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.DynamicLauncher")]
impl Lanceurs {
    /// La version de l'interface, sous le nom de la spec
    /// ([`crate::portal_socle::VERSIONS`]).
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        crate::portal_socle::version_de(pl::DYNAMIC_LAUNCHER)
    }

    /// Les types de lanceur que la carte sait montrer : application et
    /// application web. Le frontend la lit à son démarrage.
    #[zbus(property, name = "SupportedLauncherTypes")]
    fn supported_launcher_types(&self) -> u32 {
        pl::TYPES
    }

    /// Une application propose un lanceur : la carte (icône, nom à modifier,
    /// adresse d'une application web), réponse 0 (ajouté, avec `name` et
    /// `icon`), 1 (annulé) ou 2 (abandonné).
    #[allow(clippy::too_many_arguments)]
    async fn prepare_install(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        name: String,
        icon_v: OwnedValue,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let n = self.n.fetch_add(1, Ordering::Relaxed) + 1;
        let o = pl::options(&options);
        let icône = pl::icône(&icon_v);
        tracing::info!(
            "portail lanceur : demande {n} de {app_id} (parent {parent_window}) : {}",
            pl::résumé(&name, &o, icône.as_ref())
        );
        // L'objet Request au handle : `Close` de l'application, ou son
        // départ du bus, ferme la carte (réponse « autre »).
        let fermer = match publier_request(server, &handle.as_ref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("portail lanceur : objet Request {handle} : {e}");
                return (pl::AUTRE, HashMap::new());
            }
        };
        let fini = fermeture(abandon(conn, &handle.as_ref(), fermer));
        let décision = match &self.sans_carte {
            Some(SansCarte::Ajouter) => Some(pl::nom_final(&name, None, o.nom_modifiable)),
            Some(SansCarte::Renommer(s)) => Some(pl::nom_final(&name, Some(s), o.nom_modifiable)),
            Some(SansCarte::Annuler) => Some(None),
            Some(SansCarte::Attendre) => {
                fini.await;
                None
            }
            None => {
                let apps = crate::launch::installed_apps();
                let app = crate::portal_access::nom_de_l_application(&app_id, &apps);
                let repli = crate::portal_access::application(&app_id, &apps)
                    .and_then(|a| a.icon.clone())
                    .into_iter()
                    .chain(["application-x-executable".to_string()])
                    .find_map(|i| crate::launch::lookup_icon(&i, None, 64));
                let qui = demandeur(conn, handle.as_str(), &app_id, &parent_window).await;
                crate::portal_lanceur_carte::confirmer(
                    crate::portal_lanceur_carte::Entrée {
                        app,
                        nom: name.clone(),
                        options: o.clone(),
                        icône: icône.clone(),
                        repli,
                        qui,
                    },
                    fini,
                )
                .await
            }
        };
        retirer_request(server, &handle.as_ref()).await;
        match décision {
            Some(Some(nom)) => {
                tracing::info!("portail lanceur : demande {n} ajoutée : « {nom} »");
                (pl::AJOUTÉ, pl::résultats(&nom, &icon_v))
            }
            Some(None) => {
                tracing::info!("portail lanceur : demande {n} annulée");
                (pl::ANNULÉ, HashMap::new())
            }
            None => {
                tracing::info!("portail lanceur : demande {n} abandonnée");
                (pl::AUTRE, HashMap::new())
            }
        }
    }

    /// Une application demande à installer sans carte : 0 pour les
    /// logithèques et hyprdesk ([`pl::JETON_PERMIS`]), 2 pour toute autre.
    async fn request_install_token(
        &self,
        app_id: String,
        _options: HashMap<String, OwnedValue>,
    ) -> u32 {
        let permis = pl::jeton_permis(&app_id);
        tracing::info!(
            "portail lanceur : jeton {} à « {app_id} »",
            if permis { "accordé" } else { "refusé" }
        );
        if permis { pl::AJOUTÉ } else { pl::AUTRE }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{ObjectPath, Value};

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    /// Un PNG minimal (signature et IHDR) de 64 × 64.
    fn png() -> Vec<u8> {
        let mut o = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        o.extend(64u32.to_be_bytes());
        o.extend(64u32.to_be_bytes());
        o.extend([8, 6, 0, 0, 0]);
        o
    }

    fn icon_v() -> OwnedValue {
        ov(Value::from(zbus::zvariant::Structure::from((
            "bytes",
            Value::from(png()),
        ))))
    }

    async fn poser(conn: &zbus::Connection, s: SansCarte) {
        let serveur = conn.object_server();
        let _ = serveur
            .remove::<Lanceurs, _>(crate::portal_socle::OBJECT_PATH)
            .await;
        serveur
            .at(crate::portal_socle::OBJECT_PATH, Lanceurs::sans_carte(s))
            .await
            .unwrap();
    }

    /// Le portail DynamicLauncher sur le bus (MLG-430), sans carte :
    /// propriétés `version` et `SupportedLauncherTypes` ; `PrepareInstall`
    /// ajouté (nom proposé, nom saisi nettoyé, nom fixe gardé malgré la
    /// saisie), `icon` rendue telle que reçue ; annulé (1) ; abandonné par
    /// `Request.Close` (2) ; l'objet `Request` retiré après chaque réponse ;
    /// `RequestInstallToken` réservé aux logithèques.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "exécuter sous dbus-run-session, jamais sur le bus de la session utilisateur"]
    async fn lanceur_sur_le_bus() {
        let conn = zbus::Connection::session().await.unwrap();
        let dest = conn.unique_name().unwrap().to_string();
        let chemin = crate::portal_socle::OBJECT_PATH;
        poser(&conn, SansCarte::Ajouter).await;
        let propriété = |nom: &'static str| {
            let conn = conn.clone();
            let dest = dest.clone();
            async move {
                let p = zbus::fdo::PropertiesProxy::builder(&conn)
                    .destination(dest)
                    .unwrap()
                    .path(chemin)
                    .unwrap()
                    .build()
                    .await
                    .unwrap();
                u32::try_from(
                    p.get(
                        zbus::names::InterfaceName::try_from(pl::DYNAMIC_LAUNCHER).unwrap(),
                        nom,
                    )
                    .await
                    .unwrap(),
                )
                .unwrap()
            }
        };
        assert_eq!(propriété("version").await, 1);
        assert_eq!(propriété("SupportedLauncherTypes").await, 3);
        let appel =
            |jeton: &'static str, nom: &'static str, options: HashMap<String, OwnedValue>| {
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
                            Some(pl::DYNAMIC_LAUNCHER),
                            "PrepareInstall",
                            &(
                                handle.clone(),
                                "org.exemple.Navigateur",
                                "",
                                nom,
                                Value::from(icon_v()),
                                options,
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
        let nom =
            |r: &HashMap<String, OwnedValue>| <&str>::try_from(&r["name"]).unwrap().to_string();
        // Ajouté avec le nom proposé, l'icône rendue telle que reçue.
        let (réponse, r) = appel("l1", "  Exemple Web ", HashMap::new()).await;
        assert_eq!(réponse, pl::AJOUTÉ);
        assert_eq!(nom(&r), "Exemple Web");
        assert_eq!(pl::octets_de_l_icône(&r["icon"]), Some(png()));
        // Une application web renommée : le nom saisi, nettoyé.
        poser(&conn, SansCarte::Renommer(" Mes\nvidéos ".into())).await;
        let mut web = HashMap::new();
        web.insert("launcher_type".to_string(), ov(Value::from(pl::WEBAPP)));
        web.insert(
            "target".to_string(),
            ov(Value::from("https://video.exemple.org/")),
        );
        let (réponse, r) = appel("l2", "Vidéo", web.clone()).await;
        assert_eq!(réponse, pl::AJOUTÉ);
        assert_eq!(nom(&r), "Mes vidéos");
        // Nom fixe (`editable_name` faux) : la saisie ne compte pas.
        web.insert("editable_name".to_string(), ov(Value::from(false)));
        let (réponse, r) = appel("l3", "Vidéo", web).await;
        assert_eq!(réponse, pl::AJOUTÉ);
        assert_eq!(nom(&r), "Vidéo");
        // Un nom saisi vide : jamais ajouté (le bouton est grisé) — rendu
        // comme une annulation.
        poser(&conn, SansCarte::Renommer("   ".into())).await;
        let (réponse, r) = appel("l4", "Vidéo", HashMap::new()).await;
        assert_eq!(réponse, pl::ANNULÉ);
        assert!(r.is_empty());
        // Annulé : 1, sans résultat.
        poser(&conn, SansCarte::Annuler).await;
        let (réponse, r) = appel("l5", "Exemple", HashMap::new()).await;
        assert_eq!(réponse, pl::ANNULÉ);
        assert!(r.is_empty());
        // Abandonné par `Request.Close` : 2.
        poser(&conn, SansCarte::Attendre).await;
        let handle = ObjectPath::try_from(
            "/org/freedesktop/portal/desktop/request/org_example/l6".to_string(),
        )
        .unwrap();
        let attente = {
            let conn = conn.clone();
            let dest = dest.clone();
            let handle = handle.clone();
            tokio::spawn(async move {
                let r: (u32, HashMap<String, OwnedValue>) = conn
                    .call_method(
                        Some(dest.as_str()),
                        chemin,
                        Some(pl::DYNAMIC_LAUNCHER),
                        "PrepareInstall",
                        &(
                            handle,
                            "org.exemple.Navigateur",
                            "",
                            "Exemple",
                            Value::from(icon_v()),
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
        // L'objet Request paraît, puis Close l'abandonne.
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
        assert_eq!(réponse, pl::AUTRE);
        assert!(r.is_empty());
        // Le jeton : aux logithèques et à hyprdesk seulement.
        for (app, attendu) in [
            ("org.gnome.Software", 0u32),
            ("hyprdesk", 0),
            ("org.exemple.Navigateur", 2),
            ("", 2),
        ] {
            let r: u32 = conn
                .call_method(
                    Some(dest.as_str()),
                    chemin,
                    Some(pl::DYNAMIC_LAUNCHER),
                    "RequestInstallToken",
                    &(app, HashMap::<String, OwnedValue>::new()),
                )
                .await
                .unwrap()
                .body()
                .deserialize()
                .unwrap();
            assert_eq!(r, attendu, "{app}");
        }
    }

    /// Le chemin d'une icône PNG du système, pour un essai où le frontend
    /// la valide (`xdg-desktop-portal-validate-icon`).
    fn png_du_système() -> Option<std::path::PathBuf> {
        std::fs::read_dir("/usr/share/icons/hicolor/48x48/apps")
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "png"))
    }

    /// Essai manuel du parcours entier avec le vrai frontend
    /// (`/usr/lib/xdg-desktop-portal`, 1.22), sous `dbus-run-session` avec
    /// un bus sans activation, un `XDG_RUNTIME_DIR` et un `XDG_DATA_HOME` à
    /// part (variables `HYPRDESK_ESSAI_DONNEES`) : le socle d'essai tient le
    /// nom de hyprdesk et répond sans carte (« Ajouter » avec un nom saisi) ;
    /// `PrepareInstall` du frontend rend le nom choisi et un jeton ;
    /// `Install` écrit le `.desktop` (lié depuis `applications/`) et l'icône,
    /// que `launch::installed_apps_in` lit (nom, mots-clés, commande) ;
    /// `Uninstall` les retire. Le frontend est arrêté par son PID.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "essai manuel : vrai frontend, bus privé sans activation, XDG_DATA_HOME à part"]
    async fn lanceur_par_le_frontend() {
        use iced::futures::StreamExt;
        let Some(données) =
            std::env::var_os("HYPRDESK_ESSAI_DONNEES").map(std::path::PathBuf::from)
        else {
            panic!("HYPRDESK_ESSAI_DONNEES : un dossier d'essai à part");
        };
        let racine = données.join("essai");
        let _ = std::fs::remove_dir_all(&racine);
        let (data, config, portails) = (
            racine.join("data"),
            racine.join("config"),
            racine.join("portals"),
        );
        std::fs::create_dir_all(data.join("applications")).unwrap();
        std::fs::create_dir_all(config.join("xdg-desktop-portal")).unwrap();
        std::fs::create_dir_all(&portails).unwrap();
        std::fs::write(
            portails.join("hyprdesk.portal"),
            crate::filechooser::portal_file(),
        )
        .unwrap();
        std::fs::write(
            config.join("xdg-desktop-portal/hyprdesk-portals.conf"),
            format!(
                "[preferred]\ndefault=none\n{}=hyprdesk\n",
                pl::DYNAMIC_LAUNCHER
            ),
        )
        .unwrap();
        // Le socle d'essai : DynamicLauncher seul, au nom de hyprdesk.
        let socle = zbus::Connection::session().await.unwrap();
        socle
            .object_server()
            .at(
                crate::portal_socle::OBJECT_PATH,
                Lanceurs::sans_carte(SansCarte::Renommer("Vidéos d'essai".into())),
            )
            .await
            .unwrap();
        crate::portal_socle::prendre_le_nom(&socle).await.unwrap();
        let mut frontend = std::process::Command::new("/usr/lib/xdg-desktop-portal")
            .arg("--replace")
            .env("XDG_DATA_HOME", &data)
            .env("XDG_CONFIG_HOME", &config)
            .env("XDG_DESKTOP_PORTAL_DIR", &portails)
            .env("XDG_CURRENT_DESKTOP", "hyprdesk")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(racine.join("frontend.log")).unwrap())
            .spawn()
            .unwrap();
        let pid = frontend.id();
        let résultat = async {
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
            let png = std::fs::read(png_du_système().expect("une icône PNG du système")).unwrap();
            let icône = ov(Value::from(zbus::zvariant::Structure::from((
                "bytes",
                Value::from(png.clone()),
            ))));
            let envoyeur = app
                .unique_name()
                .unwrap()
                .trim_start_matches(':')
                .replace('.', "_");
            let chemin = format!("/org/freedesktop/portal/desktop/request/{envoyeur}/essai1");
            let règle = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.freedesktop.portal.Request")
                .unwrap()
                .member("Response")
                .unwrap()
                .path(chemin.as_str())
                .unwrap()
                .build();
            let mut réponses = zbus::MessageStream::for_match_rule(règle, &app, None)
                .await
                .unwrap();
            let mut opts: HashMap<&str, Value> = HashMap::new();
            opts.insert("handle_token", Value::from("essai1"));
            opts.insert("launcher_type", Value::from(pl::WEBAPP));
            opts.insert("target", Value::from("https://video.exemple.org/"));
            let handle: OwnedObjectPath = app
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.DynamicLauncher"),
                    "PrepareInstall",
                    &("", "Vidéo", Value::from(icône), opts),
                )
                .await
                .unwrap()
                .body()
                .deserialize()
                .unwrap();
            assert_eq!(handle.as_str(), chemin);
            let m = tokio::time::timeout(std::time::Duration::from_secs(10), réponses.next())
                .await
                .expect("pas de réponse")
                .unwrap()
                .unwrap();
            let (code, r): (u32, HashMap<String, OwnedValue>) = m.body().deserialize().unwrap();
            assert_eq!(code, 0, "{r:?}");
            assert_eq!(<&str>::try_from(&r["name"]).unwrap(), "Vidéos d'essai");
            let jeton = <&str>::try_from(&r["token"]).unwrap().to_string();
            // Un appelant hôte sans identifiant d'application (le cas de
            // l'essai, mesuré) : le nom du fichier est libre.
            let id = "today.mindlog.essai.Videos.desktop".to_string();
            let entrée = "[Desktop Entry]\nType=Application\nExec=sh -c true\nTryExec=sh\nKeywords=film;série;\nGenericName=Lecteur de vidéos\n";
            let install = app
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.DynamicLauncher"),
                    "Install",
                    &(
                        jeton.as_str(),
                        id.as_str(),
                        entrée,
                        HashMap::<&str, Value>::new(),
                    ),
                )
                .await;
            assert!(install.is_ok(), "{install:?}");
            let lien = data.join("applications").join(&id);
            assert!(lien.exists(), "{}", lien.display());
            let texte = std::fs::read_to_string(&lien).unwrap();
            eprintln!("--- {} ---\n{texte}", lien.display());
            let apps = crate::launch::installed_apps_in(&[data.join("applications")], "", &[]);
            let a = apps
                .iter()
                .find(|a| format!("{}.desktop", a.id) == id)
                .expect("lanceur listé");
            assert_eq!(a.name, "Vidéos d'essai");
            assert!(a.matches_filter("film") && a.matches_filter("lecteur"));
            let icône = a.icon.clone().expect("Icon=");
            assert!(std::path::Path::new(&icône).is_absolute(), "{icône}");
            assert!(std::path::Path::new(&icône).is_file(), "{icône}");
            assert_eq!(std::fs::read(&icône).unwrap(), png);
            let retrait = app
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.DynamicLauncher"),
                    "Uninstall",
                    &(id.as_str(), HashMap::<&str, Value>::new()),
                )
                .await;
            assert!(retrait.is_ok(), "{retrait:?}");
            assert!(!lien.exists() && !std::fs::symlink_metadata(&lien).is_ok());
            assert!(!std::path::Path::new(&icône).exists());
        };
        let fin = tokio::time::timeout(std::time::Duration::from_secs(30), résultat).await;
        // Le frontend arrêté par son PID, quoi qu'il arrive.
        let _ = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status();
        let _ = frontend.wait();
        fin.expect("essai trop long");
    }
}
