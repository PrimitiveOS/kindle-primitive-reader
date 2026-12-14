-- Compare CRE's paragraph boundary for a long explicit TXT chapter heading.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-long-heading-short-line-check.lua" \
--     "$reader/tests/fixtures/txt-layout-long-heading-short-line.txt" \
--     "$reader/build/reading/koreader-txt-long-heading-short-line-check/cache" \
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

local width, height = 1264, 1680
local view = Cre.newDocView(width, height, 1)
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
local page = BB.new(width, height, BB.TYPE_BB8)
view:gotoPage(1)
view:drawCurrentPage(page, false, false, false, false)
page:writePNG(captures .. "/koreader-txt-long-heading-short-line.png", false)

local probes = {
    "Chapter: A Chapter Title",
    "Morning clouds gathered above the western breakwater",
    "A brief closing line.",
    "The signal keeper answered from the tower",
}
local origins = {}
for _, probe in ipairs(probes) do
    local hit = assert((view:findAllText(probe, false, false, 8, true, 0, 255) or {})[1], probe)
    local boxes = assert(view:getWordBoxesFromPositions(hit.start, hit["end"], true))
    origins[#origins + 1] = string.format("%d:%d", view:getPageFromXPointer(hit.start), boxes[1].y0)
end
print(string.format("TXT long heading short-line pages=%d probe-pages-and-y=%s", view:getPages(), table.concat(origins, " ")))
page:free()
view:close()
Device:exit()
