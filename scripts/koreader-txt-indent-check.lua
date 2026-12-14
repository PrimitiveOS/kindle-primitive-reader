-- Compare KOReader's Keep lines and Auto-detect import for detected indented
-- paragraph starts on the authored fixture.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-indent-check.lua" \
--     "$reader/tests/fixtures/txt-layout-indented-paragraphs.txt" \
--     "$reader/build/reading/koreader-txt-indent-check/cache" \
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
local paragraphs = {
    "Paragraph 0 starts.",
    "Paragraph 5 starts.",
    "Paragraph 10 starts.",
    "Paragraph 15 starts.",
}

local function render(preformatted, name)
    local view = Cre.newDocView(width, height, 1)
    view:setStyleSheet("./data/txt.css", "")
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(54, 54, 54, 54)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(32)
    assert(view:loadDocument(source, false))
    view:setIntProperty("crengine.file.txt.preformatted", preformatted)
    view:renderDocument()
    local pages = view:getPages()
    local frame = BB.new(width, height, BB.TYPE_BB8)
    view:gotoPage(1)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-indented-paragraphs-" .. name .. ".png", false)
    local origins = {}
    for _, paragraph in ipairs(paragraphs) do
        local match = assert(view:findAllText(paragraph, false, false, 8, true, 0, 255))[1]
        local words = assert(view:getWordBoxesFromPositions(match.start, match["end"], true))
        origins[#origins + 1] = string.format("%d,%d", words[1].x0, words[1].y0)
    end
    print(string.format("TXT %s pages=%d paragraph-origins=%s", name, pages, table.concat(origins, " ")))
    frame:free()
    view:close()
end

render(1, "keep-lines")
render(0, "auto-detect")
Device:exit()
