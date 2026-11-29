-- Téléphone (MLG-375) : continuité par KDE Connect, tenue par le service du
-- cœur (`crate::kdeconnect`, `hyprdesk phone`).
--
-- hd.phones() lit, sans processus, l'état suivi sur le bus de session :
-- devices (appairés et joignables, par nom : id, name, icon, battery de 0 à
-- 100 ou nil, charging, level « normal », « warning » ou « critical », text,
-- ring, clipboard, share), app (kdeconnect-app installé) ; nil sans
-- kdeconnectd.
--
-- Masqué sans appareil appairé et joignable : rien n'apparaît tant qu'aucun
-- téléphone n'est là. Sinon l'icône et la batterie du premier ; ambre à
-- 20 %, rouge à 10 %, jamais en charge. Menu : batterie de chacun,
-- « Faire sonner » (Trouver mon téléphone), « Envoyer le presse-papiers ».

local function hyprdesk(args)
    hd.spawn(string.format("%q %s", hd.exe, args))
end

local function q(s) return "'" .. tostring(s):gsub("'", "'\\''") .. "'" end

local function devices()
    local p = hd.phones()
    return (p and p.devices) or {}, p and p.app
end

local function line(d)
    return d.name .. " — " .. d.text
end

return {
    name        = hd.t("Téléphone"),
    description = hd.t("Batterie du téléphone appairé par KDE Connect ; le faire sonner, lui envoyer le presse-papiers. Masqué sans téléphone."),
    interval    = 5,
    anchor      = "top-right",
    options     = { texte = true },
    render = function(o)
        local list = devices()
        if #list == 0 then return { state = "hidden" } end
        local d = list[1]
        local lines = {}
        for _, x in ipairs(list) do lines[#lines + 1] = line(x) end
        return { icon = d.icon, state = d.level,
                 text = (o.texte and d.battery) and string.format("%d %%", d.battery) or "",
                 tooltip = table.concat(lines, "\n") }
    end,
    menu = function()
        local list, app = devices()
        local m = { { header = hd.t("Téléphone") } }
        if #list == 0 then
            m[#m + 1] = { label = hd.t("Aucun téléphone joignable"), disabled = true }
            return m
        end
        for i, d in ipairs(list) do
            if i > 1 then m[#m + 1] = "-" end
            m[#m + 1] = { label = d.name, icon = d.icon, detail = d.text, disabled = true }
            if d.ring then
                m[#m + 1] = { label = hd.t("Faire sonner (Trouver mon téléphone)"), icon = "audio-volume-high-symbolic",
                              action = function() hyprdesk("phone ring " .. q(d.id)) end }
            end
            if d.clipboard then
                m[#m + 1] = { label = hd.t("Envoyer le presse-papiers"), icon = "edit-paste-symbolic",
                              action = function() hyprdesk("phone clipboard " .. q(d.id)) end }
            end
        end
        if app then
            m[#m + 1] = "-"
            m[#m + 1] = { label = hd.t("Ouvrir KDE Connect…"), icon = "preferences-system-symbolic",
                          action = function() hd.spawn("kdeconnect-app") end }
        end
        return m
    end,
}
