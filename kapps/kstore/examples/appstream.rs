//! Lit des collections AppStream et en donne un aperçu :
//! `cargo run -p hyprdesk-store --example appstream -- <fichier>… [--icones <dossier>]`.

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let icones = args.iter().position(|a| a == "--icones").map(|i| {
        let d = std::path::PathBuf::from(args.remove(i + 1));
        args.remove(i);
        d
    });
    let lim = hyprdesk_store::appstream::Limites::default();
    for f in &args {
        let t = std::time::Instant::now();
        match hyprdesk_store::appstream::lire_fichier(f.as_ref(), &lim, "fr", icones.as_deref()) {
            Ok(c) => {
                let apps = c.composants.iter().filter(|c| c.est_application()).count();
                let pkg = c.composants.iter().filter(|c| c.pkgname.is_some()).count();
                let icn = c.composants.iter().filter(|c| !c.icones.is_empty()).count();
                println!(
                    "{f} : origine « {} », {} composants ({apps} applications, {pkg} avec paquet, {icn} avec icône) en {:?}",
                    c.origin,
                    c.composants.len(),
                    t.elapsed()
                );
                for c in c.composants.iter().filter(|c| c.est_application()).take(3) {
                    println!(
                        "  {} — {} — {} [{:?}] {:?}",
                        c.id,
                        c.nom,
                        c.resume,
                        c.pkgname.as_deref().or(c.bundle.as_deref()),
                        c.icones.first()
                    );
                }
            }
            Err(e) => println!("{f} : {e}"),
        }
    }
}
