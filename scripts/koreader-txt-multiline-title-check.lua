-- Compare CRE's opening-title handling for two short source rows preceding
-- indented prose. Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-multiline-title-check.lua" \
--     "$reader/tests/fixtures/txt-layout-multiline-title.txt" \
--     "$reader/build/reading/koreader-txt-multiline-title-check/cache" \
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

local title_page = page_of("The quiet river")
local continuation_page = page_of("at dusk")
local following_page = page_of("Paragraph 0 starts.")
local frame = BB.new(1264, 1680, BB.TYPE_BB8)
view:gotoPage(title_page)
view:drawCurrentPage(frame, false, false, false, false)
frame:writePNG(captures .. "/koreader-txt-multiline-title.png", false)
if continuation_page ~= title_page then
    view:gotoPage(continuation_page)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-multiline-title-continuation.png", false)
end
print(string.format(
    "TXT multiline title title_page=%d continuation_page=%d following_page=%d pages=%d",
    title_page, continuation_page, following_page, view:getPages()))
frame:free()
view:close()
Device:exit()
