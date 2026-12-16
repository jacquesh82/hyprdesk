-- Sessions de GNU Screen : reprendre une session dans un onglet ou un
-- panneau, en ouvrir une nouvelle.
local function sessions()
    local out = ht.exec({ "env", "LC_ALL=C", "screen", "-ls" }).stdout
    local list = {}
    for line in out:gmatch("[^\r\n]+") do
        -- « \t4242.nom\t(date)\t(Detached) » ; la date manque selon la version.
        local id, rest = line:match("^%s+(%d+%.%S+)%s+(.*)$")
        local state = rest and rest:match("%(([^()]*)%)%s*$")
        if state and not state:find("Dead") and not state:find("Remote") then
            list[#list + 1] = { id = id, name = id:match("^%d+%.(.+)$"), attached = state:find("ttached") ~= nil and state ~= "Detached" }
        end
    end
    return list
end

local function installed()
    return ht.exec({ "sh", "-c", "command -v screen" }).status == 0
end

return {
    api = 1,
    name = "GNU Screen",
    description = ht.t("Liste les sessions screen : chacune se reprend dans un onglet ou un panneau."),
    permissions = { "exec" },
    options = { take_over = false },
    labels = { take_over = ht.t("Détacher la session des autres terminaux en la reprenant") },
    actions = {
        {
            id = "sessions",
            label = ht.t("Sessions screen…"),
            key = "ctrl+shift+g",
            run = function()
                if installed() then
                    ht.pick_profile()
                else
                    ht.notify(ht.t("screen n'est pas installé"), ht.t("Installez le paquet « screen » pour reprendre ses sessions ici."))
                end
            end,
        },
    },
    profiles = function(o)
        if not installed() then
            return {}
        end
        local list = {}
        for _, s in ipairs(sessions()) do
            -- -x partage une session déjà attachée ; -d -r la prend pour soi.
            local how = { "-r" }
            if s.attached then
                how = o.take_over and { "-d", "-r" } or { "-x" }
            end
            local command = { "screen" }
            for _, a in ipairs(how) do
                command[#command + 1] = a
            end
            command[#command + 1] = s.id
            list[#list + 1] = {
                name = "screen " .. s.name .. " (" .. s.id:match("^%d+") .. ", "
                    .. (s.attached and ht.t("attachée") or ht.t("détachée")) .. ")",
                command = command,
            }
        end
        list[#list + 1] = { name = ht.t("Nouvelle session screen"), command = { "screen" } }
        return list
    end,
}
