# Config reference

A config is a TOML file, or a Lua script that returns the same structure as a table. It sets the label, the items to print, and options. peelbit checks the whole config before drawing anything, and rejects unknown keys and fields that do not apply, so a mistake shows up as an error that names where it is.

This page covers every config field. The [command line](cli.md) page covers flags, output files, JSON output and warnings. [Printing](printing.md) and [pixel icons and fonts](pixel-art.md) have their own pages.

```toml
label = "niimbot-d110-40x12"
items = [
  { qr = "https://example.com/manual", text = "Manual", position = "right" },
  { text = "HDMI 1" },
]
copies = 1

[grid]
columns = 2
```

Lengths are in millimeters and end in `_mm`. peelbit turns them into printer dots: 1 mm is 8 dots at 203 dpi. Paths are relative to the config file.

| Key | Type | Default | What it sets |
| --- | --- | --- | --- |
| `label` | string or table | required | Label size and printer resolution |
| `items` | list of blocks | required | What goes in the cells, in order |
| `copies` | integer | `1` | How many times the item list repeats |
| `mirror` | bool | `false` | Flip the finished label left to right, so it reads correctly through glass |
| `[grid]` | table | | How the label is split into cells |
| `[icons]` | table | | Where icons come from and their size |
| `[text]` | table | | Font, size and caption placement |
| `[style]` | table | | Defaults for borders, lines, padding and gaps |
| `[output]` | table | | What gets written |

For a clear label on the inside of a window, use the transparent roll preset and set `mirror = true` at the top level, before any table headers. peelbit flips the page after placing and rotating the items. The preview, item PNGs and direct print all use the mirrored artwork.

## label

A preset name, or a table:

| Field | Type | Default | |
| --- | --- | --- | --- |
| `preset` | string | | Preset to start from. The other fields override it. |
| `dpi` | number | from preset | Printer resolution |
| `width_mm` | number | from preset | Label width |
| `height_mm` | number | from preset | Label height |
| `margin_mm` | number | from preset, else `0` | Blank border on every side |
| `print_width_mm` | number | from preset | Print head width. peelbit warns when the side across the head, inside the margins, is wider than it. `--print` lays labels across it. |
| `paper` | string | from preset, else `gaps` | Kind of roll: `gaps`, `transparent`, `black`, `black-mark-gap`, `continuous` or `heat-shrink-tube`. `--print` tells the printer, which uses it to find where each label starts. The D110 takes `gaps` and `transparent`. |
| `feed` | string | from preset | How the printer's head meets the label. `left`: the head spans the label's short side, and wide labels turn a quarter to print, as on the D110. `top`: the head spans the label's width, and labels print as drawn, as on the B1. Without it, the side across the head is the short side until `--print` asks the printer. `--print` refuses a label whose `feed` is not the printer's. |

`peelbit --list` shows the presets. They are defined in [presets.toml](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/assets/presets.toml):

| Preset | Size | dpi |
| --- | --- | --- |
| `niimbot-d110-22x12` | 22 x 12 mm, 176 x 96 dots | 203 |
| `niimbot-d110-28x14` | 28 x 14 mm, 224 x 112 dots, rounded corners | 203 |
| `niimbot-d110-30x12` | 30 x 12 mm, 240 x 96 dots | 203 |
| `niimbot-d110-30x14` | 30 x 14 mm, 240 x 112 dots | 203 |
| `niimbot-d110-30x14-transparent` | 30 x 14 mm, 240 x 112 dots, `paper = "transparent"` | 203 |
| `niimbot-d110-30x15` | 30 x 15 mm, 240 x 120 dots | 203 |
| `niimbot-d110-40x12` | 40 x 12 mm, 320 x 96 dots | 203 |
| `niimbot-d110-40x14` | 40 x 14 mm, 320 x 112 dots | 203 |
| `niimbot-d110-40x14-transparent` | 40 x 14 mm, 320 x 112 dots, `paper = "transparent"` | 203 |
| `niimbot-d110-50x14` | 50 x 14 mm, 400 x 112 dots | 203 |
| `niimbot-d110-50x15` | 50 x 15 mm, 400 x 120 dots | 203 |
| `niimbot-b1-40x30` | 40 x 30 mm, 320 x 240 dots, centered on the B1's 48 mm head | 203 |
| `niimbot-b1-40x30-transparent` | 40 x 30 mm, 320 x 240 dots, `paper = "transparent"` | 203 |
| `niimbot-b1-50x30` | 50 x 30 mm, 400 x 240 dots, for the B1's 48 mm head | 203 |

For a portrait label, swap the preset's sides, as in `label = { preset = "niimbot-d110-30x14", width_mm = 14, height_mm = 30 }` or `label = { preset = "niimbot-b1-50x30", width_mm = 30, height_mm = 50 }`. The files come out portrait, and `--print` turns the label so it fits the roll, on either kind of printer.

A 14 or 15 mm label is wider than the D110's 12 mm head, which prints its middle 12 mm. The 14 mm presets set `margin_mm = 1` and the 15 mm presets `margin_mm = 1.5`, so nothing is drawn along each long edge where the head cannot reach, and cut guides stop there too. The 1 mm margin also clears rounded corners up to about 3 mm radius. With a smaller margin, the label is drawn where the head cannot print: peelbit warns, and `--print` refuses a label with ink there.

The B1's head is 48 mm and spans the label's width, its long side. The 50 mm B1 preset keeps `margin_mm = 1` along each short edge for the same reason, and cut guides stop there too. 40 mm labels print centered on the head.

## items

Every item fills one cell of the grid. The items are placed in order, left to right and top to bottom, across as many labels as they need. Repeated items are drawn once and written once to `items/`.

An item is a block. A block is either an icon name, as in `"mic_off"`, or a table with one content field:

| Content | Draws |
| --- | --- |
| `icon = "name"` | An icon. See [Icons](#icons). |
| `image = "file.png"` | A PNG image in black and white. See [Images](#images). |
| `text = "..."` | Text. `\n` starts a new line. Lines are centered. |
| `qr = "..."` | A QR code |
| `datamatrix = "..."` | A Data Matrix code, square or rectangular |
| `barcode = "..."` | A barcode |
| `table = [["a", "b"], ["c", "d"]]` | A table of text cells |
| `row = [blocks]` | Blocks side by side |
| `column = [blocks]` | Blocks stacked |
| `line = true` | A straight line, vertical in a row and horizontal anywhere else |

`text` can also go with `icon`, `image`, `qr`, `datamatrix` or `barcode`, as a caption below or right of it. A block with any other two content fields is an error.

### Block fields

| Field | Type | Default | Applies to | |
| --- | --- | --- | --- | --- |
| `size_mm` | number | see right | icon, image, qr, datamatrix, barcode, text | Icon box (`icons.size_mm`), longest side of an image or 2D code (fills), barcode height (fills). For a text-only block, the text size. |
| `text_size_mm` | number | `text.size_mm` | text, captions, table | Height of a capital letter |
| `position` | `below`, `right` | `text.position` | icon, image or code with text | Where the caption goes |
| `dither` | bool | `false` | image | Spread grey levels as dot patterns instead of cutting at half |
| `symbology` | string | `code128` | barcode | See [Barcodes](#barcodes) |
| `ecc` | `low`, `medium`, `quartile`, `high` | `medium` | qr | Error correction |
| `quiet` | integer | `2` for qr, `1` for datamatrix, `10` for barcode | qr, datamatrix, barcode | Blank modules kept on each side |
| `lines` | `all`, `inner`, `outer`, `rows`, `none` | `all` | table | Which table lines are drawn |
| `align` | `start`, `center`, `end` | `center`, `start` for tables | row, column, table | Across a row (top, middle, bottom), across a column (left, center, right), or text in table cells |
| `gap_mm` | number | `style.gap_mm` | row, column | Space between the blocks inside |
| `border` | bool | `false` | any | Draw a frame around the block |
| `invert` | bool | `false` | any | Reverse video: a black box with the content cut out |
| `grow` | bool | `false` | blocks in a row or column | Take a share of the space the other blocks leave |
| `line_mm` | number | `style.line_mm` | border, table, line | Line thickness |
| `radius_mm` | number | `style.radius_mm` | border, invert | Corner radius |
| `padding_mm` | number | `style.padding_mm` for border, invert and table, else `0` | any | Space inside a border, inverted box or table cell, or around a plain block |
| `rotate` | `0`, `90`, `180`, `270` | `grid.rotate` for items, `0` for nested blocks | any but line | Turn the block clockwise, by degrees. `270` reads bottom to top. |

### Layout

The item gets its whole cell, and the result is centered in it. A block that ends up larger than the cell prints clipped, with a warning.

- Icons, text and tables keep their own size.
- An image is as large as fits, keeping its shape. `size_mm` fixes its longest side.
- A QR code is square and as large as fits, with a whole number of dots per module. `size_mm` fixes its side.
- A Data Matrix code is as large as fits, with a whole number of dots per module. peelbit tries every standard size, square and rectangular, and keeps the one with the most dots per module, so a short, wide space gets a rectangle.
- A barcode is as wide as fits, with a whole number of dots per module, and as tall as the space. `size_mm` fixes its height.
- A caption takes its room first, and the image or code fits in what is left.
- A block with `border` or `invert` fills the whole cell when it is the item. Inside a row, it spans the row's height and keeps its own width. Inside a column, it spans the column's width and keeps its own height.
- That span is the whole space when the row or column is the item, or sits inside a border or inverted box. When it is nested in another row or column, the span is its largest block, so the codes beside it keep their room.
- In a row or column, fixed blocks are drawn first. Images, codes, blocks with `grow`, and rows or columns that hold any of them split the space left over equally. Images and 2D codes with `size_mm` stay fixed. A `grow` block keeps its whole share, with its content centered.
- A `line` spans the other blocks of its row or column.
- A block with `rotate = 90` or `270` is laid out in its space with the width and height swapped, then turned with its border and padding. `align` and caption `position` apply before the turn. It follows the rules above in that frame: a turned barcode runs along the height, and a turned block with a border spans a row's height and wraps its content across.
- In a table, each column is as wide as its widest cell. Upright text in a row shares a baseline, with room for descenders. For a turned cell, use `{ text = "IN", rotate = 270 }` in place of a string. The row and column make room for the turned text, which is centered vertically and follows the table's horizontal `align`. Short rows get empty cells.

### Examples

A Wi-Fi label, from [examples/wifi.toml](https://github.com/claudiosanches/peelbit/blob/main/examples/wifi.toml):

```toml
[[items]]
row = [
  { qr = "WIFI:T:WPA;S:HomeNet;P:correct-horse;;" },
  { table = [["SSID", "HomeNet"], ["Pass", "correct-horse"]], lines = "rows" },
]
```

An asset tag with a reverse-video header, as in [examples/assets.lua](https://github.com/claudiosanches/peelbit/blob/main/examples/assets.lua):

```toml
[[items]]
border = true
radius_mm = 1
column = [
  { text = "LAPTOP", invert = true },
  { barcode = "PB-0001", text = "PB-0001" },
]
```

A sideways tab beside a barcode:

```toml
label = "niimbot-d110-40x12"

[[items]]
row = [
  { text = "PSU", rotate = 270, invert = true },
  { barcode = "PSU-0042", text = "PSU-0042" },
]

[text]
size_mm = 0.9
```

Two framed halves of equal width:

```toml
[[items]]
row = [
  { text = "IN", border = true, grow = true },
  { text = "OUT", border = true, grow = true },
]
```

TOML inline tables must fit on one line. Use `[[items]]` sections, as above, for blocks with many fields, or a Lua config for deep nesting.

## QR codes

The data is any text, encoded as UTF-8. Phone cameras act on some formats:

| Data | Effect |
| --- | --- |
| `https://...` | Opens the link |
| `WIFI:T:WPA;S:<network>;P:<password>;;` | Joins the network. Escape `\ ; , : "` in the name or password with `\`. |
| `mailto:...`, `tel:...` | Starts an email or call |

Longer data needs more modules. With the default `ecc = "medium"` and `quiet = 2`, in a 12 mm label's 88 dot tall cell:

| Data | Modules with quiet zone | Dots per module |
| --- | --- | --- |
| up to 26 bytes | 25 to 29 | 3 |
| up to 84 bytes | 33 to 41 | 2 |
| longer | 45 or more | 1, which may not scan |

peelbit warns when a code gets 1 dot per module. Shorten the data, lower `ecc`, or give the code more room.

## Data Matrix

The data is any text. A Data Matrix code packs more into a short label than a QR code, and its rectangular sizes suit 12 mm tape: `PB-0001` fits an 8 x 18 module symbol. Phone cameras read it in most scanner apps, though the built-in camera apps of some phones only read QR codes.

## Barcodes

| `symbology` | Data |
| --- | --- |
| `code128` | Printable ASCII. Runs of digits are packed two per symbol. The best default. |
| `code39` | A to Z, 0 to 9, space and `- . $ / + %` |
| `code93` | Like Code 39, denser |
| `ean13` | 12 digits, or 13 with the check digit |
| `ean8` | 7 digits, or 8 with the check digit |
| `upca` | 11 digits, or 12 with the check digit |
| `itf` | Digits. An odd count gets a check digit. |
| `codabar` | Digits and `- $ : / . +`, between start and stop letters A to D, as in `A12345B` |

A barcode needs about 10 blank modules on each side, which `quiet` keeps. A Code 128 symbol is 11 modules, plus 35 for start, check and stop, so `PB-0001` is about 100 modules plus 20 of quiet zone. At 2 dots per module that is 242 dots: it fits a 40 mm label and gets 1 dot per module on a 30 mm one. Put the text under it with `text`, since the barcode does not draw its own digits.

## Images

`image` takes a PNG file. Transparent areas are blank, and colors print by their brightness. The image is cropped to its ink, scaled to fit, and turned into black and white: by cutting at half brightness, which suits logos and line art, or with `dither = true`, which spreads grey levels as dot patterns and suits photos. Convert other formats to PNG first.

## grid

| Field | Type | Default | |
| --- | --- | --- | --- |
| `columns` | integer | `1` | Cells per row |
| `rows` | integer | `1` | Cells per column |
| `gap_mm` | number | `0.5` | Space between cells |
| `guides` | `none`, `ticks`, `lines` | `ticks` | Cut marks: short ticks in the margin, or dotted lines through the gaps. They stop where the print head does not reach, so on a 14 mm D110 label the ticks along the long edges are left out, and on a 50 mm B1 label the ticks along the short edges: use `lines`. |
| `invert` | bool | `false` | Reverse video for every cell |
| `rotate` | `0`, `90`, `180`, `270` | `0` | Turn each item clockwise in its cell. An item with its own `rotate` uses that value, including `0` to stay upright. |

Grid rotation leaves the label size, cell order and cut marks in place. The run prints the cell size, which is the size of each piece once cut.

## icons

| Field | Type | Default | |
| --- | --- | --- | --- |
| `source` | string | `pixel` | Default icon set |
| `size_mm` | number | `3.5` | Longest side of the icon box |
| `weight` | number or string | `700` for Material, `fill` for Phosphor | Material: 100 to 700 in steps of 100. Phosphor: `thin`, `light`, `regular`, `bold`, `fill`, `duotone`. |
| `filled` | bool | `true` | Material only: the filled variant |
| `trim` | `set`, `each`, `none` | `set` | Crop SVG padding shared by all icons, each icon's own, or none |
| `pixel_file` | path | | Extra pixel icons, added to or replacing the built-in ones. See [Pixel icons and fonts](pixel-art.md). |

Sources:

- `pixel`: built-in pixel art in [pixel-icons.toml](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/assets/pixel-icons.toml), drawn as text grids where `#` prints. Every pixel becomes the same whole number of dots, so icons stay sharp. `peelbit --list` names them. The names match Material Symbols, so switching `source` keeps the items working.
- `material-rounded`, `material-sharp`, `material-outlined`: [Material Symbols](https://fonts.google.com/icons), by the name shown there, such as `home` or `volume_up`.
- `phosphor`: [Phosphor Icons](https://phosphoricons.com), such as `house`.

One icon can use another set with a prefix, as in `material-rounded:home`. `weight` and `filled` apply to the default set only, so a prefixed icon gets its set's defaults. A name ending in `.svg` is a file. A name that is not in the set is an error that suggests close names, as in `bulb: not in material-rounded-700-fill, try lightbulb, ...`.

The first icon from a Material weight or from Phosphor downloads that set's npm package from the npm registry, 1.5 to 2.5 MB, and checks it against the SHA-512 pinned in peelbit, so a changed or corrupted package is an error. The package is kept in `~/.cache/peelbit`, `%LOCALAPPDATA%\peelbit` on Windows, or `$XDG_CACHE_HOME/peelbit` when that is set, so every icon in that set works offline from then on. Folders there from peelbit versions before this, such as `material-rounded-700`, are no longer used and can be deleted.

All pixel icons drawn at one size share a whole number of dots per pixel, set by the largest of them, so they line up. SVG icons scale to fill the icon box.

## text

| Field | Type | Default | |
| --- | --- | --- | --- |
| `font` | string | `pixel` | `pixel`, a `.toml` pixel font, a `.ttf`, `.otf` or `.ttc` file, or an installed font name such as `DejaVu Sans` |
| `size_mm` | number | `2` | Height of a capital letter |
| `shrink` | bool | `false` | Try smaller text sizes when an item overflows its cell or a border |
| `position` | `below`, `right` | `below` | Where captions go |
| `spacing_mm` | number | `0.5` | Space between a caption and its icon, QR code or barcode |

With `[text] shrink = true`, peelbit starts at the requested sizes and reduces text, captions and table lettering together within each overflowing item. Padding and explicitly sized graphics keep their sizes. Pixel text stays at whole dots per pixel. If the item still cannot fit, peelbit reports the original warning or render error.

The pixel font is 5 x 7 with 2 rows of descenders, in [pixel-font.toml](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/assets/pixel-font.toml). It prints a whole number of dots per pixel and rounds the size down to fit. At 203 dpi:

| `size_mm` | Dots per pixel | Capital height |
| --- | --- | --- |
| `0.9` | 1 | 0.88 mm |
| `1.8` | 2 | 1.75 mm |
| `2.7` | 3 | 2.63 mm |
| `3.5` | 4 | 3.5 mm |

It has A to Z, a to z, 0 to 9 and common punctuation, and builds accented letters from a base letter and a mark: grave, acute, circumflex, tilde, diaeresis, ring, caron and cedilla. A character it cannot draw is an error. To add characters or draw your own font, see [Pixel icons and fonts](pixel-art.md#fonts).

An outline font is a `.ttf`, `.otf` or `.ttc` file relative to the config, or the family name of an installed font. `size_mm` is still the capital height, measured from the font's own `H`. Outline fonts look smoother but can break up at small sizes. Set `output.threshold = false` if thin strokes disappear.

## style

| Field | Type | Default | |
| --- | --- | --- | --- |
| `line_mm` | number | `0.25` | Thickness of borders, table lines and lines |
| `radius_mm` | number | `0` | Corner radius of borders and inverted blocks |
| `padding_mm` | number | `0.5` | Space inside borders, inverted blocks and table cells |
| `gap_mm` | number | `1` | Space between the blocks of a row or column |

## output

| Field | Type | Default | |
| --- | --- | --- | --- |
| `dir` | path | `out` | Output folder, relative to the current directory. `--out` overrides it. |
| `threshold` | bool | `true` | Pure black or transparent dots, with no grey for the printer to dither |
| `preview_scale` | integer | `8` | Zoom of `preview.png` |

What gets written, and how files are named, is in [Output files](cli.md#output-files).

## Lua

A `.lua` config is a script that returns the config as a table. Fields and values are the same as in TOML: `{ qr = "..." }` for an inline table, `{ "a", "b" }` for a list. Use it when the items follow a pattern:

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

Lua 5.4 is built in, with the `string`, `table`, `math`, `utf8` and `coroutine` libraries. A script cannot run commands, open files or load other code: `os`, `io`, `require`, `dofile`, `loadfile` and `load` are not there. It may use 64 MB of memory and run for 10 seconds. `print` writes to stderr. The script must return a table. Values must have the right type: `barcode = 123` is an error, `barcode = "123"` is not. Errors name the field with its path, as in `items[2].row[0].barcode`, counting from 0. Paths in the config, such as `image` or `pixel_file`, are relative to the script.

### Data files

A script cannot open files, so rows from a spreadsheet come in with `--data`. A CSV or TSV file with a header row becomes the global `data`: a list of rows, each a table from column name to the cell's text. A JSON file becomes `data` as it is, with `null` as `nil`. Without `--data`, `data` is `nil`.

```
name,id
LAPTOP,PB-0001
MONITOR,PB-0002
```

```lua
local items = {}
for _, row in ipairs(data) do
  items[#items + 1] = { column = { { text = row.name }, { barcode = row.id } } }
end

return { label = "niimbot-d110-40x12", items = items }
```

```
peelbit tags.lua --data tags.csv
```

Cells are text, so a number column needs `tonumber(row.count)` for arithmetic. [examples/assets.lua](https://github.com/claudiosanches/peelbit/blob/main/examples/assets.lua) uses `data or { ... }` to fall back to its own list.

## Errors

peelbit stops at the first error and names the block, as in `items[0].column[1]`, counting from 0:

```
error: in label.toml: items[0]: ecc does not apply to a text block
error: in label.lua: items[2].row[0].barcode: invalid type: integer `123`, expected a string
error: items[1]: barcode "123" is not valid ean13 (Barcode data length is invalid), which takes 12 digits, or 13 with the check digit
```

Problems that do not stop the run, such as an item larger than its cell, are warnings. [Errors and warnings](cli.md#errors-and-warnings) lists them.
