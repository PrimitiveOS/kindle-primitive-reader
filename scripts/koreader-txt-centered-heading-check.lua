-- Compare the authored centered-heading TXT fixture through the pinned CREngine.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-centered-heading-check.lua" \
--     "$reader/tests/fixtures/txt-layout-centered-heading.txt" \
--     "$reader/build/reading/koreader-txt-centered-heading-check/cache" \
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
view:setFontSize(32)
assert(view:loadDocument(source, false))
view:setIntProperty("crengine.file.txt.preformatted", 0)
view:renderDocument()

local frame = BB.new(1264, 1680, BB.TYPE_BB8)
view:gotoPage(1)
view:drawCurrentPage(frame, false, false, false, false)
frame:writePNG(captures .. "/koreader-txt-centered-heading.png", false)
view:gotoPage(2)
view:drawCurrentPage(frame, false, false, false, false)
frame:writePNG(captures .. "/koreader-txt-centered-heading-page2.png", false)
print(string.format("TXT centered heading pages=%d", view:getPages()))
frame:free()
view:close()
Device:exit()
