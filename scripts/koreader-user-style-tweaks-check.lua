-- Compare reusable CSS tweak discovery, defaults, document overrides and rendering
-- against the pinned KOReader runtime.
-- Run from runtime/koreader with KO_HOME set to a fresh profile:
--   ./luajit "$reader/scripts/koreader-user-style-tweaks-check.lua" \
--     "$scratch/cache" "$reader/tests/fixtures/ruby-inline.xhtml" \
--     "$reader/tests/fixtures/fonts/NotoSans-Regular.ttf" "$scratch/output"
require("setupkoenv")
G_defaults = require("luadefaults"):open()
local Settings = require("luasettings")
local DataStorage = require("datastorage")
local lfs = require("libs/libkoreader-lfs")
G_reader_settings = Settings:wrap({})
local Device = require("device")
require("document/canvascontext"):init(Device)
local Typeset = require("apps/reader/modules/readertypeset")
local StyleTweak = require("apps/reader/modules/readerstyletweak")
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
local cache, source, font, output = assert(arg[1]), assert(arg[2]), assert(arg[3]), assert(arg[4])
local file_name = "comfortable-reading.css"
local tweak_id = file_name
local tweak_css = "p { font-size: 150% !important; }"
local data_dir = DataStorage:getDataDir()
local tweak_dir = data_dir .. "/styletweaks"
if lfs.attributes(tweak_dir, "mode") ~= "directory" then
    assert(lfs.mkdir(tweak_dir))
end
local file = assert(io.open(tweak_dir .. "/" .. file_name, "w"))
file:write(tweak_css)
file:close()

Cre.initCache(cache, 0, true, 1)
Cre.registerFont(font)
local applied = 0
local config = Settings:wrap({})
local controller = StyleTweak:new{ ui = {
    menu = { registerToMainMenu = function() end },
    doc_settings = config,
    handleEvent = function(_, event)
        assert(event.handler == "onApplyStyleSheet")
        applied = applied + 1
    end,
} }
controller:onReadSettings(config)
local menu = {}
controller:addToMainMenu(menu)
local function row(items, id)
    for _, item in ipairs(items) do
        if item.tweak_id == id then return item end
        if type(item.sub_item_table) == "table" then
            local found = row(item.sub_item_table, id)
            if found then return found end
        end
    end
end
local item = assert(row(menu.style_tweaks.sub_item_table, tweak_id))
assert(item.text_func():find("comfortable-reading", 1, true))
assert(not item.checked_func(), "a new user tweak defaults off")
assert(not controller:getCssText():find("font-size: 150%", 1, true))

-- Enable for one document, then inherit the all-books default.
item.callback()
assert(controller.doc_tweaks[tweak_id] == true)
assert(controller:getCssText():find("font-size: 150%", 1, true))
item.callback()
assert(controller.doc_tweaks[tweak_id] == nil)
assert(not controller:getCssText():find("font-size: 150%", 1, true))

-- Enable globally. A document can explicitly disable it without changing the default.
controller.global_tweaks[tweak_id] = true
controller:updateCssText(true)
assert(item.checked_func())
assert(controller:getCssText():find("font-size: 150%", 1, true))
item.callback()
assert(controller.doc_tweaks[tweak_id] == false)
assert(not controller:getCssText():find("font-size: 150%", 1, true))
assert(controller.global_tweaks[tweak_id] == true)
controller.doc_tweaks[tweak_id] = nil
controller:updateCssText(true)
assert(item.checked_func())
local active_css = assert(controller:getCssText())
assert(active_css:find("font-size: 150%", 1, true))

local width, height = 700, 900
local function render(css, name)
    local view = Cre.newDocView(width, height, 1)
    local typeset = setmetatable({ ui = {
        document = { setBlockRenderingFlags = function(_, flags)
            view:setIntProperty("crengine.render.block.rendering.flags", flags)
        end },
        handleEvent = function(_, event) assert(event.handler == "onUpdatePos") end,
    }}, { __index = Typeset })
    typeset:setBlockRenderingMode(2)
    view:setStyleSheet("./data/epub.css", css)
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(42, 42, 42, 42)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(36)
    assert(view:loadDocument(source, false))
    view:renderDocument()
    local hit = assert((view:findAllText("guide the boats home.", false, false, 16, true, 0, 255) or {})[1])
    local page = BB.new(width, height, BB.TYPE_BB8)
    page:fill(BB.COLOR_WHITE)
    view:drawCurrentPage(page, false, false, false, false)
    page:writePNG(output .. "/" .. name .. ".png", false)
    return view, page, hit.start, hit["end"]
end

local before_view, before, start_before, end_before = render("", "user-tweak-off")
local after_view, after, start_after, end_after = render(active_css, "user-tweak-on")
assert(start_before == start_after and end_before == end_after, "the CSS toggle preserves text positions")
local changed = 0
for y = 0, height - 1 do
    for x = 0, width - 1 do
        if before:getPixel(x, y):getColor8().a ~= after:getPixel(x, y):getColor8().a then
            changed = changed + 1
        end
    end
end
assert(changed > 100, "the enabled user CSS must change rendered pixels")
print("user style tweak", "file", file_name, "global default", "on", "document override", "off/inherit",
    "same anchor", start_before, "changed pixels", changed, "apply events", applied)
before:free()
after:free()
before_view:close()
after_view:close()
