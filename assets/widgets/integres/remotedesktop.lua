-- Contrôle à distance (MLG-429) : tant qu'une application peut taper et
-- cliquer à votre place (session RemoteDesktop accordée sur la carte
-- « Contrôle à distance »), une icône à l'accent, et Arrêter dans le menu ;
-- hors session, rien (le module n'a rien à dire).
--
-- hd.remote_desktop() lit l'état publié par le socle hyprdesk-portal, sans
-- processus : active, count, app (nom de la dernière application) et
-- sessions ({ path, app }). hd.remote_desktop_stop(path) ferme une session
-- (toutes sans chemin) : ses périphériques virtuels sont détruits et son
-- partage d'écran s'arrête.

local ICON = "preferences-desktop-remote-desktop-symbolic"

local function tooltip(s)
    if s.count > 1 then
        return string.format(hd.t("%d applications contrôlent ce bureau"), s.count)
    end
    if s.app ~= "" then
        return string.format(hd.t("%s contrôle ce bureau"), s.app)
    end
    return hd.t("Une application contrôle ce bureau")
end

return {
    name        = hd.t("Contrôle à distance"),
    description = hd.t("Visible pendant qu'une application contrôle le clavier ou le pointeur : laquelle, et Arrêter."),
    interval    = 1,
    anchor      = "top-right",
    render = function()
        local s = hd.remote_desktop()
        if not s or not s.active then return { state = "hidden" } end
        return { icon = ICON, state = "active", text = "", tooltip = tooltip(s) }
    end,
    menu = function()
        local s = hd.remote_desktop()
        local m = { { header = hd.t("Contrôle à distance") } }
        if not s or not s.active then
            m[#m + 1] = { label = hd.t("Aucun contrôle à distance en cours"), disabled = true }
            return m
        end
        m[#m + 1] = { label = tooltip(s), icon = ICON, disabled = true }
        if s.count > 1 then
            for _, x in ipairs(s.sessions) do
                m[#m + 1] = { label = string.format(hd.t("Arrêter %s"), x.app),
                              action = function() hd.remote_desktop_stop(x.path) end }
            end
            m[#m + 1] = { label = hd.t("Tout arrêter"), action = function() hd.remote_desktop_stop() end }
        else
            m[#m + 1] = { label = hd.t("Arrêter"), action = function() hd.remote_desktop_stop() end }
        end
        return m
    end,
}
