-- Compare CRE's generic title context after a physically wrapped opening
-- paragraph. Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-wrapped-opening-paragraph-title-check.lua" \
--     "$reader/tests/fixtures/txt-layout-wrapped-opening-paragraph-title.txt" \
--     "$reader/build/reading/koreader-txt-wrapped-opening-paragraph-title-check/cache" \
--     "$reader/build/parity-review/koreader-macos-reference/runtime/koreader/fonts/noto/NotoSans-Regular.ttf" \
--     "$reader/docs/screenshots" wrapped-opening-title "Opening prose continues" "A later quiet title" \
--     "The second wrapped line"
require("setupkoenv")
G_defaults = require("luadefaults"):open()
G_reader_settings = require("luasettings"):wrap({})
local Device = require("device")
require("document/canvascontext"):init(Device)
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
local source, cache, font, captures = assert(arg[1]), assert(arg[2]), assert(arg[3]), assert(arg[4])
local capture_prefix = arg[5] or "wrapped-opening-title"
local opening_text = arg[6] or "Opening prose continues"
local title_text = arg[7] or "A later quiet title"
local wrapped_text = arg[8] or "The second wrapped line"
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

local opening_page = page_of(opening_text)
local wrapped_page = page_of(wrapped_text)
local title_page = page_of(title_text)
local body_matches = view:findAllText("The body begins", false, false, 8, true, 0, 255) or {}
local body_page = #body_matches > 0 and view:getPageFromXPointer(body_matches[1].start) or -1
local frame = BB.new(1264, 1680, BB.TYPE_BB8)
for _, page in ipairs({opening_page, wrapped_page, title_page}) do
    view:gotoPage(page)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-" .. capture_prefix .. "-page" .. page .. ".png", false)
end
print(string.format(
    "TXT wrapped opening title opening_page=%d wrapped_page=%d title_page=%d body_page=%d pages=%d",
    opening_page, wrapped_page, title_page, body_page, view:getPages()))
frame:free()
view:close()
Device:exit()
