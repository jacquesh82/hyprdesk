-- Sauvegarde (MLG-374) : état des copies du dossier personnel par restic,
-- tenues par le service du cœur (`hyprdesk backup`, Réglages → Sauvegarde).
--
-- hd.backup_status() lit l'état partagé avec les Réglages et `doctor`
-- (`$XDG_STATE_HOME/hyprdesk/backup/state.json`), sans lancer de processus :
-- state (unconfigured, running, failed, waiting, never, late, ok), percent
-- (0 à 1 pendant une copie), text (le résumé), restic (installé ou non).
--
-- Non configurée, l'icône reste discrète et mène aux Réglages ; en cours, le
-- pourcentage ; échec en rouge ; disque absent ou retard en ambre.

local ICON = "hyprdesk-backup-symbolic"

local function hyprdesk(args)
    hd.spawn(string.format("%q %s", hd.exe, args))
end

local function status()
    return hd.backup_status() or { state = "unconfigured", percent = 0, text = "", restic = true }
end

return {
    name        = hd.t("Sauvegarde"),
    description = hd.t("Dernière copie du dossier personnel, copie en cours, échec ou disque absent ; Sauvegarder maintenant."),
    interval    = 5,
    anchor      = "top-right",
    render = function()
        local s = status()
        if s.state == "unconfigured" then
            return { icon = ICON, state = "normal",
                     tooltip = hd.t("Sauvegarde non configurée — clic : choisir un disque ou un dossier") }
        end
        if not s.restic then
            return { icon = ICON, state = "critical",
                     tooltip = hd.t("Sauvegarde impossible : restic absent (installer le paquet restic)") }
        end
        if s.state == "running" then
            return { icon = ICON, state = "active",
                     text = string.format("%d %%", math.floor(s.percent * 100 + 0.5)),
                     progress = s.percent, tooltip = s.text }
        end
        if s.state == "failed" then
            return { icon = ICON, state = "critical", tooltip = s.text }
        end
        if s.state == "waiting" or s.state == "late" or s.state == "never" then
            return { icon = ICON, state = "warning", tooltip = s.text }
        end
        return { icon = ICON, state = "normal", tooltip = s.text }
    end,
    on_click = function()
        hyprdesk("settings backup")
    end,
    menu = function()
        local s = status()
        local m = { { header = hd.t("Sauvegarde") } }
        if s.text ~= "" then
            m[#m + 1] = { label = s.text, disabled = true }
        end
        if s.state ~= "unconfigured" and s.state ~= "running" and s.restic then
            m[#m + 1] = { label = hd.t("Sauvegarder maintenant"), icon = ICON,
                          action = function() hyprdesk("backup run") end }
        end
        m[#m + 1] = { label = hd.t("Réglages de la sauvegarde…"), icon = "preferences-system-symbolic",
                      action = function() hyprdesk("settings backup") end }
        return m
    end,
}
