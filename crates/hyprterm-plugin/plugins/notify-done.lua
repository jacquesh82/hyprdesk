-- Notification quand une commande longue finit dans un terminal qu'on ne
-- regarde pas. Il faut l'intégration au shell (OSC 133).
local function elapsed(s)
    s = math.floor(s + 0.5)
    if s >= 3600 then
        return string.format("%d h %02d min", s // 3600, s % 3600 // 60)
    elseif s >= 60 then
        return string.format("%d min %02d s", s // 60, s % 60)
    end
    return s .. " s"
end

return {
    api = 1,
    name = ht.t("Fin de commande"),
    description = ht.t("Prévient quand une commande longue finit dans un onglet caché ou une fenêtre sans le clavier."),
    permissions = { "read_screen" },
    options = { after = 10, failures_only = false },
    labels = {
        after = ht.t("Durée minimale, en secondes"),
        failures_only = ht.t("Seulement en cas d'échec"),
    },
    on_command_end = function(o, ev)
        if ev.focused or ev.duration < o.after then
            return
        end
        local ok = ev.status == nil or ev.status == 0
        if ok and o.failures_only then
            return
        end
        local title = ok and ht.t("Commande terminée")
            or (ht.t("Commande en échec") .. " (" .. ev.status .. ")")
        local command = ev.command ~= "" and ev.command or ht.t("Commande")
        ht.notify(title, command .. "\n" .. elapsed(ev.duration))
    end,
}
