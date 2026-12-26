//! Essai contre le vrai UDisks2.
//!
//! Sans argument : montre ce qui est lu, sans rien modifier. Avec
//! `--effacer vdb` : enchaîne tous les gestes sur ce disque, qui est EFFACÉ.
//! Refusé hors d'une machine virtuelle.

use hyprdesk_partitions::modele::{Disque, Fs, Geste, Libre, MIO, Segment, Table};
use hyprdesk_partitions::udisks::{executer, lire};

fn montrer(d: &Disque) {
    println!(
        "{} « {} » {} Mio table={:?} système={} amovible={} lecture seule={}",
        d.nom,
        d.titre(),
        d.taille() / MIO,
        d.table,
        d.systeme(),
        d.amovible,
        d.lecture_seule
    );
    for s in d.segments() {
        match s {
            Segment::Partition(i) => {
                let p = &d.partitions[i];
                println!(
                    "  {} « {} » {} {} Mio montages={:?} espace={:?} système={} occupée={} fstab={}",
                    p.nom,
                    p.titre(),
                    p.genre,
                    p.taille() / MIO,
                    p.montages,
                    p.espace.map(|e| e.occupe / MIO),
                    p.systeme,
                    p.occupee,
                    p.declaree
                );
            }
            Segment::Libre(l) => println!("  libre {} Mio à {}", l.taille / MIO, l.debut / MIO),
        }
    }
}

async fn disque(nom: &str) -> Disque {
    // Le noyau relit la table un peu après la réponse d'UDisks2.
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    let r = lire().await.expect("lecture");
    let d = r.disques.into_iter().find(|d| d.nom == nom);
    d.expect("disque absent")
}

async fn faire(nom: &str, g: impl FnOnce(&Disque) -> Geste) -> Disque {
    let g = g(&disque(nom).await);
    println!("→ {g:?}");
    match executer(g).await {
        Ok(m) => println!("  ✓ {m}"),
        Err(e) => {
            println!("  ✗ {e}");
            std::process::exit(1);
        }
    }
    let d = disque(nom).await;
    montrer(&d);
    d
}

fn trou(d: &Disque) -> Libre {
    let libres = d.segments().into_iter().filter_map(|s| match s {
        Segment::Libre(l) => Some(l),
        Segment::Partition(_) => None,
    });
    libres.max_by_key(|l| l.taille).expect("pas de place")
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [option, nom] = args.as_slice() else {
        let r = lire().await.expect("lecture");
        r.disques.iter().for_each(montrer);
        println!("{:?}", r.capacites);
        return;
    };
    let virtuelle =
        std::fs::read_to_string("/sys/class/dmi/id/sys_vendor").is_ok_and(|v| v.contains("QEMU"));
    assert!(option == "--effacer" && virtuelle, "réservé à une VM QEMU");
    for table in Table::TOUTES {
        faire(nom, |d| Geste::Table {
            disque: d.cle.clone(),
            table,
        })
        .await;
        for fs in [Fs::Ext4, Fs::Btrfs, Fs::Fat32, Fs::Exfat] {
            println!("=== {} {}", table.nom(), fs.nom());
            let creer = |d: &Disque| Geste::Creer {
                disque: d.cle.clone(),
                libre: trou(d),
                taille: 600 * MIO,
                fs,
                etiquette: "ESSAI".into(),
            };
            let d = faire(nom, creer).await;
            assert_eq!(d.partitions.len(), 1);
            assert_eq!(d.partitions[0].etiquette, "ESSAI");
            let p = |d: &Disque| d.partitions[0].cle.clone();
            let d = faire(nom, |d| Geste::Monter(p(d))).await;
            // Des fichiers témoins : ils doivent survivre aux changements de
            // taille.
            let temoin = d.partitions[0].montages[0].join("temoin");
            let contenu: Vec<u8> = (0..40 * MIO).map(|i| (i % 251) as u8).collect();
            std::fs::write(&temoin, &contenu).expect("écriture par l'utilisateur");
            if matches!(fs, Fs::Ext4 | Fs::Btrfs) {
                for taille in [900 * MIO, 400 * MIO] {
                    let d = faire(nom, |d| Geste::Redimensionner { cle: p(d), taille }).await;
                    let q = &d.partitions[0];
                    assert!(q.taille().abs_diff(taille) <= 2 * MIO, "{}", q.taille());
                    let t = q.espace.expect("remontée").total;
                    assert!(
                        t > taille * 8 / 10 && t <= q.taille(),
                        "système de fichiers : {t}"
                    );
                    let lu = std::fs::read(q.montages[0].join("temoin")).expect("témoin");
                    assert!(lu == contenu, "témoin abîmé");
                }
            }
            let nommer = |d: &Disque| Geste::Renommer {
                cle: p(d),
                etiquette: "AUTRE".into(),
            };
            let d = faire(nom, nommer).await;
            assert_eq!(d.partitions[0].etiquette, "AUTRE");
            let formater = |d: &Disque| Geste::Formater {
                cle: p(d),
                fs: Fs::Ext4,
                etiquette: "NEUF".into(),
            };
            let d = faire(nom, formater).await;
            assert!(d.partitions[0].genre == "ext4" && !d.partitions[0].montee());
            // La clé d'avant ne vaut plus rien.
            let vieille = Geste::Supprimer(hyprdesk_partitions::modele::Cle {
                uuid: "ancien".into(),
                ..p(&d)
            });
            assert!(executer(vieille).await.is_err());
            let d = faire(nom, |d| Geste::Supprimer(p(d))).await;
            assert!(d.partitions.is_empty());
        }
    }
    println!("TOUT EST BON");
}
