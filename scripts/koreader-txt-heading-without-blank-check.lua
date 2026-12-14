-- Compare CRE's chapter-start detection when prose follows without a blank line.
-- Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-heading-without-blank-check.lua" \
--     "$reader/tests/fixtures/txt-layout-heading-without-blank.txt" \
--     "$reader/build/reading/koreader-txt-heading-without-blank-check/cache" \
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

local function render(preformatted, name)
    local view = Cre.newDocView(1264, 1680, 1)
    view:setStyleSheet("./data/txt.css", "")
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(54, 54, 54, 54)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(42)
    assert(view:loadDocument(source, false))
    view:setIntProperty("crengine.file.txt.preformatted", preformatted)
    view:renderDocument()

    local function page_of(text)
        local match = assert((view:findAllText(text, false, false, 8, true, 0, 255) or {})[1], text)
        return view:getPageFromXPointer(match.start)
    end
    local opening_page = page_of("Opening prose introduces")
    local chapter_page = page_of("Chapter 2")
    if preformatted == 0 then
        assert(chapter_page > opening_page, "Auto-detect starts the chapter title on a new page")
    else
        assert(chapter_page == opening_page, "Keep lines preserves CRE's title on the opening page")
    end

    local frame = BB.new(1264, 1680, BB.TYPE_BB8)
    view:gotoPage(chapter_page)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-heading-without-blank-" .. name .. ".png", false)
    print(string.format("TXT heading-no-blank mode=%s opening_page=%d chapter_page=%d pages=%d",
        name, opening_page, chapter_page, view:getPages()))
    frame:free()
    view:close()
end

render(1, "keep-lines")
render(0, "auto-detect")
Device:exit()
