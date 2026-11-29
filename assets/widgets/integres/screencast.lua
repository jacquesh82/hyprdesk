-- Partage d'écran (MLG-428) : tant qu'une application lit un flux de l'écran
-- ou d'une fenêtre (visioconférence, OBS…), une icône à l'accent ; hors
-- partage, rien (le module n'a rien à dire).
--
-- hd.screencast() suit les événements `screencast>>` de Hyprland, sans
-- processus : active, count, kind (window, screen, other) et name (titre de
-- la fenêtre ou nom de l'écran, vide s'il n'est pas connu).
--
-- L'arrêt reste à l'application qui partage : xdg-desktop-portal-hyprland
-- ne prévient ni le portail ni l'application quand on ferme sa session de
-- dehors.

local ICON = "screen-shared-symbolic"

local function what(s)
    if s.kind == "window" and s.name ~= "" then
        return string.format(hd.t("la fenêtre « %s »"), s.name)
    elseif s.kind == "window" then
        return hd.t("une fenêtre")
    elseif s.kind == "screen" and s.name ~= "" then
        return string.format(hd.t("l'écran %s"), s.name)
    end
    return hd.t("l'écran")
end

local function tooltip(s)
    if s.count > 1 then
        return string.format(hd.t("%d partages d'écran en cours"), s.count)
    end
    return string.format(hd.t("Partage en cours : %s"), what(s))
end

return {
    name        = hd.t("Partage d'écran"),
    description = hd.t("Visible pendant qu'une application partage l'écran ou une fenêtre : ce qu'elle montre."),
    interval    = 1,
    anchor      = "top-right",
    render = function()
        local s = hd.screencast()
        if not s or not s.active then return { state = "hidden" } end
        return { icon = ICON, state = "active", text = "", tooltip = tooltip(s) }
    end,
    menu = function()
        local s = hd.screencast()
        local m = { { header = hd.t("Partage d'écran") } }
        if not s or not s.active then
            m[#m + 1] = { label = hd.t("Aucun partage en cours"), disabled = true }
            return m
        end
        m[#m + 1] = { label = tooltip(s), icon = ICON, disabled = true }
        m[#m + 1] = { label = hd.t("Pour l'arrêter : depuis l'application qui partage"), disabled = true }
        return m
    end,
}
