# iced_graphics 0.14.0 — copie complétée par hyprdesk

Ajout : chiffres tabulaires (`src/text.rs`, MLG-274). `Font` d'iced ne
porte pas de variantes OpenType ; une famille dont le nom se termine par
`TABULAR_SUFFIX` (`"\u{1f}tnum"`) est cherchée sous son nom sans le
suffixe, avec la variante `tnum` activée dans cosmic-text. Les horloges et
le monitoring de hyprdesk s'en servent quand le thème veut des chiffres
tabulaires ; une police sans `tnum` garde ses chiffres d'origine.

Ajout : `watch` (`src/watch.rs`, MLG-687, MLG-698), le compte des appels au
pilote graphique en cours. Les boucles d'événements (vendor/iced_layershell,
vendor/iced_sessionlock) y passent les leurs ; un autre fil voit par
`running_call()` qu'un même appel ne finit pas.

Ajout : `gpu` (`src/gpu.rs`, MLG-739), l'étape de dessin en cours (attente,
configuration, création, destruction, acquisition, rendu, présentation), sa
fenêtre et sa durée, lisibles d'un autre fil par `running()`, sans verrou.
Le module porte aussi la garde d'iced_winit : avant tout appel qui attendrait
la carte sans limite, `ready()` lui demande en une seconde au plus si ses
travaux sont finis. Sinon le dessin est suspendu, avec des essais espacés, et
la boucle d'événements continue. `hold()` et `release()` suspendent le dessin
autour d'une veille. La garde est un état du processus : iced_renderer, non
copié ici, sépare iced_winit d'iced_wgpu, qui fournit la question à poser
(`Probe`). Sans `Probe` (tiny-skia), la garde laisse tout passer.

Correction : polices embarquées sans copie (`src/text.rs`, MLG-848). `load_font`
recopiait en mémoire chaque police liée au programme (`Cow::Borrowed`) : elle
est lue sur place.

## Origine

- Archive de départ : `iced_graphics-0.14.0.crate`, https://static.crates.io/crates/iced_graphics/iced_graphics-0.14.0.crate
- Empreinte (sha256) de l'archive : `234ca1c2cec4155055f68fa5fad1b5242c496ac8238d80a259bca382fb44a102` (la somme que crates.io publie pour cette version)
- Dépôt amont : https://github.com/iced-rs/iced, commit `3997291f318a8bc06fa522f5579836fb3feb94df` (`.cargo_vcs_info.json` de l'archive).
- Modifications de hyprdesk : `patches/hyprdesk.patch` (diff de l'archive à cette copie). `scripts/verifier-vendor.sh` retélécharge l'archive, vérifie l'empreinte, applique le correctif et compare à la copie ; la CI le lance (MLG-151). Après une modification voulue : `scripts/verifier-vendor.sh --regenerer`, puis la décrire ci-dessus.
- Veille : à chaque nouvelle version d'iced, vérifier si `Font` porte enfin les variantes OpenType (alors retirer cette copie), sinon repartir de l'archive et réappliquer le correctif.
