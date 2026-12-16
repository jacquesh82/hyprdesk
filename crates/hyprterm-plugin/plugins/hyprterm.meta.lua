---@meta
-- API des plugins de HyprTerm (version 1), pour LuaLS.
-- Un plugin : ~/.config/hyprterm/plugins/<nom>.lua, qui rend une table.

---@class ht.Context
---@field pane integer Numéro du terminal
---@field focused boolean Il a le clavier
---@field cwd string? Dossier (permission read_screen)
---@field title string? Titre (permission read_screen)
---@field selection string? Texte sélectionné (permission read_screen)

---@class ht.CommandEnd: ht.Context
---@field status integer? Code de sortie
---@field duration number Secondes
---@field command string? Ligne de commande (permission read_screen)

---@class ht.Open
---@field command string[]? Programme et arguments (permission exec)
---@field cwd string?
---@field profile string? Profil de HyprTerm

---@class ht.Profile: ht.Open
---@field name string

---@class ht.Action
---@field id string
---@field label string
---@field key string? « ctrl+shift+f »
---@field run fun(o: table, ctx: ht.Context)

---@class ht.Hint
---@field pattern string Expression régulière
---@field label string
---@field action fun(o: table, text: string, ctx: ht.Context)

---@class ht.Plugin
---@field api integer?
---@field name string
---@field description string?
---@field permissions ("read_screen"|"send_text"|"exec"|"secrets")[]?
---@field options table<string, boolean|number|string>?
---@field labels table<string, string>? Nom affiché de chaque option
---@field actions ht.Action[]?
---@field hints ht.Hint[]?
---@field menu (fun(o: table, ctx: ht.Context): { label: string, run: fun(o: table, ctx: ht.Context) }[])?
---@field status (fun(o: table, ctx: ht.Context): { text: string, state: "active"|"warning"|"error"|nil }?)?
---@field profiles (fun(o: table): ht.Profile[])?
---@field on_command_end fun(o: table, ev: ht.CommandEnd)?
---@field on_cwd fun(o: table, ctx: ht.Context)?
---@field on_title fun(o: table, ctx: ht.Context)?
---@field on_bell fun(o: table, ctx: ht.Context)?
---@field on_password fun(o: table, ctx: ht.Context)? Un programme attend un mot de passe

ht = {}
ht.api = 1

---Traduit un texte livré avec HyprTerm.
---@param s string
---@return string
function ht.t(s) end
---@param o ht.Open?
function ht.new_tab(o) end
---@param o ht.Open?
function ht.new_window(o) end
---@param o (ht.Open|{ side: "right"|"bottom"|nil })?
function ht.split(o) end
---@param pane integer
function ht.focus(pane) end
---Permission send_text.
---@param text string
---@param pane integer?
function ht.send_text(text, pane) end
---@param title string
---@param body string?
function ht.notify(title, body) end
---Depuis une action, un menu ou un motif seulement.
---@param text string
function ht.clipboard(text) end
---Ouvre la barre de recherche.
---@param text string?
function ht.search(text) end
---Permission secrets : HyprTerm écrit le secret, le plugin ne le voit pas.
---@param entry string?
function ht.fill_secret(entry) end
---Ouvre le sélecteur sur les profils de ce plugin.
function ht.pick_profile() end
---@param url string
function ht.open_url(url) end
---Permission read_screen : l'écran, ou les `lines` dernières lignes.
---@param lines integer?
---@return string
function ht.screen_text(lines) end
---@return table<string, string> Couleurs du thème (« #rrggbb »)
function ht.theme() end
---@param name string
function ht.option(name) end
---Permission exec : attend la fin (5 s par défaut, 30 au plus).
---@param argv string[]
---@param o { timeout: number? }?
---@return { status: integer, stdout: string, stderr: string }
function ht.exec(argv, o) end
---Permission exec : lance sans attendre.
---@param argv string[]
function ht.spawn(argv) end
