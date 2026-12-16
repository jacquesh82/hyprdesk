-- Conteneurs en marche : un shell dedans, dans un onglet ou un panneau.
local function lines(argv)
    local list = {}
    for line in ht.exec(argv, { timeout = 3 }).stdout:gmatch("[^\r\n]+") do
        list[#list + 1] = line
    end
    return list
end

return {
    api = 1,
    name = ht.t("Conteneurs"),
    description = ht.t("Propose un shell dans les conteneurs podman, docker, distrobox et toolbox."),
    permissions = { "exec" },
    actions = {
        {
            id = "open",
            label = ht.t("Ouvrir un conteneur…"),
            run = function()
                ht.pick_profile()
            end,
        },
    },
    profiles = function()
        local found = {}
        for _, name in ipairs(lines({ "sh", "-c", "for p in podman docker distrobox toolbox; do command -v $p >/dev/null && echo $p; done" })) do
            found[name] = true
        end
        local list, boxes = {}, {}
        if found.distrobox then
            for _, l in ipairs(lines({ "distrobox", "list", "--no-color" })) do
                local name = l:match("^%x+%s*|%s*(%S+)")
                if name then
                    boxes[name] = true
                    list[#list + 1] = { name = "distrobox " .. name, command = { "distrobox", "enter", name } }
                end
            end
        end
        if found.toolbox then
            for _, l in ipairs(lines({ "toolbox", "list", "--containers" })) do
                local name = l:match("^%x+%s+(%S+)")
                if name and not boxes[name] then
                    boxes[name] = true
                    list[#list + 1] = { name = "toolbox " .. name, command = { "toolbox", "enter", name } }
                end
            end
        end
        for _, engine in ipairs({ "podman", "docker" }) do
            if found[engine] then
                for _, name in ipairs(lines({ engine, "ps", "--format", "{{.Names}}" })) do
                    if not boxes[name] then
                        list[#list + 1] = {
                            name = engine .. " " .. name,
                            command = { engine, "exec", "-it", name, "sh", "-c", "exec $(command -v bash || echo sh)" },
                        }
                    end
                end
            end
        end
        return list
    end,
}
