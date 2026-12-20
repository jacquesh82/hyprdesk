-- Textes reconnus à l'écran, en plus des adresses et des chemins : Ctrl +
-- clic agit, le menu contextuel le propose.
return {
    api = 1,
    name = ht.t("Textes reconnus"),
    description = ht.t("Ctrl+clic sur un identifiant de commit, une adresse IP ou une couleur : copié."),
    hints = {
        {
            pattern = [[\b[0-9a-f]{7,40}\b]],
            label = ht.t("Copier l'identifiant"),
            action = function(_, text)
                ht.clipboard(text)
            end,
        },
        {
            pattern = [[\b(?:\d{1,3}\.){3}\d{1,3}\b]],
            label = ht.t("Copier l'adresse IP"),
            action = function(_, text)
                ht.clipboard(text)
            end,
        },
        {
            pattern = [[#[0-9a-fA-F]{6}\b]],
            label = ht.t("Copier la couleur"),
            action = function(_, text)
                ht.clipboard(text)
            end,
        },
    },
}
