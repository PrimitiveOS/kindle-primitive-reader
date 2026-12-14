-- Compare Reader's authored shared-spine fixture against the pinned KOReader
-- runtime with its DocFragment page-break tweak disabled and enabled.
-- Run from runtime/koreader with a fresh KO_HOME profile:
--   ./luajit "$reader/scripts/koreader-spine-flow-check.lua" \
--     "$reader/tests/fixtures/spine-flow-avoid.epub" \
--     "$scratch/cache" "$reader/tests/fixtures/fonts/NotoSans-Regular.ttf" "$scratch/output"
require("setupkoenv")
G_defaults = require("luadefaults"):open()
G_reader_settings = require("luasettings"):wrap({})
require("document/canvascontext"):init(require("device"))

local Settings = require("luasettings")
local StyleTweak = require("apps/reader/modules/readerstyletweak")
local Typeset = require("apps/reader/modules/readertypeset")
local Cre = require("libs/libkoreader-cre")
local BB = require("ffi/blitbuffer")
local book, cache, font, output = assert(arg[1]), assert(arg[2]), assert(arg[3]), assert(arg[4])
local width, height = 1264, 1606
Cre.initCache(cache, 0, true, 1)
Cre.registerFont(font)

local config = Settings:wrap({})
local controller = StyleTweak:new{ ui = {
    menu = { registerToMainMenu = function() end },
    doc_settings = config,
    handleEvent = function(_, event)
        assert(event.handler == "onApplyStyleSheet")
    end,
} }
controller:onReadSettings(config)
local menu = {}
controller:addToMainMenu(menu)
local tweak_id = "docfragment_page-break-before_avoid " -- KOReader's upstream ID includes this trailing space.
local function row(items, id)
    for _, item in ipairs(items) do
        if item.tweak_id == id then return item end
        if type(item.sub_item_table) == "table" then
            local found = row(item.sub_item_table, id)
            if found then return found end
        end
    end
end
local tweak = assert(row(menu.style_tweaks.sub_item_table, tweak_id), "pinned KOReader tweak must be present")
assert(not tweak.checked_func(), "the document-level tweak should start disabled")

local function render(name)
    local view = Cre.newDocView(width, height, 1)
    local typeset = setmetatable({ ui = {
        document = { setBlockRenderingFlags = function(_, flags)
            view:setIntProperty("crengine.render.block.rendering.flags", flags)
        end },
        handleEvent = function(_, event)
            assert(event.handler == "onUpdatePos")
        end,
    }}, { __index = Typeset })
    typeset:setBlockRenderingMode(2)
    view:setStyleSheet("./data/epub.css", assert(controller:getCssText()))
    view:setVisiblePageCount(1, false)
    view:setHeaderInfo(0)
    view:setPageMargins(54, 54, 54, 54)
    view:setIntProperty("crengine.render.dpi", 96)
    view:setFontFace("Noto Sans")
    view:setFontSize(28)
    view:setDefaultInterlineSpace(135)
    assert(view:loadDocument(book, false), "KOReader must load the shared EPUB fixture")
    view:renderDocument()
    local title = assert((view:findAllText("At dusk the door opened", false, false, 16, true, 0, 255) or {})[1])
    local title_page = view:getPageFromXPointer(title.start)
    local first = assert((view:findAllText("First item", false, false, 16, true, 0, 255) or {})[1])
    local first_page = view:getPageFromXPointer(first.start)
    local opening = assert((view:findAllText("Short opening item.", false, false, 16, true, 0, 255) or {})[1])
    local opening_page = view:getPageFromXPointer(opening.start)
    assert(view:getTextFromXPointers(opening.start, opening["end"]) == "Short opening item.")
    local count = view:getPages()
    assert(count >= title_page and title_page >= 1)
    local title_y = 0
    view:gotoPage(title_page)
    local title_box = assert(view:getWordBoxesFromPositions(title.start, title["end"], true)[1])
    title_y = title_box.y0
    view:gotoPage(opening_page)
    local opening_box = assert(view:getWordBoxesFromPositions(opening.start, opening["end"], true)[1])
    local opening_y = opening_box.y0
    local frame = BB.new(width, height, BB.TYPE_BB8)
    view:gotoPage(1)
    view:drawCurrentPage(frame, false, false, false, false)
    frame:writePNG(output .. "/" .. name .. "-page-01.png", false)
    if count >= 2 then
        view:gotoPage(2)
        view:drawCurrentPage(frame, false, false, false, false)
        frame:writePNG(output .. "/" .. name .. "-page-02.png", false)
    end
    local first_later_paragraph
    for index = 0, 35 do
        local phrase = string.format("Continuation paragraph %d keeps", index)
        local hit = assert((view:findAllText(phrase, false, false, 16, true, 0, 255) or {})[1], phrase)
        if view:getPageFromXPointer(hit.start) > title_page then
            first_later_paragraph = index
            break
        end
    end
    frame:free()
    view:close()
    return title_page, title_y, count, first_page, opening_page, opening_y, first_later_paragraph
end

local default_page, default_y, default_count, default_first_page, default_opening_page, default_opening_y = render("docfragment-break-default")
assert(not tweak.checked_func())
tweak.callback()
assert(tweak.checked_func(), "the DocFragment avoid-break tweak must be enabled")
local avoid_page, avoid_y, avoid_count, avoid_first_page, avoid_opening_page, avoid_opening_y, first_later_paragraph = render("docfragment-break-avoided")
assert(avoid_page <= default_page, "removing the chapter break cannot move the next title later")
assert(default_page == 2 and avoid_page == 1,
    "the fixture should place the next chapter on page two by default and in the prior page's free tail when enabled")
assert(default_opening_page == 1 and avoid_opening_page == 1,
    "the first spine item's body remains visible in both layouts")
assert(first_later_paragraph == 23,
    "the next page in the pinned layout should continue with the first paragraph below page one")
print(string.format(
    "docfragment_page-break-before_avoid: default first-item page=%d/opening page=%d y=%d/title page=%d y=%d/pages=%d; enabled first-item page=%d/opening page=%d y=%d/title page=%d y=%d/pages=%d/next-paragraph=%d",
    default_first_page, default_opening_page, default_opening_y, default_page, default_y, default_count,
    avoid_first_page, avoid_opening_page, avoid_opening_y, avoid_page, avoid_y, avoid_count, first_later_paragraph))
