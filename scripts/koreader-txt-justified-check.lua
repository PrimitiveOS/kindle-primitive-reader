-- Compare CRE's Keep lines and Auto-detect imports for fixed-right-edge TXT.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-justified-check.lua" \
--     "$reader/tests/fixtures/txt-layout-justified.txt" \
--     "$reader/build/reading/koreader-txt-justified-check/cache" \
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
local frame = BB.new(width, height, BB.TYPE_BB8)
for _, mode in ipairs({ {1, "keep-lines"}, {0, "auto-detect"} }) do
    local view = Cre.newDocView(width, height, 1)
    view:setStyleSheet("./data/txt.css", "")
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(54, 54, 54, 54)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(42)
    assert(view:loadDocument(source, false))
    view:setIntProperty("crengine.file.txt.preformatted", mode[1])
    view:renderDocument()
    local pages = view:getPages()
    assert(pages > 0)
    assert(view:findAllText("Every paragraph line has one measured right edge", false, false, 8, true, 0, 255))
    assert(view:findAllText("fixture: 00", false, false, 8, true, 0, 255))
    assert(view:findAllText("fixture: 17", false, false, 8, true, 0, 255))
    view:gotoPage(1)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-justified-" .. mode[2] .. ".png", false)
    print(string.format("TXT %s pages=%d right-edge=78 columns", mode[2], pages))
    view:close()
end
frame:free()
Device:exit()
