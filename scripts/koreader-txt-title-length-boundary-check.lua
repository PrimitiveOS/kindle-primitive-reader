-- Compare CRE's generic opening title at its normalized 48-character boundary.
-- Run from the pinned runtime/koreader directory with source, cache, font, and
-- screenshot directory arguments.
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
Cre.registerFont((font:gsub("Regular.ttf", "Bold.ttf")))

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

local first_title_page = page_of("A practical guide to reading old maps, Volume")
local continuation_page = page_of("II")
local body_page = page_of("A body paragraph wide enough")
local frame = BB.new(1264, 1680, BB.TYPE_BB8)
view:gotoPage(first_title_page)
view:drawCurrentPage(frame, false, false, false, false)
frame:writePNG(captures .. "/koreader-txt-wrapped-title-length-boundary.png", false)
view:gotoPage(continuation_page)
view:drawCurrentPage(frame, false, false, false, false)
frame:writePNG(captures .. "/koreader-txt-wrapped-title-length-boundary-continuation.png", false)
print(string.format(
    "TXT title length boundary first_title_page=%d continuation_page=%d body_page=%d pages=%d",
    first_title_page, continuation_page, body_page, view:getPages()))
frame:free()
view:close()
Device:exit()
