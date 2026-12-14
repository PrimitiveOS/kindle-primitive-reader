-- Compare CRE's opening-title context when the first two short lines touch.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-generic-wrapped-title-check.lua" \
--     "$reader/tests/fixtures/txt-layout-generic-wrapped-title.txt" \
--     "$reader/build/reading/koreader-txt-generic-wrapped-title-check/cache" \
--     "$reader/build/parity-review/koreader-macos-reference/runtime/koreader/fonts/noto/NotoSans-Regular.ttf" \
--     "$reader/docs/screenshots"
require("setupkoenv")
G_defaults = require("luadefaults"):open()
G_reader_settings = require("luasettings"):wrap({})
local Device = require("device")
require("document/canvascontext"):init(Device)
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
local source, cache, font, captures = assert(arg[1]), assert(arg[2]), assert(arg[3]), assert(arg[4])
Cre.initCache(cache, 0, true, 1)
Cre.registerFont(font)

local view = Cre.newDocView(1264, 1680, 1)
view:setStyleSheet("./data/txt.css", "")
view:setVisiblePageCount(1, false)
view:setHeaderInfo(0)
view:setPageMargins(54, 54, 54, 54)
view:setIntProperty("crengine.render.dpi", 96)
view:setFontFace("Noto Sans")
view:setFontSize(42)
assert(view:loadDocument(source, false))
view:setIntProperty("crengine.file.txt.preformatted", 0)
view:renderDocument()

local function page_of(text)
    local match = assert((view:findAllText(text, false, false, 8, true, 0, 255) or {})[1], text)
    return view:getPageFromXPointer(match.start)
end

local first_page = page_of("A short paragraph begins here.")
local second_page = page_of("Another physical line continues it.")
local body_page = page_of("A later paragraph carries enough text")
local frame = BB.new(1264, 1680, BB.TYPE_BB8)
for _, page in ipairs({first_page, second_page, body_page}) do
    view:gotoPage(page)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-generic-wrapped-title-page" .. page .. ".png", false)
end
print(string.format("TXT generic wrapped title first_page=%d second_page=%d body_page=%d pages=%d",
    first_page, second_page, body_page, view:getPages()))
frame:free()
view:close()
Device:exit()
