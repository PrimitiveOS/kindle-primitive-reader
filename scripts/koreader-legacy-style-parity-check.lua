-- Capture pinned CRE output for the seven retired compatibility styles.
-- Run from the pinned runtime/koreader directory with source, cache root,
-- regular font, bold font, runtime data directory, cr3.css path, and capture
-- directory arguments.
require("setupkoenv")
G_defaults = require("luadefaults"):open()
G_reader_settings = require("luasettings"):wrap({})
local Device = require("device")
require("document/canvascontext"):init(Device)
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
local source, cache_root, regular, bold, data, cr3, captures =
    assert(arg[1]), assert(arg[2]), assert(arg[3]), assert(arg[4]), assert(arg[5]), assert(arg[6]), assert(arg[7])

Cre.registerFont(regular)
Cre.registerFont(bold)

local styles = {
    { "chm", data .. "/chm.css" },
    { "cr3", cr3 },
    { "doc", data .. "/doc.css" },
    { "dict", data .. "/dict.css" },
    { "htm", data .. "/htm.css" },
    { "rtf", data .. "/rtf.css" },
    { "txt", data .. "/txt.css" },
}

for _, style in ipairs(styles) do
    local name, stylesheet = style[1], style[2]
    Cre.initCache(cache_root .. "/" .. name, 0, true, 1)
    local view = Cre.newDocView(1264, 1680, 1)
    view:setStyleSheet(stylesheet, "")
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(54, 54, 54, 54)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(42)
    assert(view:loadDocument(source, false))
    view:setIntProperty("crengine.file.txt.preformatted", 0)
    view:renderDocument()

    local frame = BB.new(1264, 1680, BB.TYPE_BB8)
    view:gotoPage(1)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(captures .. "/koreader-legacy-style-" .. name .. ".png", false)
    if view:getPages() > 1 then
        view:gotoPage(2)
        view:drawCurrentPage(frame, false, false, false, false)
        frame:writePNG(captures .. "/koreader-legacy-style-" .. name .. "-page-2.png", false)
    end
    print(string.format("Legacy %s pages=%d", name, view:getPages()))
    frame:free()
    view:close()
end

Device:exit()
