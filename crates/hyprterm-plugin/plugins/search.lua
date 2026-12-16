-- Recherche dans le terminal et son historique.
return {
    api = 1,
    name = ht.t("Recherche"),
    description = ht.t("Chercher un texte ou une expression régulière dans l'historique du terminal."),
    permissions = { "read_screen" },
    options = { selection = true },
    labels = { selection = ht.t("Chercher le texte sélectionné") },
    actions = {
        {
            id = "open",
            label = ht.t("Rechercher…"),
            key = "ctrl+shift+f",
            run = function(o, ctx)
                ht.search(o.selection and ctx.selection or nil)
            end,
        },
    },
}
