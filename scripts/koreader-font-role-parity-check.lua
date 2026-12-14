-- Render the font-role parity EPUB with stock KOReader's CREngine.
-- The QA controller supplies a fresh disposable cache and output directory.
require("setupkoenv")
G_defaults = require("luadefaults"):open()
G_reader_settings = require("luasettings"):wrap({})
local Device = require("device")
require("document/canvascontext"):init(Device)
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")

local source, cache, output, primary_file, fallback_file, mono_file, collection_file =
    assert(arg[1]), assert(arg[2]), assert(arg[3]), assert(arg[4]), assert(arg[5]), assert(arg[6]), assert(arg[7])

Cre.initCache(cache, 0, true, 1)
for _, path in ipairs({ primary_file, fallback_file, mono_file, collection_file }) do
    Cre.registerFont(path)
end

local function face_for(filename, wanted_index)
    for _, name in ipairs(Cre.getFontFaces()) do
        local path, index = Cre.getFontFaceFilenameAndFaceIndex(name)
        if path and path:match(filename .. "$")
            and (index or 0) == wanted_index then
            return name
        end
    end
    error("KOReader did not register " .. filename .. " face " .. wanted_index)
end

local primary_face = face_for("HarborPairTest%-Regular%.ttf", 0)
local fallback_face = face_for("NotoSansArabic%-Regular%.ttf", 0)
local monospace_face = face_for("DroidSansMono%.ttf", 0)
local ttc_faces = {
    face_for("Comparison%.ttc", 0),
    face_for("Comparison%.ttc", 1),
}

local width, height = 1264, 1680
local function render(name, serif_face, fallback_adjust, monospace_scale)
    local view = Cre.newDocView(width, height, 1)
    view:setStyleSheet("./data/epub.css", "")
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(54, 54, 54, 54)
    view:setFontFace(serif_face)
    view:setFontSize(42)
    view:setDefaultInterlineSpace(135)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setIntProperty("crengine.font.fallback.sizes.adjusted", fallback_adjust and 1 or 0)
    view:setIntProperty("font.monospace.size.scale.percent", monospace_scale)
    view:setStringProperty("crengine.font.fallback.faces", fallback_face)
    view:setStringProperty("crengine.font.family.faces", table.concat({
        "", serif_face, "", "", "", monospace_face, "", "", "",
    }, "|"))
    assert(view:loadDocument(source, false), "KOReader could not load the shared EPUB")
    view:renderDocument()
    assert(view:getPages() > 0, "KOReader produced no reading pages")
    view:gotoPage(1)
    local frame = BB.new(width, height, BB.TYPE_BB8)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(output .. "/" .. name)
    print(string.format("KOReader capture=%s pages=%d primary=%s fallback_adjust=%s monospace=%d",
        name, view:getPages(), serif_face, tostring(fallback_adjust), monospace_scale))
    frame:free()
    view:close()
end

for _, setting in ipairs({
    { "fallback-adjusted-mono-83.png", primary_face, true, 83 },
    { "fallback-unadjusted-mono-83.png", primary_face, false, 83 },
    { "fallback-adjusted-mono-100.png", primary_face, true, 100 },
    { "selected-ttc-face-0.png", ttc_faces[1], true, 83 },
    { "selected-ttc-face-1.png", ttc_faces[2], true, 83 },
}) do
    render(setting[1], setting[2], setting[3], setting[4])
end

Device:exit()
