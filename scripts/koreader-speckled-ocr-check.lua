-- Render a text page through KOReader's CRE engine clean, with 260 random 1-3 px specks, and
-- despeckled (dark components of at most 3 px per side removed). Run the installed Tesseract
-- (psm 3, tsv) on each PNG and compare word lists: speckles cost 14 lost and 13 added words;
-- the despeckled page costs 2 and 2 against the clean page. Mirrors src/ocr_despeckle.rs.
-- Run from the KOReader install directory:
--   KO_HOME="$scratch/profile" ./luajit "$reader/scripts/koreader-speckled-ocr-check.lua" "$scratch/cache" "$reader/tests/fixtures/field-notes-epub3.epub" "$reader/tests/fixtures/fonts/NotoSans-Regular.ttf" "$scratch/page"
require("setupkoenv")
G_defaults = require("luadefaults"):open()
local DataStorage = require("datastorage")
G_reader_settings = require("luasettings"):open(DataStorage:getDataDir() .. "/settings.reader.lua")
local Device = require("device")
require("document/canvascontext"):init(Device)
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
require("ui/widget/notification").notify = function() end

-- Remove dark connected components whose bounding box is at most `max_side` px per side
-- (KOReader's speck ignore, approximated): flood fill over dark pixels (value < 128).
local function despeckle(bb, max_side)
    local w, h = bb:getWidth(), bb:getHeight()
    local seen = {}
    local removed = 0
    local function dark(x, y) return x >= 0 and y >= 0 and x < w and y < h and bb:getPixelP(x, y)[0].a < 128 end
    for y0 = 0, h - 1 do
        for x0 = 0, w - 1 do
            local key = y0 * w + x0
            if dark(x0, y0) and not seen[key] then
                local stack, pixels = {{x0, y0}}, {}
                seen[key] = true
                local minx, maxx, miny, maxy = x0, x0, y0, y0
                while #stack > 0 do
                    local p = table.remove(stack)
                    local x, y = p[1], p[2]
                    pixels[#pixels + 1] = p
                    if x < minx then minx = x end
                    if x > maxx then maxx = x end
                    if y < miny then miny = y end
                    if y > maxy then maxy = y end
                    for dy = -1, 1 do for dx = -1, 1 do
                        local nx, ny = x + dx, y + dy
                        local k = ny * w + nx
                        if (dx ~= 0 or dy ~= 0) and dark(nx, ny) and not seen[k] then
                            seen[k] = true
                            stack[#stack + 1] = {nx, ny}
                        end
                    end end
                end
                if maxx - minx + 1 <= max_side and maxy - miny + 1 <= max_side then
                    for _, p in ipairs(pixels) do bb:getPixelP(p[1], p[2])[0].a = 255 end
                    removed = removed + 1
                end
            end
        end
    end
    return removed
end

local cache, source, font, out = arg[1], arg[2], arg[3], arg[4]
Cre.initCache(cache, 0, true, 1)
Cre.registerFont(font)
local width, height = 1264, 1606
local view = Cre.newDocView(width, height, 1)
view:setStyleSheet("./data/epub.css", "")
view:setVisiblePageCount(1, false)
view:setHeaderInfo(0)
view:setPageMargins(54, 54, 54, 54)
view:setFontFace("Noto Sans")
view:setFontSize(32)
view:setIntProperty("crengine.render.dpi", 96)
view:setIntProperty("font.hinting.mode", 0)
assert(view:loadDocument(source, false))
view:renderDocument()
local bb = BB.new(width, height, BB.TYPE_BB8)
view:gotoPage(1)
view:drawCurrentPage(bb, false, false, false, false)
bb:writePNG(out .. "-clean.png", false)
-- Speckles: random 1-3 px dark squares, deterministic seed.
math.randomseed(3)
for _ = 1, 260 do
    local s = ({1, 2, 2, 3})[math.random(4)]
    local x, y = math.random(54, width - 60), math.random(54, height - 60)
    for dy = 0, s - 1 do for dx = 0, s - 1 do
        bb:getPixelP(x + dx, y + dy)[0].a = 0
    end end
end
bb:writePNG(out .. "-speckled.png", false)
local removed = despeckle(bb, 3)
print("DESPECKLE removed", removed)
bb:writePNG(out .. "-despeckled.png", false)
bb:free()
view:close()
Device:exit()
