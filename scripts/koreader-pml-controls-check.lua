-- Render the standalone PML control fixture through the pinned CREngine.
-- Run from build/parity-review/koreader-macos-reference/runtime/koreader:
--   ./luajit "$reader/scripts/koreader-pml-controls-check.lua" \
--     "$reader/tests/fixtures/txt-layout-pml-controls.txt" \
--     "$reader/build/reading/koreader-pml-controls-check/cache" \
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
local expected = arg[5]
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
view:setFontSize(32)
assert(view:loadDocument(source, false))
view:setIntProperty("crengine.file.txt.preformatted", 0)
view:renderDocument()

local pages = view:getPages()
assert(pages > 0, "CREngine PML import should create reading pages")
local toc = view:getToc()
print(string.format("PML contents count=%d", #toc))
for index, entry in ipairs(toc) do
    print(string.format("PML contents[%d]=%s", index, tostring(entry.title)))
end
local checks = expected and { expected } or {
    "First chapter",
    "Second-level title",
    "Inline styled chapter title",
    "A multiline",
    "title with italics",
    "Cross-line link:",
    "physical lines",
    "outer marker closes both styles.",
}
for _, text in ipairs(checks) do
    assert(view:findAllText(text, false, false, 8, true, 0, 255), "missing PML text: " .. text)
end

local frame = BB.new(width, height, BB.TYPE_BB8)
for page = 1, pages do
    view:gotoPage(page)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(string.format("%s/koreader-pml-controls-page%d.png", captures, page), false)
end
print(string.format("PML controls pages=%d", pages))
frame:free()
view:close()
Device:exit()
