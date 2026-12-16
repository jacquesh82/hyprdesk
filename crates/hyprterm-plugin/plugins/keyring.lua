-- Mots de passe du trousseau : le plugin demande à HyprTerm de remplir, il
-- ne voit jamais le secret.
return {
    api = 1,
    name = ht.t("Trousseau"),
    description = ht.t("Remplit un mot de passe rangé dans le trousseau quand un programme en demande un."),
    permissions = { "secrets" },
    actions = {
        {
            id = "fill",
            label = ht.t("Remplir un mot de passe…"),
            key = "ctrl+shift+k",
            run = function()
                ht.fill_secret()
            end,
        },
    },
}
