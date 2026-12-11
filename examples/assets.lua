-- Asset tags: a reverse-video name over a Code 128 barcode with its number,
-- one tag per 40 x 12 mm label so the barcode gets 2 dots per module.
-- Run: peelbit examples/assets.lua
-- Or take the tags from a spreadsheet with name and id columns:
--   peelbit examples/assets.lua --data examples/assets.csv

local assets = data or {
  { name = "LAPTOP", id = "PB-0001" },
  { name = "MONITOR", id = "PB-0002" },
  { name = "DOCK", id = "PB-0003" },
}

local items = {}
for _, asset in ipairs(assets) do
  items[#items + 1] = {
    border = true,
    radius_mm = 1,
    padding_mm = 0.25,
    column = {
      { text = asset.name, invert = true, padding_mm = 0.25 },
      { barcode = asset.id, text = asset.id },
    },
    gap_mm = 0.25,
  }
end

return {
  label = "niimbot-d110-40x12",
  items = items,
  grid = { columns = 1, rows = 1 },
  -- The smallest pixel font size: 1 dot per pixel, 0.88 mm capitals.
  text = { size_mm = 0.9 },
}
