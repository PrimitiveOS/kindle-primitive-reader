-- Native replay of KOReader's reflow path on the pinned runtime (C-1 oracle).
-- Mirrors KoptInterface:reflowPage: render the page into the context, set the reflow zoom
-- (1.5 * zoom * quality * device width / page width), then run k2pdfopt_reflow_bmp.
-- Earlier harnesses called optimizePage instead, which does not reflow.
-- Each configuration prints the reflowed size and two measures of its ink. Speckle size,
-- indent detection, render quality and background cleanup are varied here.
-- Run from the KOReader install directory:
--   KO_HOME="$scratch/profile" ./luajit "$reader/scripts/koreader-reflow-check.lua" \
--     "$scratch/out" "$reader/tests/fixtures/speckled-scan.pdf" 1.0
local out_dir, pdf = assert(arg[1]), assert(arg[2])
local user_zoom = tonumber(arg[3]) or 1.0
os.setlocale("C", "numeric")
require("setupkoenv")
local mupdf = require("ffi/mupdf")
local KOPTContext = require("ffi/koptcontext")
local DrawContext = require("ffi/drawcontext")

local function ink_stats(bb)
    local width, height = bb:getWidth(), bb:getHeight()
    local dark, isolated, gray = 0, 0, 0
    local function is_dark(x, y)
        return x >= 0 and y >= 0 and x < width and y < height and bb:getPixelP(x, y)[0].a < 128
    end
    for y = 0, height - 1 do
        for x = 0, width - 1 do
            local value = bb:getPixelP(x, y)[0].a
            gray = gray + value
            if value < 128 then
                dark = dark + 1
                local around = false
                for dy = -1, 1 do
                    for dx = -1, 1 do
                        if (dx ~= 0 or dy ~= 0) and is_dark(x + dx, y + dy) then around = true end
                    end
                end
                if not around then isolated = isolated + 1 end
            end
        end
    end
    return dark, isolated, gray
end

local configs = {
    {name = "base",          defect = 1.0, indent = 1, quality = 1.0, background = false},
    {name = "defect3",       defect = 3.0, indent = 1, quality = 1.0, background = false},
    {name = "defect5",       defect = 5.0, indent = 1, quality = 1.0, background = false},
    {name = "indent-off",    defect = 1.0, indent = 0, quality = 1.0, background = false},
    {name = "quality-half",  defect = 1.0, indent = 1, quality = 0.5, background = false},
    {name = "quality-high",  defect = 1.0, indent = 1, quality = 1.5, background = false},
    {name = "background-on", defect = 1.0, indent = 1, quality = 1.0, background = true},
}

for _, config in ipairs(configs) do
    local kc = KOPTContext.new()
    kc:setTrim(0)
    kc:setWrap(1)
    kc:setWhiteThreshold(255)
    kc:setIndent(config.indent)
    kc:setColumns(1)
    kc:setDeviceDim(1264, 1606)
    kc:setDeviceDPI(160)
    kc:setStraighten(0)
    kc:setJustification(-1)
    kc:setWritingDirection(0)
    kc:setMargin(0.0)
    kc:setQuality(config.quality)
    kc:setContrast(1.0)
    kc:setDefectSize(config.defect)
    kc:setLineSpacing(1.0)
    kc:setWordSpacing(1.0)
    local document = mupdf.openDocument(pdf)
    local page = document:openPage(1)
    local page_w, page_h = page:getSize(DrawContext.new())
    kc:setBBox(0, 0, page_w, page_h)
    -- reflowPage: zoom = 1.5 * zoom * quality * device width / bbox width.
    kc:setZoom(1.5 * user_zoom * config.quality * 1264 / page_w)
    page:getPagePix(kc, 0, config.background)
    page:close()
    KOPTContext.k2pdfopt.k2pdfopt_reflow_bmp(kc)
    local bb = kc:dstToBlitBuffer()
    local dark, isolated, gray = ink_stats(bb)
    local path = string.format("%s/reflow-%s.png", out_dir, config.name)
    bb:writePNG(path)
    print(string.format(
        '{"check":"reflow","config":"%s","width":%d,"height":%d,"dark_pixels":%d,"isolated_dark_pixels":%d,"gray_sum":%d}',
        config.name, bb:getWidth(), bb:getHeight(), dark, isolated, gray))
    bb:free()
    kc:free()
end
