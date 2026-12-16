-- Connexions de ~/.ssh/config, offertes comme des profils.
local function config()
    local home = os.getenv("HOME")
    if not home then
        return ""
    end
    return ht.exec({
        "sh", "-c",
        'cat -- "$1/.ssh/config" "$1"/.ssh/config.d/* "$1"/.ssh/conf.d/* 2>/dev/null', "sh", home,
    }).stdout
end

return {
    api = 1,
    name = "SSH",
    description = ht.t("Propose les hôtes de ~/.ssh/config : chacun s'ouvre dans un onglet ou un panneau."),
    permissions = { "exec" },
    actions = {
        {
            id = "connect",
            label = ht.t("Se connecter par SSH…"),
            key = "ctrl+shift+s",
            run = function()
                ht.pick_profile()
            end,
        },
    },
    profiles = function()
        local list, seen = {}, {}
        for line in config():gmatch("[^\r\n]+") do
            local hosts = line:match("^%s*[Hh][Oo][Ss][Tt]%s*[%s=]%s*(.+)$")
            for host in (hosts or ""):gmatch("%S+") do
                host = host:gsub('"', "")
                -- Motifs et exclusions : pas des hôtes.
                if not host:find("[*?!]") and host:sub(1, 1) ~= "-" and not seen[host] then
                    seen[host] = true
                    list[#list + 1] = { name = "ssh " .. host, command = { "ssh", "--", host } }
                end
            end
        end
        return list
    end,
}
