-- Caméra et micro (MLG-485) : tant qu'un programme se sert de la caméra ou
-- du micro, une icône à l'accent (la caméra d'abord) ; sinon, rien.
--
-- hd.media_in_use() regarde les appareils eux-mêmes, pas le portail :
-- PipeWire (les flux qui lisent la caméra, le micro ou un partage d'écran)
-- et les programmes qui ouvrent /dev/video* ou ALSA directement, comme
-- Chromium et Brave. camera, microphone, screen : des listes de
-- { name, icon, pid } ; active vrai si l'une n'est pas vide. Le partage
-- d'écran a son propre module (Partage d'écran).

local function names(list)
    local v = {}
    for _, x in ipairs(list) do v[#v + 1] = x.name end
    return table.concat(v, ", ")
end

local function tooltip(s)
    local parts = {}
    if #s.camera > 0 then
        parts[#parts + 1] = string.format(hd.t("Caméra : %s"), names(s.camera))
    end
    if #s.microphone > 0 then
        parts[#parts + 1] = string.format(hd.t("Micro : %s"), names(s.microphone))
    end
    return table.concat(parts, " · ")
end

local function section(m, title, icon, list)
    if #list == 0 then return end
    m[#m + 1] = { header = title }
    for _, x in ipairs(list) do
        m[#m + 1] = { label = x.name, icon = (x.icon ~= "" and x.icon) or icon, disabled = true }
    end
end

return {
    name        = hd.t("Caméra et micro"),
    description = hd.t("Visible pendant qu'un programme se sert de la caméra ou du micro, portail ou non : lesquels."),
    interval    = 2,
    anchor      = "top-right",
    render = function()
        local s = hd.media_in_use()
        if not s or (#s.camera == 0 and #s.microphone == 0) then return { state = "hidden" } end
        local icon = #s.camera > 0 and "camera-web-symbolic" or "audio-input-microphone-symbolic"
        return { icon = icon, state = "active", text = "", tooltip = tooltip(s) }
    end,
    menu = function()
        local s = hd.media_in_use()
        local m = {}
        if not s or (#s.camera == 0 and #s.microphone == 0) then
            m[#m + 1] = { header = hd.t("Caméra et micro") }
            m[#m + 1] = { label = hd.t("Ni la caméra ni le micro ne servent"), disabled = true }
        else
            section(m, hd.t("Caméra"), "camera-web-symbolic", s.camera)
            section(m, hd.t("Micro"), "audio-input-microphone-symbolic", s.microphone)
        end
        m[#m + 1] = "-"
        m[#m + 1] = {
            label = hd.t("Confidentialité et sécurité…"),
            action = function() hd.spawn(string.format("%q settings privacy", hd.exe)) end,
        }
        return m
    end,
}
