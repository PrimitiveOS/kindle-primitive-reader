-- Check how the pinned KOReader build exposes faces from a TrueType collection.
-- Run from build/parity-review/koreader-macos-reference/runtime/koreader:
--   ./luajit "$reader/scripts/koreader-ttc-face-index-check.lua" \
--     "$scratch/cache" "$reader/build/.../SourceHanSerif-Regular.ttc"
require("setupkoenv")
local cache, font_file = assert(arg[1]), assert(arg[2])
local Cre = require("libs/libkoreader-cre")

Cre.initCache(cache, 0, true, 1)
Cre.registerFont(font_file)

local faces = {}
for _, name in ipairs(Cre.getFontFaces()) do
    local filename, index = Cre.getFontFaceFilenameAndFaceIndex(name)
    if filename and filename:match("SourceHanSerif%-Regular%.ttc$") then
        faces[index] = name
    end
end

assert(faces[0] and faces[1] and faces[2] and faces[3], "KOReader must expose all four TTC faces")
assert(faces[0] ~= faces[1] and faces[1] ~= faces[2] and faces[2] ~= faces[3],
    "KOReader must retain each face's identity")
for index = 0, 3 do
    print("TTC face", index, faces[index])
end
print("KOReader TTC face enumeration: four face indices and names remain distinct")
