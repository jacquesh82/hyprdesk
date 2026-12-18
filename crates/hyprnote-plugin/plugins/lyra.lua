-- Demander à LYRA (MLG-716) : un panneau de conversation sur le document
-- ouvert, ou sa sélection. Lire, résumer, expliquer restent dans le panneau ;
-- relire, traduire, continuer et toute modification demandée reviennent en
-- propositions, que la personne applique ou écarte.
--
-- Plugin livré, écrit sur l'API publique hn.* comme ceux de la personne :
-- un modèle pour les siens.

local fr = hn.lang == "fr"
local function T(f, e) return fr and f or e end

-- Texte envoyé au plus (caractères) : au-delà, l'extrait est dit, et rien
-- ne remplace le document entier.
local MAX = 60000
-- Échanges gardés dans le panneau.
local GARDES = 12

local echanges = {}   -- { question, reponse, erreur }
local occupe = false
local dernier = nil   -- dernière réponse (copier, insérer)
local attente = {}    -- proposition en attente → son échange

local function extrait(doc)
    local texte = doc.text or ""
    if utf8.len(texte) and utf8.len(texte) > MAX then
        return string.sub(texte, 1, utf8.offset(texte, MAX + 1) - 1), true
    end
    return texte, false
end

local function consignes()
    return T(
        "Tu es LYRA, l'assistante du bureau hyprdesk, dans HyprNote (bloc-notes). "
        .. "On te donne un document (nom, format) et parfois une sélection. Réponds en français, "
        .. "en Markdown court, sans préambule. Si la personne demande de MODIFIER le document, "
        .. "mets le texte de remplacement complet (de la sélection si elle est donnée, sinon "
        .. "du document entier) dans un seul bloc ```remplacement … ```, sans rien omettre ; "
        .. "le reste de ta réponse explique en une phrase ce que tu as changé.",
        "You are LYRA, the hyprdesk desktop assistant, inside HyprNote (a notepad). "
        .. "You get a document (name, format) and sometimes a selection. Answer in English, "
        .. "in short Markdown, with no preamble. If the person asks to CHANGE the document, "
        .. "put the complete replacement text (of the selection if one is given, otherwise of "
        .. "the whole document) in a single ```replacement … ``` block, leaving nothing out; "
        .. "the rest of your answer says in one sentence what you changed.")
end

local function contexte(doc)
    local texte, coupe = extrait(doc)
    local parties = {
        T("Document : ", "Document: ") .. doc.name .. " (" .. doc.language .. ", "
            .. doc.lines .. T(" lignes", " lines") .. T(", curseur ligne ", ", cursor on line ")
            .. doc.line .. ")",
    }
    if coupe then
        parties[#parties + 1] = T(
            "(Document long : seuls les " .. MAX .. " premiers caractères suivent.)",
            "(Long document: only the first " .. MAX .. " characters follow.)")
    end
    parties[#parties + 1] = "<document>\n" .. texte .. "\n</document>"
    if doc.selection and doc.selection ~= "" then
        parties[#parties + 1] = "<selection>\n" .. doc.selection .. "\n</selection>"
    end
    return table.concat(parties, "\n\n"), coupe
end

-- Retire un bloc de code qui entourerait toute la réponse.
local function nu(texte)
    local dedans = texte:match("^%s*```[%w_-]*\n(.-)\n```%s*$")
    return dedans or texte
end

-- Ce que vise la demande : « la sélection », « le document », et leurs
-- formes après « de ».
local function sur(doc)
    return doc.has_selection and T("la sélection", "the selection") or T("le document", "the document")
end
local function de(doc)
    return doc.has_selection and T("de la sélection", "of the selection") or T("du document", "of the document")
end
local function cible(doc)
    return doc.has_selection and T("sélection", "selection") or T("document entier", "whole document")
end
local function pret()
    return T("*Proposition prête, au-dessus : appliquez-la ou écartez-la.*",
        "*Suggestion ready, above: apply or discard it.*")
end

local dessiner

-- `libelle` : ce que le panneau montre de la demande ; `quand_fini` reçoit
-- la réponse, et rend un texte à montrer à sa place (une modification :
-- la proposition est déjà là).
local function demander(doc, question, quand_fini, libelle)
    local corps = contexte(doc)
    local e = { question = libelle or question }
    echanges[#echanges + 1] = e
    while #echanges > GARDES do table.remove(echanges, 1) end
    occupe = true
    hn.ai.ask({ system = consignes(), prompt = corps .. "\n\n" .. question }, function(ok, texte)
        occupe = hn.ai.busy()
        if ok then
            e.reponse = texte
            dernier = texte
            if quand_fini then
                local montre = quand_fini(texte, e)
                if montre then
                    -- Devenue proposition : ni copie ni insertion de la
                    -- réponse brute.
                    e.reponse = montre
                    dernier = nil
                end
            end
        else
            e.erreur = texte
        end
        dessiner()
    end)
    dessiner()
end

-- Une modification : jamais sur un document dont on n'a envoyé qu'un extrait.
local function modifier(doc, titre, question)
    local _, coupe = extrait(doc)
    if coupe and not doc.has_selection then
        echanges[#echanges + 1] = { question = titre .. " — " .. cible(doc), erreur = T(
            "Document trop long pour être modifié d'un coup : sélectionnez une partie.",
            "Document too long to change at once: select a part of it.") }
        dessiner()
        return
    end
    demander(doc, question, function(texte, e)
        attente[hn.propose{ title = titre, text = nu(texte) }] = e
        return pret()
    end, titre .. " — " .. cible(doc))
end

local gestes = {
    resumer = function(doc)
        demander(doc, T("Résume ", "Summarize ") .. sur(doc)
            .. T(" en quelques points.", " in a few points."), nil,
            T("Résumer — ", "Summarize — ") .. cible(doc))
    end,
    expliquer = function(doc)
        demander(doc, T("Explique ", "Explain ") .. sur(doc)
            .. T(" simplement.", " simply."), nil,
            T("Expliquer — ", "Explain — ") .. cible(doc))
    end,
    relire = function(doc)
        modifier(doc, T("Relecture", "Proofreading"), T(
            "Corrige l'orthographe, la grammaire et le style " .. de(doc)
                .. " sans en changer le sens ni la mise en forme. Réponds UNIQUEMENT par le texte corrigé.",
            "Fix spelling, grammar and style " .. de(doc)
                .. " without changing its meaning or formatting. Answer ONLY with the corrected text."))
    end,
    traduire = function(doc)
        modifier(doc, T("Traduction", "Translation"), T(
            "Traduis " .. sur(doc) .. " en anglais s'il est en français, sinon en français, "
                .. "en gardant la mise en forme. Réponds UNIQUEMENT par la traduction.",
            "Translate " .. sur(doc) .. " into English, or into French if it is already in English, "
                .. "keeping the formatting. Answer ONLY with the translation."))
    end,
    continuer = function(doc)
        demander(doc, T(
            "Écris la suite du document à partir de la ligne " .. doc.line
                .. " (un paragraphe, même ton, même format). Réponds UNIQUEMENT par le texte à insérer.",
            "Write what comes next in the document from line " .. doc.line
                .. " (one paragraph, same tone, same format). Answer ONLY with the text to insert."),
            function(texte, e)
                attente[hn.propose{ title = T("Suite", "Continuation"), text = nu(texte), scope = "cursor" }] = e
                return pret()
            end, T("Continuer — ligne ", "Continue — line ") .. doc.line)
    end,
}

-- Une question libre : une modification demandée revient en proposition.
local function question(doc, q)
    demander(doc, q, function(texte, e)
        local remplacement = texte:match("```remplacement[^\n]*\n(.-)\n```")
            or texte:match("```replacement[^\n]*\n(.-)\n```")
        if remplacement then
            local _, coupe = extrait(doc)
            if coupe and not doc.has_selection then return end
            attente[hn.propose{ title = T("Modification", "Change"), text = remplacement }] = e
            -- Le bloc de remplacement est dans la proposition : la réponse
            -- n'en garde que l'explication.
            local reste = texte:gsub("```[%w_-]*\n.-\n```", ""):gsub("^%s+", ""):gsub("%s+$", "")
            return (reste ~= "" and reste .. "\n\n" or "") .. pret()
        end
    end)
end

dessiner = function()
    local doc = hn.document()
    local v = {
        { type = "text", tone = "muted", text = doc.has_selection
            and T("Sur la sélection de ", "On the selection of ") .. doc.name
            or T("Sur ", "On ") .. doc.name .. " (" .. doc.lines .. T(" lignes)", " lines)") },
        { type = "buttons",
            { id = "resumer", label = T("Résumer", "Summarize"), enabled = not occupe },
            { id = "expliquer", label = T("Expliquer", "Explain"), enabled = not occupe },
            { id = "relire", label = T("Relire", "Proofread"), enabled = not occupe },
            { id = "traduire", label = T("Traduire", "Translate"), enabled = not occupe },
            { id = "continuer", label = T("Continuer", "Continue"), enabled = not occupe },
        },
        { type = "separator" },
    }
    if #echanges == 0 then
        v[#v + 1] = { type = "text", tone = "muted", text = T(
            "Posez une question sur ce document, ou demandez une modification : elle vous sera proposée avant d'être appliquée.",
            "Ask a question about this document, or ask for a change: it is shown to you before it is applied.") }
    end
    for _, e in ipairs(echanges) do
        v[#v + 1] = { type = "markdown", text = "**" .. T("Vous", "You") .. "** — " .. e.question }
        if e.reponse then
            v[#v + 1] = { type = "markdown", text = e.reponse }
        elseif e.erreur then
            v[#v + 1] = { type = "text", tone = "error", text = e.erreur }
        end
    end
    if occupe then
        v[#v + 1] = { type = "busy", text = T("LYRA réfléchit…", "LYRA is thinking…") }
        v[#v + 1] = { type = "buttons", { id = "annuler", label = T("Annuler", "Cancel") } }
    end
    v[#v + 1] = { type = "input", id = "question",
        placeholder = T("Demander à LYRA…", "Ask LYRA…"), submit = T("Envoyer", "Send") }
    if dernier and not occupe then
        v[#v + 1] = { type = "buttons",
            { id = "copier", label = T("Copier la réponse", "Copy answer") },
            { id = "inserer", label = T("Insérer au curseur", "Insert at cursor") },
            { id = "effacer", label = T("Effacer", "Clear") },
        }
    end
    hn.panel(v)
end

return {
    api = 1,
    name = T("Demander à LYRA", "Ask LYRA"),
    description = T(
        "LYRA lit le document ouvert (ou sa sélection), le résume, l'explique, le relit, le traduit ; ses modifications vous sont proposées avant d'être appliquées.",
        "LYRA reads the open document (or its selection), summarizes, explains, proofreads, translates it; its changes are shown to you before they are applied."),
    permissions = { "read_document", "edit_document", "ai" },
    actions = {
        { id = "resumer", label = T("Résumer avec LYRA", "Summarize with LYRA"), key = "ctrl+shift+l",
          run = function(doc) gestes.resumer(doc) end },
    },
    panel = {
        title = "LYRA",
        open = function(_) dessiner() end,
        event = function(e, doc)
            if e.id == "question" then
                local q = (e.value or ""):gsub("^%s+", ""):gsub("%s+$", "")
                if q ~= "" and not occupe then question(doc, q) end
            elseif e.id == "annuler" then
                hn.ai.cancel()
            elseif e.id == "copier" and dernier then
                hn.clipboard(dernier)
            elseif e.id == "inserer" and dernier then
                hn.propose{ title = T("Réponse de LYRA", "LYRA's answer"), text = nu(dernier), scope = "cursor" }
            elseif e.id == "effacer" then
                echanges, dernier, attente = {}, nil, {}
                dessiner()
            elseif gestes[e.id] and not occupe then
                gestes[e.id](doc)
            end
        end,
    },
    -- Proposition tranchée : l'échange le dit.
    proposal = function(id, appliquee)
        local e = attente[id]
        if not e then return end
        attente[id] = nil
        local etat = appliquee and T("*Appliquée.*", "*Applied.*") or T("*Écartée.*", "*Discarded.*")
        local i = e.reponse and e.reponse:find(pret(), 1, true)
        e.reponse = i and (e.reponse:sub(1, i - 1) .. etat) or etat
        dessiner()
    end,
    -- Autre document : autre conversation.
    document = function(_)
        hn.ai.cancel()
        echanges, dernier, attente = {}, nil, {}
        dessiner()
    end,
}
