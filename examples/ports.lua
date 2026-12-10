-- Numbered tags for a network switch, generated with a loop.
-- Run: peelbit examples/ports.lua
--
-- A Lua config returns a table with the same fields as a TOML config, so
-- see examples/keyboard.toml and examples/cables.toml for what each one does.

local items = {}
for port = 1, 8 do
  items[#items + 1] = { text = "PORT " .. port }
end

return {
  label = "niimbot-d110-40x12",
  items = items,
  grid = { columns = 4, rows = 2, guides = "lines" },
  text = { font = "pixel", size_mm = 2 },
}
