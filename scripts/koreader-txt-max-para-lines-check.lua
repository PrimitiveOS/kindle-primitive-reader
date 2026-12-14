-- Compare CRE's import paragraph line caps in empty-line and indentation modes.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-max-para-lines-check.lua" \
--     "$reader/tests/fixtures/txt-layout-max-para-lines-empty.txt" \
--     "$reader/tests/fixtures/txt-layout-max-para-lines-indent.txt" \
--     "$reader/build/reading/koreader-txt-max-para-lines-check/cache" \
--     "$reader/build/parity-review/koreader-macos-reference/runtime/koreader/fonts/noto/NotoSans-Regular.ttf" \
--     "$reader/docs/screenshots"
require("setupkoenv")
G_defaults = require("luadefaults"):open()
G_reader_settings = require("luasettings"):wrap({})
local Device = require("device")
require("document/canvascontext"):init(Device)
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
local fixtures = { assert(arg[1]), assert(arg[2]) }
local cache, font, captures = assert(arg[3]), assert(arg[4]), assert(arg[5])
Cre.initCache(cache, 0, true, 1)
Cre.registerFont(font)

local width, height = 1264, 1680
local cases = {
    { name = "empty", before = "Main paragraph row 30:", after = "Main paragraph row 32:" },
    { name = "indent", before = "Baseline long line 30:", after = "Baseline long line 31:" },
}
for i, case in ipairs(cases) do
    local view = Cre.newDocView(width, height, 1)
    view:setStyleSheet("./data/txt.css", "")
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(54, 54, 54, 54)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(42)
    assert(view:loadDocument(fixtures[i], false))
    view:setIntProperty("crengine.file.txt.preformatted", 0)
    view:renderDocument()
    local records = {}
    for _, label in ipairs({ "before", "after" }) do
        local probe = case[label]
        local hit = assert((view:findAllText(probe, false, false, 8, true, 0, 255) or {})[1], probe)
        local page = view:getPageFromXPointer(hit.start)
        records[#records + 1] = string.format("%s=%d", label, page)
        view:gotoPage(page)
        local frame = BB.new(width, height, BB.TYPE_BB8)
        view:drawCurrentPage(frame, false, false, false, false)
        frame:writePNG(string.format("%s/koreader-txt-max-para-lines-%s-%s.png", captures, case.name, label), false)
        frame:free()
    end
    print(string.format("TXT max paragraph lines %s pages=%d %s", case.name, view:getPages(), table.concat(records, " ")))
    view:close()
end
Device:exit()
