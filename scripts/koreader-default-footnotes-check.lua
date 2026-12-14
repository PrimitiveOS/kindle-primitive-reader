-- Verify KOReader's fresh-install global footnote defaults on its pinned runtime.
-- Run from runtime/koreader with KO_HOME set to a fresh profile:
--   ./luajit "$reader/scripts/koreader-default-footnotes-check.lua"
require("setupkoenv")
G_defaults = require("luadefaults"):open()
local Settings = require("luasettings")
G_reader_settings = Settings:wrap({})
local Device = require("device")
require("document/canvascontext"):init(Device)
local StyleTweak = require("apps/reader/modules/readerstyletweak")

local config = Settings:wrap({})
local controller = StyleTweak:new{ ui = {
    menu = { registerToMainMenu = function() end },
    doc_settings = config,
    handleEvent = function() end,
} }
controller:onReadSettings(config)
assert(controller.global_tweaks["footnote-inpage_epub"] == true)
assert(controller.global_tweaks["footnote-inpage_fb2"] == true)
assert(controller.global_tweaks["inpage_footnote_font-size_smaller"] == true)
for _, id in ipairs({ "footnote-inpage_epub", "footnote-inpage_fb2" }) do
    local enabled, global = controller:isTweakEnabled(id)
    assert(enabled and global, id .. " must be on as a global default")
end
print("KOReader fresh-install defaults: EPUB notes on, FB2 notes on, legacy smaller note text")
