-- Storage bin labels: a Data Matrix code with the bin's id beside its name
-- and shelf. A scanner app reads the id; the text is for people.
-- Run: peelbit examples/bins.lua

local bins = {
  { id = "BIN-A01", name = "RESISTORS", shelf = "A1" },
  { id = "BIN-A02", name = "CAPACITORS", shelf = "A2" },
  { id = "BIN-B01", name = "SCREWS M3", shelf = "B1" },
}

local items = {}
for _, bin in ipairs(bins) do
  items[#items + 1] = {
    row = {
      { datamatrix = bin.id },
      {
        column = {
          { text = bin.name, invert = true },
          { table = { { "Bin", bin.id }, { "Shelf", bin.shelf } }, lines = "none" },
        },
        gap_mm = 0.5,
        align = "start",
      },
    },
  }
end

return {
  label = "niimbot-d110-40x12",
  items = items,
  text = { size_mm = 0.9 },
}
