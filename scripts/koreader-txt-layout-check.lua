-- Compare KOReader's default Keep lines and Auto-detect TXT import on an
-- authored fixture. Run from the pinned runtime/koreader directory:
--   ./luajit "$reader/scripts/koreader-txt-layout-check.lua" \
--     "$reader/tests/fixtures/txt-layout-wrapped.txt" \
--     "$reader/build/reading/koreader-txt-layout-check/cache" \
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
local first_line = "This short prose line stays on one screen and continues 0."
local next_line = "This short prose line stays on one screen and continues 1."
local expected = first_line .. " " .. next_line
local lines = {}
for index = 0, 5 do
    lines[index + 1] = "This short prose line stays on one screen and continues " .. index .. "."
end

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
    -- KOReader applies this preference after TXT load; CREngine then reloads the
    -- file under the selected import mode.
    view:setIntProperty("crengine.file.txt.preformatted", preformatted)
    view:renderDocument()
    local pages = view:getPages()
    local first = assert(view:findAllText(first_line, false, false, 8, true, 0, 255))[1]
    local second = assert(view:findAllText(next_line, false, false, 8, true, 0, 255))[1]
    local extracted = view:getTextFromXPointers(first.start, second["end"])
        :gsub("%s+", " "):gsub("^%s+", ""):gsub("%s+$", "")
    assert(extracted == expected, "CREngine source range must retain words across physical lines")
    local first_words = assert(view:getWordBoxesFromPositions(first.start, first["end"], true))
    local second_words = assert(view:getWordBoxesFromPositions(second.start, second["end"], true))
    local last_word, first_next_word = first_words[#first_words], second_words[1]
    local on_same_line = last_word.y0 < first_next_word.y1 and first_next_word.y0 < last_word.y1
    local row_boxes = {}
    for index, line in ipairs(lines) do
        local match = assert(view:findAllText(line, false, false, 8, true, 0, 255))[1]
        local words = assert(view:getWordBoxesFromPositions(match.start, match["end"], true))
        row_boxes[index] = words[1]
    end
    assert(not on_same_line, "CREngine must preserve the physical line boundary in both TXT modes")
    local frame = BB.new(width, height, BB.TYPE_BB8)
    view:gotoPage(1)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-txt-layout-" .. name .. ".png", false)
    local rows = {}
    for _, box in ipairs(row_boxes) do
        rows[#rows + 1] = string.format("%d,%d", box.x0, box.y0)
    end
    print(string.format("TXT %s pages=%d row-origins=%s", name, pages, table.concat(rows, " ")))
    frame:free()
    view:close()
end

render(1, "keep-lines")
render(0, "auto-detect")
Device:exit()
