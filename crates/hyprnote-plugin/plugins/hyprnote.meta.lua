---@meta
-- Annotations de l'API hn.* de HyprNote (LuaLS), posées à côté de vos
-- plugins. Un plugin est un fichier <nom>.lua (ou <nom>/init.lua) dans
-- ~/.config/hyprnote/plugins qui rend une table :
--
--   return {
--       api = 1,
--       name = hn.t{ fr = "Compteur", en = "Counter" },
--       description = "…",
--       permissions = { "read_document" },   -- read_document, edit_document, ai
--       actions = { { id = "compter", label = "Compter", key = "ctrl+alt+c",
--                     run = function(doc) … end } },
--       panel = { title = "Compteur",
--                 open = function(doc) hn.panel{ … } end,
--                 event = function(e, doc) … end },   -- e.id, e.value
--       document = function(doc) … end,               -- autre document ouvert
--       proposal = function(id, applied) … end,       -- proposition appliquée ou écartée
--   }
--
-- Le plugin ne modifie jamais le document : hn.propose montre la
-- modification, la personne l'applique (une seule annulation la défait).

---@class hn.Document
---@field path string|nil
---@field name string
---@field language string   text, markdown, json, yaml, xml, ini, toml
---@field line integer      ligne du curseur, à partir de 1
---@field lines integer
---@field length integer    en caractères
---@field has_selection boolean
---@field text string|nil       avec la permission read_document
---@field selection string|nil  avec la permission read_document

---@class hn.Block
---@field type "title"|"text"|"markdown"|"buttons"|"input"|"busy"|"separator"
---@field text string|nil
---@field tone "muted"|"error"|nil
---@field id string|nil
---@field placeholder string|nil
---@field submit string|nil
-- "buttons" : la table contient aussi ses boutons { id, label, primary, enabled }.

hn = {}
---Version de l'API.
hn.api = 1
---Langue de HyprNote : "fr" ou "en".
---@type "fr"|"en"
hn.lang = "fr"

---Texte dans la langue de HyprNote : hn.t{ fr = "…", en = "…" }.
---@param t table|string
---@return string
function hn.t(t) end

---Le document de l'évènement en cours.
---@return hn.Document
function hn.document() end

---Décrit le panneau du plugin.
---@param blocks hn.Block[]
function hn.panel(blocks) end

---Message bref dans le pied de HyprNote.
---@param text string
function hn.notify(text) end

---Copie un texte (seulement depuis une action, un bouton ou un champ).
---@param text string
function hn.clipboard(text) end

---Propose une modification (permission edit_document) ; rend son identifiant.
---scope : "selection" (par défaut s'il y en a une), "document", "cursor".
---@param p { text: string, title: string|nil, scope: "selection"|"document"|"cursor"|nil }
---@return string
function hn.propose(p) end

hn.ai = {}
---Pose une question à LYRA, ou au service choisi dans hyprdesk (permission ai,
---seulement depuis une action, un bouton ou un champ). Le rappel reçoit
---(true, réponse) ou (false, erreur) ; il voit le document de la question.
---@param q { system: string|nil, prompt: string }
---@param callback fun(ok: boolean, text: string)
---@return integer
function hn.ai.ask(q, callback) end

---Annule une question, ou toutes.
---@param id integer|nil
function hn.ai.cancel(id) end

---Des questions sont en cours.
---@return boolean
function hn.ai.busy() end
