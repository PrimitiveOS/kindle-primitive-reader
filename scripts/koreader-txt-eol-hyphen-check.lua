-- Compare CRE's end-of-line hyphen removal with Reader's TXT Auto-detect path.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-eol-hyphen-check.lua" \
--     "$reader/tests/fixtures/txt-layout-eol-hyphen.txt" \
--     "$reader/build/reading/koreader-txt-eol-hyphen-check/cache" \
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
local frame = BB.new(width, height, BB.TYPE_BB8)
for _, mode in ipairs({ { name = "keep-lines", value = 1 }, { name = "auto-detect", value = 0 } }) do
    view:setIntProperty("crengine.file.txt.preformatted", mode.value)
    view:renderDocument()
    view:gotoPage(1)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-eol-hyphen-" .. mode.name .. ".png", false)
    local hyphen_hits = view:findAllText("north-", false, false, 8, true, 0, 255) or {}
    if mode.value == 1 then
        assert(hyphen_hits[1], "Keep lines should retain the source hyphen")
    else
        assert(not hyphen_hits[1], "Auto-detect should remove the end-of-line hyphen")
        assert((view:findAllText("facing glass", false, false, 8, true, 0, 255) or {})[1])
    end
    print(string.format("TXT EOL hyphen mode=%s pages=%d retained-hyphens=%d", mode.name, view:getPages(), #hyphen_hits))
end
frame:free()
view:close()
Device:exit()
