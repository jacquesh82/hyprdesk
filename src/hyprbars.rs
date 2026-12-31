//! Hyprbars (plugin de Hyprland, dépôt hyprwm/hyprland-plugins) : barres de
//! titre des fenêtres, seulement en plein bureau.
//!
//! Le style du plein bureau (`crate::window_profile`) dit si les fenêtres en
//! ont et où sont leurs boutons : en entrant en full-desktop,
//! hyprdesk charge le plugin (`hyprctl plugin load`) ; en sortant, il le
//! décharge. hyprdesk le compile lui-même pour le Hyprland installé
//! (`hyprbars_build`) ; à défaut, le plugin est cherché là où `hyprpm` le
//! construit et dans les dossiers de plugins des distributions. Le chemin
//! `hyprbars_path`, s'il est réglé, l'emporte.
//!
//! Boutons de la barre de titre (`hl.plugin.hyprbars.add_button`) : fermer,
//! agrandir, réduire. Le plugin les oublie quand il est déchargé et à chaque
//! relecture de la config : hyprdesk les repose après le chargement et après
//! une relecture. Il ne sait pas en retirer un : changer de style le décharge
//! et le recharge.
//!
//! Kinesis n'a pas de greffon, mais dessine lui-même ces barres : hyprdesk lui
//! donne celle du style (`native_lua`), et rend ses réglages en sortant du
//! plein bureau. Le reste — quand, sur quelles fenêtres, dans quel ordre — est
//! commun aux deux.

use std::path::{Path, PathBuf};

use crate::window_profile::Style;

/// Le compositeur dessine les barres sans greffon.
fn native() -> bool {
    crate::compositeur::actuel().barres_de_titre()
}

/// Des barres de titre sont possibles ici : dessinées par le compositeur, ou
/// par le greffon s'il est trouvé.
pub fn available(custom: &str) -> bool {
    native() || find(custom).is_some()
}

/// Emplacements connus de `hyprbars.so`.
fn candidates() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut v = Vec::new();
    // hyprpm : /var/cache/hyprpm/<utilisateur>/hyprland-plugins/hyprbars.so
    if let Ok(rd) = std::fs::read_dir("/var/cache/hyprpm") {
        for e in rd.flatten() {
            v.push(e.path().join("hyprland-plugins").join("hyprbars.so"));
        }
    }
    for d in [
        "/usr/lib/hyprland/plugins",
        "/usr/lib/hyprland-plugins",
        "/usr/lib64/hyprland/plugins",
        "/usr/local/lib/hyprland/plugins",
    ] {
        v.push(Path::new(d).join("hyprbars.so"));
        v.push(Path::new(d).join("libhyprbars.so"));
    }
    v.push(home.join(".local/share/hyprland/plugins/hyprbars.so"));
    v.push(home.join(".local/lib/hyprbars.so"));
    v
}

/// Plugin de hyprpm compilé pour une autre ABI que `running` (hyprpm la note
/// dans `state.toml`, à côté de ses dépôts) : Hyprland le refuserait.
fn stale(path: &Path, running: &str) -> bool {
    path.parent()
        .and_then(Path::parent)
        .and_then(|d| std::fs::read_to_string(d.join("state.toml")).ok())
        .is_some_and(|s| s.contains("_aq_") && !s.contains(running))
}

/// Chemin du plugin : celui réglé s'il existe, sinon celui que hyprdesk a
/// compilé pour le Hyprland qui tourne, sinon le premier trouvé.
pub fn find(custom: &str) -> Option<PathBuf> {
    if !crate::compositeur::actuel().greffons() {
        return None;
    }
    let custom = custom.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(crate::apptheme::expand_home(custom));
        return p.is_file().then_some(p);
    }
    let running = crate::hyprbars_build::running_abi();
    if let Some(p) = running.as_deref().and_then(crate::hyprbars_build::built) {
        return Some(p);
    }
    candidates()
        .into_iter()
        .find(|p| p.is_file() && running.as_deref().is_none_or(|r| !stale(p, r)))
}

/// Chemin du plugin, compilé au besoin (bloquant).
pub fn find_or_build(custom: &str) -> Result<PathBuf, String> {
    match find(custom) {
        Some(p) => Ok(p),
        None if !custom.trim().is_empty() => {
            Err(crate::i18n::tr("Hyprbars introuvable au chemin réglé (hyprbars_path)").to_string())
        }
        None => {
            crate::hyprbars_build::for_running().map_err(|e| crate::tr!("Hyprbars : {r}", r = e))
        }
    }
}

fn hyprctl(args: &[&str]) -> Result<String, String> {
    let out = crate::compositeur::hyprctl::commande()
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Chargements, déchargements et étiquettes, dans l'ordre demandé.
pub static ORDER: crate::in_order::Queue = crate::in_order::Queue::new();

/// Le plugin est chargé dans Hyprland. Sur Kinesis, toujours vrai : poser ou
/// rendre la barre ne demande rien d'avance.
pub fn loaded() -> bool {
    if native() {
        return true;
    }
    hyprctl(&["plugin", "list"]).is_ok_and(|s| s.to_lowercase().contains("hyprbars"))
}

/// Chemin du dernier chargement : c'est lui qu'il faut décharger, même si un
/// exemplaire plus récent a été compilé entre-temps.
static LOADED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Charge le plugin (rien s'il l'est déjà).
pub fn load(path: &Path) -> Result<(), String> {
    if loaded() {
        return Ok(());
    }
    let r = hyprctl(&["plugin", "load", &path.display().to_string()])?;
    if r == "ok" || loaded() {
        *LOADED.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.to_path_buf());
        Ok(())
    } else {
        Err(crate::tr!("Hyprbars : {r}", r = r))
    }
}

/// Décharge le plugin (rien s'il ne l'est pas).
/// `blur_optimizations` : la valeur réglée de
/// `decoration.blur.new_optimizations`, rendue au déchargement (le
/// chargement la coupe, voir `buttons_lua`).
pub fn unload(custom: &str, blur_optimizations: bool) -> Result<(), String> {
    if native() {
        return eval(NATIVE_OFF);
    }
    if !loaded() {
        return Ok(());
    }
    // Chargé par une instance précédente : son chemin n'est pas connu, les
    // emplacements possibles sont essayés.
    let known = LOADED.lock().unwrap_or_else(|e| e.into_inner()).take();
    let mut r = String::new();
    for p in known.into_iter().chain(find(custom)).chain(candidates()) {
        r = hyprctl(&["plugin", "unload", &p.display().to_string()])?;
        if r == "ok" || !loaded() {
            break;
        }
    }
    if r == "ok" || !loaded() {
        // Boutons partis avec le plugin : la prochaine pose doit avoir lieu.
        let _ = hyprpanel_core::ipc::eval(&format!(
            "{MARK} = nil\npcall(hl.config, {{ decoration = {{ blur = {{ new_optimizations = {blur_optimizations} }} }} }})"
        ));
        Ok(())
    } else {
        Err(crate::tr!("Hyprbars : {r}", r = r))
    }
}

/// Pose les barres du style `look` : le greffon d'abord, s'il en faut un
/// (compilé au besoin ; `reload` : déchargé pour changer de boutons).
pub fn show(
    custom: &str,
    reload: bool,
    blur_optimizations: bool,
    look: Style,
    fg: crate::config::Rgba,
    bg: crate::config::Rgba,
) -> Result<(), String> {
    if !native() {
        let path = find_or_build(custom)?;
        if reload {
            unload(custom, blur_optimizations)?;
        }
        load(&path)?;
    }
    add_buttons(look, fg, bg)
}

/// Évalue `lua` dans le compositeur ; une réponse autre que « ok » est une
/// faute.
fn eval(lua: &str) -> Result<(), String> {
    let r = hyprpanel_core::ipc::eval(lua).map_err(|e| e.to_string())?;
    if r.trim() == "ok" {
        Ok(())
    } else {
        Err(crate::tr!("Hyprbars, boutons : {r}", r = r.trim()))
    }
}

/// Lua de la barre que Kinesis dessine, à la manière du style `look` et aux
/// couleurs du thème : la même disposition que [`buttons_lua`].
///
/// Les réglages d'avant sont gardés dans son Lua (`__hyprdesk_bar_before`) :
/// ils y survivent à un arrêt brutal de hyprdesk, et `NATIVE_OFF` les rend. Un
/// Kinesis trop ancien, qui ne connaît ni les styles de boutons ni les
/// fenêtres sans barre, est laissé tel quel.
fn native_lua(look: Style, exe: &str, fg: crate::config::Rgba, bg: crate::config::Rgba) -> String {
    use hyprpanel_core::ipc::lua_escape;
    let hex = |c: crate::config::Rgba| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    let minimize = format!("{} window minimize", crate::launch::sh_quote(exe));
    let place = match look {
        Style::Macos => format!(
            "buttons = {{ \"close\", \"minimize\", \"fullscreen\" }}, buttons_side = \"left\", button_style = \"lights\", title_align = \"center\", button_size = {DOT}, padding = 12, button_padding = 8"
        ),
        Style::Windows | Style::Custom => format!(
            "buttons = {{ \"close\", \"maximize\", \"minimize\" }}, buttons_side = \"right\", button_style = \"symbol\", title_align = \"{}\", button_size = {BUTTON}, padding = 8, button_padding = 2",
            if look == Style::Windows {
                "left"
            } else {
                "center"
            }
        ),
    };
    format!(
        "local now = kinesis.get_config(\"decoration.title_bar\")\n\
         if now and now.button_style then\n\
         __hyprdesk_bar_before = __hyprdesk_bar_before or now\n\
         if not {MARK} then\n\
         hl.window_rule({{ name = \"{NOBAR}\", match = {{ tag = \"{NOBAR}\" }}, no_title_bar = true }})\n\
         {MARK} = true\n\
         end\n\
         kinesis.config({{ decoration = {{ title_bar = {{ enabled = true, height = {HEIGHT}, title = true, text_size = 11, background_color = \"{}ff\", text_color = \"{}\", {place}, minimize_command = \"{}\" }} }} }})\n\
         end",
        hex(bg),
        hex(fg),
        lua_escape(&minimize)
    )
}

/// Rend à Kinesis les barres d'avant ; rien si hyprdesk n'y a pas touché.
const NATIVE_OFF: &str = "if __hyprdesk_bar_before then\n\
     kinesis.config({ decoration = { title_bar = __hyprdesk_bar_before } })\n\
     __hyprdesk_bar_before = nil\n\
     end";

/// Lua de la barre et de ses boutons, à la manière du style `look`, aux
/// couleurs du thème (`fg` texte, `bg` barre). Le clic donne d'abord le focus
/// à la fenêtre : les commandes visent l'active.
///
/// - Windows 11 : symboles seuls, à droite — fermer au bord, puis agrandir et
///   réduire —, titre à gauche, double clic sur la barre pour agrandir ;
/// - macOS : pastilles à gauche, rouge, jaune et verte (plein écran), leur
///   symbole au survol, titre centré, double clic pour agrandir ;
/// - « Mes réglages » : la barre d'avant les profils (symboles à droite, titre
///   centré, aucun double clic).
pub fn buttons_lua(
    look: Style,
    exe: &str,
    fg: crate::config::Rgba,
    bg: crate::config::Rgba,
    [close, maximize]: [&str; 2],
) -> String {
    use hyprpanel_core::ipc::lua_escape;
    const MAXIMIZE: &str =
        r#"hyprctl dispatch 'hl.dsp.window.fullscreen({ mode = "maximized", action = "toggle" })'"#;
    const FULLSCREEN: &str = r#"hyprctl dispatch 'hl.dsp.window.fullscreen({ mode = "fullscreen", action = "toggle" })'"#;
    const CLOSE: &str = "hyprctl dispatch 'hl.dsp.window.close()'";
    let hex = |c: crate::config::Rgba| format!("{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    let mix = |a: u8, b: u8| ((u16::from(a) + 3 * u16::from(b)) / 4) as u8;
    let faded = crate::config::Rgba(mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2), 255);
    let (fg, bg) = (hex(fg), hex(bg));
    let minimize_cmd = format!("{} window minimize", crate::launch::sh_quote(exe));
    let button = |dot: &str, ink: &str, size: u32, icon: &str, action: &str| {
        format!(
            "hl.plugin.hyprbars.add_button({{ bg_color = \"{dot}\", fg_color = \"{ink}\", size = {size}, icon = \"{icon}\", action = \"{}\" }})",
            lua_escape(action)
        )
    };
    let add = if look == Style::Macos {
        // De gauche à droite ; symbole sombre sur la pastille.
        const INK: &str = "rgba(00000099)";
        [
            button("rgb(ff5f57)", INK, DOT, "✕", CLOSE),
            button("rgb(febc2e)", INK, DOT, "−", &minimize_cmd),
            button("rgb(28c840)", INK, DOT, "+", FULLSCREEN),
        ]
    } else {
        // De droite à gauche. Réduire : « ⎽ » (trait bas d'une police de
        // texte) un peu plus grand, ce qui le pose au bas du carré et de la
        // croix (mesuré sur l'écran : le plugin centre chaque symbole,
        // taille = 62 % du bouton).
        let ink = format!("rgb({fg})");
        let symbol = |size, icon, action| button("rgba(00000000)", &ink, size, icon, action);
        [
            symbol(BUTTON, close, CLOSE),
            symbol(BUTTON, maximize, MAXIMIZE),
            symbol(MINIMIZE, "⎽", &minimize_cmd),
        ]
    }
    .join("\n");
    // Disposition : tout est dit pour chaque style, un changement de style
    // recharge le plugin mais pas toujours ses options.
    let place = match look {
        Style::Windows => {
            "bar_buttons_alignment = \"right\", bar_text_align = \"left\", icon_on_hover = false, bar_padding = 8, bar_button_padding = 2, inactive_button_color = \"rgba(00000000)\"".to_string()
        }
        Style::Macos => format!(
            "bar_buttons_alignment = \"left\", bar_text_align = \"center\", icon_on_hover = true, bar_padding = 12, bar_button_padding = 8, inactive_button_color = \"rgb({})\"",
            hex(faded)
        ),
        Style::Custom => {
            "bar_buttons_alignment = \"right\", bar_text_align = \"center\", icon_on_hover = false, bar_padding = 8, bar_button_padding = 2, inactive_button_color = \"rgba(00000000)\"".to_string()
        }
    };
    let double = match look {
        Style::Custom => String::new(),
        _ => lua_escape(MAXIMIZE),
    };
    // Barre assez haute pour des boutons lisibles (symbole : 62 % du bouton).
    // La bordure de la fenêtre fait le tour de la barre et du contenu
    // (`bar_precedence_over_border`) : sinon elle s'arrondissait sous la
    // barre, autour du contenu seul.
    // Réglage refusé (option inconnue d'une autre version) : les boutons
    // restent posés ; la disposition part donc à part des couleurs.
    let style = format!(
        "pcall(hl.config, {{ plugin = {{ hyprbars = {{ bar_height = {HEIGHT}, bar_text_size = 11, bar_precedence_over_border = true, bar_color = \"rgb({bg})\", [\"col.text\"] = \"rgb({fg})\" }} }} }})\npcall(hl.config, {{ plugin = {{ hyprbars = {{ {place}, on_double_click = \"{double}\" }} }} }})"
    );
    // Flou optimisé de Hyprland coupé tant que la barre est là : son flou
    // mis en cache se peint par-dessus la barre de la fenêtre active (barre
    // « partie de la fenêtre »), qui montrait un rectangle translucide dans
    // un liseré à sa couleur. Rendu au déchargement (`unload`).
    let style = format!(
        "{style}\npcall(hl.config, {{ decoration = {{ blur = {{ new_optimizations = false }} }} }})"
    );
    // Le plugin n'a pas de retrait : une seule pose par cycle. Une relecture
    // de la config efface ses boutons et l'état Lua (donc la marque) ; le
    // déchargement, lui, efface la marque explicitement (`unload`).
    // Fenêtres étiquetées par hyprdesk (écrans hors plein bureau) : sans barre.
    let rule = format!(
        "pcall(function() return hl.window_rule({{ name = \"hyprdesk-nobar\", match = {{ tag = \"{NOBAR}\" }}, [\"hyprbars:no_bar\"] = true }}) end)"
    );
    format!(
        "if hl.plugin and hl.plugin.hyprbars and not {MARK} then\n{style}\n{rule}\n{add}\n{MARK} = true\nend"
    )
}

/// Étiquette des fenêtres sans barre : le plugin est global, mais seuls les
/// écrans en plein bureau en veulent une.
pub const NOBAR: &str = "hyprdesk-nobar";

/// Lua qui pose (`add`) ou retire (`remove`) l'étiquette. Changer une
/// étiquette fait réévaluer les règles de la fenêtre, donc sa barre ;
/// `force` la retire d'abord, pour une règle qui vient d'être (re)créée.
pub fn tags_lua(add: &[String], remove: &[String], force: bool) -> String {
    use hyprpanel_core::ipc::lua_escape;
    let one = |sign: char, a: &str| {
        format!(
            "pcall(function() hl.dispatch(hl.dsp.window.tag({{ tag = \"{sign}{NOBAR}\", window = \"address:{}\" }})) end)\n",
            lua_escape(a)
        )
    };
    let mut lua = String::new();
    for a in remove {
        lua += &one('-', a);
    }
    for a in add {
        if force {
            lua += &one('-', a);
        }
        lua += &one('+', a);
    }
    lua
}

/// Pose ou retire l'étiquette (rien à faire : aucun appel).
pub fn set_tags(add: &[String], remove: &[String], force: bool) {
    if add.is_empty() && remove.is_empty() {
        return;
    }
    if let Err(e) = hyprpanel_core::ipc::eval(&tags_lua(add, remove, force)) {
        tracing::warn!("{}", crate::tr!("Hyprbars, étiquettes : {e}", e = e));
    }
}

/// Symboles de fermer et d'agrandir, selon les polices installées (le texte
/// de la barre se replie sur elles) : icônes Material Design d'une Nerd Font
/// (même case, même bas), sinon celles d'Unicode (Noto Sans Symbols 2),
/// sinon des caractères courants.
pub fn glyphs() -> [&'static str; 2] {
    let has = |chars: &str| {
        std::process::Command::new("fc-list")
            .arg(format!(":charset={chars}"))
            .arg("family")
            .output()
            .is_ok_and(|o| !o.stdout.is_empty())
    };
    if has("f05ad f05af") {
        ["\u{f05ad}", "\u{f05af}"]
    } else if has("1f5d6 1f5d9") {
        ["\u{1f5d9}", "\u{1f5d6}"]
    } else {
        ["✕", "☐"]
    }
}

/// Hauteur de la barre et taille d'un bouton (pixels logiques).
pub const HEIGHT: u32 = 34;
const BUTTON: u32 = 32;
/// Bouton « réduire » : son trait arrive au bas des deux autres.
const MINIMIZE: u32 = 38;
/// Pastille de macOS.
const DOT: u32 = 14;

/// Marque Lua : boutons déjà posés depuis le dernier chargement ou relecture.
const MARK: &str = "__hyprdesk_bar_buttons";

/// Pose la barre et ses boutons (le plugin chargé), à la manière du style,
/// aux couleurs du thème.
pub fn add_buttons(
    look: Style,
    fg: crate::config::Rgba,
    bg: crate::config::Rgba,
) -> Result<(), String> {
    if !loaded() {
        return Ok(());
    }
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "hyprdesk".into());
    if native() {
        return eval(&native_lua(look, &exe, fg, bg));
    }
    eval(&buttons_lua(look, &exe, fg, bg, glyphs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boutons_de_la_barre() {
        let fg = crate::config::Rgba(0xf6, 0xf7, 0xff, 255);
        let bg = crate::config::Rgba(0x22, 0x21, 0x2c, 255);
        let lua = buttons_lua(Style::Windows, "/opt/hyprdesk", fg, bg, ["✕", "☐"]);
        let lines: Vec<&str> = lua.lines().filter(|l| l.contains("add_button")).collect();
        assert_eq!(lines.len(), 3);
        // Le flou optimisé, qui se peignait sur la barre, est coupé.
        assert!(lua.contains("new_optimizations = false"), "{lua}");
        // De droite à gauche : fermer, agrandir, réduire.
        assert!(lines[0].contains("hl.dsp.window.close()"));
        assert!(lines[1].contains(r#"mode = \"maximized\""#));
        assert!(lines[2].contains("'/opt/hyprdesk' window minimize"));
        // Symboles seuls, lisibles, aux couleurs du thème.
        assert!(
            lines
                .iter()
                .all(|l| l.contains("rgba(00000000)") && l.contains("rgb(f6f7ff)"))
        );
        assert!(
            lines[0].contains("size = 32")
                && lines[2].contains("size = 38")
                && lines[2].contains("⎽")
        );
        assert!(lua.contains("bar_height = 34") && lua.contains("bar_color = \"rgb(22212c)\""));
        // Règle « pas de barre » des fenêtres étiquetées, dans le bloc gardé.
        assert!(lua.contains(r#"match = { tag = "hyprdesk-nobar" }, ["hyprbars:no_bar"] = true"#));
        // Une seule pose par cycle (pas de retrait dans le plugin).
        assert!(lua.starts_with(
            "if hl.plugin and hl.plugin.hyprbars and not __hyprdesk_bar_buttons then"
        ));
        assert!(
            lua.trim_end()
                .ends_with("__hyprdesk_bar_buttons = true\nend")
        );
    }

    #[test]
    fn une_barre_par_style() {
        let fg = crate::config::Rgba(0xf6, 0xf7, 0xff, 255);
        let bg = crate::config::Rgba(0x22, 0x21, 0x2c, 255);
        let lua = |s| buttons_lua(s, "/opt/hyprdesk", fg, bg, ["✕", "☐"]);
        let mac = lua(Style::Macos);
        let lines: Vec<&str> = mac.lines().filter(|l| l.contains("add_button(")).collect();
        // À gauche, de gauche à droite : rouge ferme, jaune réduit, vert met
        // en plein écran.
        assert!(mac.contains(r#"bar_buttons_alignment = "left""#));
        assert!(mac.contains("icon_on_hover = true"));
        assert!(lines[0].contains("ff5f57") && lines[0].contains("window.close()"));
        assert!(lines[1].contains("febc2e") && lines[1].contains("window minimize"));
        assert!(lines[2].contains("28c840") && lines[2].contains(r#"mode = \"fullscreen\""#));
        let win = lua(Style::Windows);
        assert!(win.contains(r#"bar_text_align = "left""#));
        assert!(win.contains(r#"bar_buttons_alignment = "right""#));
        for l in [&mac, &win] {
            let d = l.lines().find(|l| l.contains("on_double_click")).unwrap();
            assert!(d.contains(r#"mode = \"maximized\""#), "{d}");
        }
        // « Mes réglages » : la barre d'avant, sans double clic.
        let mine = lua(Style::Custom);
        assert!(mine.contains(r#"on_double_click = """#));
        assert!(mine.contains(r#"bar_text_align = "center""#));
    }

    #[test]
    fn barre_de_kinesis() {
        let fg = crate::config::Rgba(0xf6, 0xf7, 0xff, 255);
        let bg = crate::config::Rgba(0x22, 0x21, 0x2c, 255);
        let lua = |s| native_lua(s, "/opt/hyprdesk", fg, bg);
        let win = lua(Style::Windows);
        assert!(win.contains(r#"buttons = { "close", "maximize", "minimize" }"#));
        assert!(win.contains(r#"buttons_side = "right", button_style = "symbol""#));
        assert!(win.contains(r#"title_align = "left""#));
        assert!(win.contains(r##"background_color = "#22212cff", text_color = "#f6f7ff""##));
        assert!(win.contains("minimize_command = \"'/opt/hyprdesk' window minimize\""));
        let mac = lua(Style::Macos);
        assert!(mac.contains(r#"buttons = { "close", "minimize", "fullscreen" }"#));
        assert!(mac.contains(r#"buttons_side = "left", button_style = "lights""#));
        assert!(lua(Style::Custom).contains(r#"title_align = "center""#));
        for l in [&win, &mac] {
            // Les réglages d'avant ne sont relevés qu'une fois, et rendus.
            assert!(l.contains("__hyprdesk_bar_before = __hyprdesk_bar_before or now"));
            assert!(l.contains(r#"match = { tag = "hyprdesk-nobar" }, no_title_bar = true"#));
        }
        assert!(NATIVE_OFF.contains("title_bar = __hyprdesk_bar_before"));
    }

    #[test]
    fn etiquettes_sans_barre() {
        let lua = tags_lua(&["0xa".into()], &["0xb".into()], false);
        assert!(lua.contains(r#"tag = "-hyprdesk-nobar", window = "address:0xb""#));
        assert!(lua.contains(r#"tag = "+hyprdesk-nobar", window = "address:0xa""#));
        assert!(!lua.contains(r#""-hyprdesk-nobar", window = "address:0xa""#));
        // Règle recréée : retirée puis reposée, pour la réévaluation.
        let forced = tags_lua(&["0xa".into()], &[], true);
        assert!(forced.find("-hyprdesk-nobar").unwrap() < forced.find("+hyprdesk-nobar").unwrap());
        assert!(tags_lua(&[], &[], true).is_empty());
    }
}
