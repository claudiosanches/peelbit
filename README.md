# peelbit

Print-ready label PNGs for thermal label printers. peelbit lays out icons and text on a label and writes them at the printer's exact resolution, one pixel per printer dot, so nothing gets rescaled or dithered on the way to the printer.

It started as media key stickers for an 8BitDo C64 keyboard, printed on a Niimbot D110.

![Media key stickers on a 30 x 12 mm label](demo/keyboard.png)

The keyboard example, enlarged: mic mute, previous, play/pause, next, mute, volume down and volume up for F6 to F12, twice per label.

![Cable tags on a 40 x 12 mm label](demo/cables.png)

The cable tags example: text in the built-in pixel font, and an icon with text.

## Install

Needs Rust 1.89 or newer.

```
make install
```

This puts `peelbit` in `~/.local/bin`. Set `PREFIX` to install elsewhere, or use `cargo install --path .` for `~/.cargo/bin`. `make help` lists the other tasks: tests, lint, rendering the examples and regenerating the demo images.

## Usage

```
peelbit examples/keyboard.toml   # render a TOML config
peelbit examples/ports.lua       # render a Lua config
peelbit                          # render peelbit.toml or peelbit.lua in the current directory
peelbit --list                   # show the label presets and pixel icons
```

Output goes to `out/` in the current directory, or the folder given with `--out`:

- `label-1.png`, `label-2.png`, ...: one full label each, black on transparent, tagged with the printer's dpi
- `items/*.png`: each item on its own, to arrange by hand in the printer's app
- `preview.png`: the labels enlarged on white, for checking on screen

In the printer's app, import a label PNG and set it to the label's exact size so it prints without rescaling.

## Configuration

Start from [examples/keyboard.toml](examples/keyboard.toml) or [examples/cables.toml](examples/cables.toml). Every setting has a comment. Unknown keys are rejected, so typos show up as errors.

- `label`: a preset name, or a table with `dpi`, `width_mm`, `height_mm` and `margin_mm`. A table can start from a preset with `preset = "..."` and override some fields.
- `items` and `copies`: what goes in the cells and how many times the list repeats. An item is an icon name, or a table with `icon`, `text` or both.
- `[grid]`: `columns`, `rows`, `gap_mm`, `guides` (cut marks) and `invert` (reverse video)
- `[icons]`: `source`, `size_mm`, and for SVG sets `weight`, `filled` and `trim`
- `[text]`: `font`, `size_mm` (capital letter height), and `position` and `spacing_mm` for items with an icon
- `[output]`: `dir`, `threshold` and `preview_scale`

The run prints the size of each cut piece.

### Lua

A `.lua` config is a script that returns a table with the same fields as a TOML config. Use it when the items follow a pattern, such as numbered tags. See [examples/ports.lua](examples/ports.lua):

```lua
local items = {}
for port = 1, 8 do
  items[#items + 1] = { text = "PORT " .. port }
end

return {
  label = "niimbot-d110-40x12",
  items = items,
  grid = { columns = 4, rows = 2 },
}
```

Lua 5.4 is built into peelbit, so nothing else needs to be installed.

## Presets

Built-in presets are in [assets/presets.toml](assets/presets.toml). They cover the Niimbot D110 (203 dpi, 12 mm print head) with 30 x 12 and 40 x 12 mm labels. For another printer or size, write the values in your config's `[label]` table.

## Icons

`source` picks the default set. A single item can use another set with a prefix, as in `"material-rounded:home"`, and a name ending in `.svg` is a file next to the config.

- `pixel`: built-in pixel art, drawn as text grids in [assets/pixel-icons.toml](assets/pixel-icons.toml) where `#` prints. Every pixel becomes the same whole number of printer dots, so the icons stay sharp. Add or replace icons with `pixel_file`.
- `material-rounded`, `material-sharp`, `material-outlined`: [Material Symbols](https://fonts.google.com/icons)
- `phosphor`: [Phosphor Icons](https://phosphoricons.com)

The pixel icon names match Material Symbols, so switching `source` keeps the same `items` list working.

Material and Phosphor icons are downloaded from jsDelivr on first use and cached in `~/.cache/peelbit`.

## Text

`font` picks how text is drawn:

- `pixel`: the built-in pixel font in [assets/pixel-font.toml](assets/pixel-font.toml), in the same `#` grid format as the icons. Like the icons, it prints on whole dots.
- A path to a `.toml` file: your own pixel font in that format.
- A path to a `.ttf`, `.otf` or `.ttc` file, or the name of an installed font such as `DejaVu Sans`. Outline fonts look smoother but can break up at small sizes. Set `output.threshold = false` if thin strokes disappear.

`"\n"` in a text starts a new line. Lines are centered.

The pixel font builds accented letters from the base letter and a mark: grave, acute, circumflex, tilde, diaeresis, ring, caron and cedilla. That covers `Ação`, `Música`, `Ñ`, `Ü` and most Latin languages. A pixel font can still draw a letter itself, and its own glyph wins. Accents above a capital rise above the cap height, so a line with one sits a little lower.

## Licenses

The code, the pixel icons and the pixel font are MIT licensed, see [LICENSE](LICENSE).

Material Symbols (Apache 2.0) and Phosphor Icons (MIT) are downloaded when used and are not part of this repository.
