-- Run with the pinned native KOReader LuaJIT runtime and the shared XHTML fixture.
require("setupkoenv")
G_defaults = require("luadefaults"):open()
local Settings = require("luasettings")
G_reader_settings = Settings:wrap({})
require("document/canvascontext"):init(require("device"))
local Typeset = require("apps/reader/modules/readertypeset")
local StyleTweak = require("apps/reader/modules/readerstyletweak")
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
local book, cache, font, output = assert(arg[1]), assert(arg[2]), assert(arg[3]), assert(arg[4])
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
local ruby_inline = assert(row(menu.style_tweaks.sub_item_table, "ruby_inline"))
assert(not ruby_inline.checked_func())

local width, height, margin = 700, 900, 42
local function open()
    local view = Cre.newDocView(width, height, 1)
    local typeset = setmetatable({ ui = {
        document = { setBlockRenderingFlags = function(_, flags)
            view:setIntProperty("crengine.render.block.rendering.flags", flags)
        end },
        handleEvent = function(_, event) assert(event.handler == "onUpdatePos") end,
    }}, { __index = Typeset })
    typeset:setBlockRenderingMode(2)
    view:setStyleSheet("./data/epub.css", assert(controller:getCssText()))
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(margin, margin, margin, margin)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(36)
    assert(view:loadDocument(book, false))
    view:renderDocument()
    return view
end

local function frame(view, filename)
    local page = BB.new(width, height, BB.TYPE_BB8)
    view:drawCurrentPage(page, false, false, false, false)
    page:writePNG(output .. "/" .. filename .. ".png", false)
    local pixels = {}
    for y = 0, height - 1 do
        for x = 0, width - 1 do
            pixels[#pixels + 1] = page:getPixel(x, y):getColor8().a
        end
    end
    page:free()
    return pixels
end

local function anchor(view)
    local hits = assert(view:findAllText("guide the boats home.", false, false, 16, true, 0, 255))
    assert(#hits == 1)
    local hit = hits[1]
    assert(view:getTextFromXPointers(hit.start, hit["end"]) == "guide the boats home.")
    return hit.start, hit["end"]
end

local before_view = open()
local before_start, before_end = anchor(before_view)
local before_pages = before_view:getPages()
local before_pixels = frame(before_view, "ruby-annotated")
before_view:close()

local before_applied = applied
ruby_inline.callback()
assert(ruby_inline.checked_func() and applied == before_applied + 1)
assert(controller:getCssText():find("display: inline !important;", 1, true) ~= nil)

local inline_view = open()
local inline_start, inline_end = anchor(inline_view)
local inline_pages = inline_view:getPages()
local inline_pixels = frame(inline_view, "ruby-inline")
inline_view:close()
assert(before_start == inline_start and before_end == inline_end,
    "toggling ruby_inline must preserve the reading anchor")
assert(before_pages == inline_pages, "the short Ruby specimen should stay on one page")
local changed = 0
for index, value in ipairs(before_pixels) do
    if value ~= inline_pixels[index] then changed = changed + 1 end
end
assert(changed > 100, "ruby_inline must change the rendered page")
print("ruby_inline", "same anchor", before_start, "pages", before_pages, "changed pixels", changed)
