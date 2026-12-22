---
name: labels
description: Design and print labels and stickers with peelbit on a Niimbot label printer such as the D110. Use when asked for a label, sticker, tag, cable tag, asset tag, keyboard key label, QR code, Data Matrix or barcode label, or to print one.
---

# Labels with peelbit

peelbit draws labels from a TOML or Lua config into 1-bit PNGs at the printer's exact resolution, and prints them. This page has everything needed to write a config. `peelbit --help` lists the options.

`peelbit --schema` prints the JSON Schema for a label config. Use `peelbit --watch` to refresh the preview as inputs change.

## Steps

1. Pick the preset for the loaded roll from [Presets](#presets). If the user has not said which roll is loaded, ask. `peelbit --printer-info` shows the roll's kind and the labels left, not its size.
2. Make a folder under `~/labels` named after the job, and write the config there: `peelbit.toml`, or `peelbit.lua` when the items follow a pattern or come from a spreadsheet.
3. From that folder, run `peelbit peelbit.toml --json -o out`.
4. If `ok` is false, `error` names the field, as in `items[2].row[0].barcode`, counting from 0. Fix it and run again.
5. If an item has `fits: false` or `warnings` is not empty, change the config and run again. [Warnings](#warnings) says what each needs.
6. Look at `out/preview.png`, then show it and the config to the user.
7. Print only when the user asks. See [Printing](#printing).

## Sizes

Lengths are in millimeters and end in `_mm`. At 203 dpi, 1 mm is 8 dots. Every size rounds to whole dots, so small things come out in steps: the pixel font at 0.9, 1.8, 2.7 and 3.5 mm gets 1 to 4 dots per pixel, and sizes in between round down.

## Presets

| Preset | Label | Notes |
| --- | --- | --- |
| `niimbot-d110-22x12` | 22 x 12 mm, 176 x 96 dots | |
| `niimbot-d110-30x12` | 30 x 12 mm, 240 x 96 dots | |
| `niimbot-d110-40x12` | 40 x 12 mm, 320 x 96 dots | Room for a barcode |
| `niimbot-d110-30x14` | 30 x 14 mm, 240 x 112 dots | 1 mm margin |
| `niimbot-d110-30x14-transparent` | 30 x 14 mm, clear labels | 1 mm margin, `paper = "transparent"` |
| `niimbot-d110-40x14` | 40 x 14 mm, 320 x 112 dots | 1 mm margin |
| `niimbot-d110-40x14-transparent` | 40 x 14 mm, clear labels | 1 mm margin, `paper = "transparent"` |
| `niimbot-d110-50x14` | 50 x 14 mm, 400 x 112 dots | 1 mm margin |
| `niimbot-d110-28x14` | 28 x 14 mm, rounded corners | 1 mm margin |
| `niimbot-d110-30x15` | 30 x 15 mm, 240 x 120 dots | 1.5 mm margin |
| `niimbot-d110-50x15` | 50 x 15 mm, 400 x 120 dots | 1.5 mm margin |
| `niimbot-b1-40x30` | 40 x 30 mm, 320 x 240 dots, B1 | Centered on the head |
| `niimbot-b1-40x30-transparent` | 40 x 30 mm, clear labels, B1 | `paper = "transparent"` |
| `niimbot-b1-50x30` | 50 x 30 mm, 400 x 240 dots, B1 | 1 mm margin |

All are 203 dpi. The D110 presets have a 12 mm print head: on a 14 or 15 mm label it prints the middle 12 mm, so the margin along each long edge stays blank. The B1 presets have a 48 mm head across the label's width: the 50 mm label keeps a 1 mm margin, and the 40 mm label prints centered. On 14, 15 and 50 mm labels, use `guides = "lines"` for cut marks, since `ticks` sit in the margin the head cannot reach and get left out. `peelbit --list --json` gives the presets and the built-in pixel icon names.

## Config

```toml
label = "niimbot-d110-40x12"
items = [
  { qr = "https://example.com/manual", text = "Manual", position = "right" },
  { text = "HDMI 1" },
]

[grid]
columns = 2
```

| Key | Default | |
| --- | --- | --- |
| `label` | user config or required | A preset name, or a `[label]` table. Optional if `~/.config/peelbit/config.toml` sets a default `label`. |
| `items` | required | Blocks, one per grid cell, in order |
| `copies` | `1` | How many times the item list repeats |
| `mirror` | `false` | Flip the whole label left to right for a clear label applied inside glass |
| `[grid]`, `[icons]`, `[text]`, `[style]`, `[output]` | | Options, below |

Unknown keys and fields that do not apply are errors. TOML inline tables must fit on one line: use `[[items]]` sections for blocks with many fields. Paths are relative to the config.

### label table

`preset` to start from, then any of `width_mm`, `height_mm`, `dpi`, `margin_mm` (blank border, default 0), `print_width_mm` (head width), `feed` (`left`: the head spans the short side, as on the D110; `top`: it spans the width, as on the B1; set by the presets) and `paper`: `gaps` (default), `transparent`, `black`, `black-mark-gap`, `continuous` or `heat-shrink-tube`. The D110 takes `gaps` and `transparent`. For a portrait label, swap the preset's sides: `label = { preset = "niimbot-d110-30x14", width_mm = 14, height_mm = 30 }`. `--print` turns it to fit the roll, on the D110 and the B1.

### Blocks

A block is an icon name such as `"mic_off"`, or a table with one content field:

| Content | Draws |
| --- | --- |
| `icon = "name"` | An icon. See [Icons](#icons). |
| `image = "file.png"` | A PNG in black and white |
| `text = "..."` | Text. `\n` starts a new line. Lines are centered. |
| `qr = "..."` | A QR code |
| `datamatrix = "..."` | A Data Matrix code, square or rectangular |
| `barcode = "..."` | A barcode, Code 128 unless `symbology` says otherwise |
| `table = [["a", "b"], ["c", "d"]]` | A table of text cells |
| `row = [blocks]` | Blocks side by side |
| `column = [blocks]` | Blocks stacked |
| `line = true` | A line: vertical in a row, horizontal elsewhere |

`text` also goes with `icon`, `image`, `qr`, `datamatrix` or `barcode` as a caption. Any other pair of content fields is an error.

| Field | Default | For | |
| --- | --- | --- | --- |
| `size_mm` | see right | icon, image, codes, text | Icon box (`icons.size_mm`), longest side of an image or 2D code, barcode height, or the text size of a text-only block. Images and codes fill the space without it. |
| `text_size_mm` | `text.size_mm` | text, captions, table | Capital letter height |
| `position` | `text.position` | captioned blocks | `below` or `right` |
| `dither` | `false` | image | Grey levels as dot patterns, for photos |
| `symbology` | `code128` | barcode | See [Codes](#codes) |
| `ecc` | `medium` | qr | `low`, `medium`, `quartile`, `high` |
| `quiet` | `2` qr, `1` datamatrix, `10` barcode | codes | Blank modules on each side |
| `lines` | `all` | table | `all`, `inner`, `outer`, `rows`, `none` |
| `align` | `center`, `start` for tables | row, column, table | `start`, `center`, `end` |
| `gap_mm` | `style.gap_mm` | row, column | Space between blocks |
| `border` | `false` | any | A frame around the block |
| `invert` | `false` | any | Reverse video: a black box with the content cut out |
| `grow` | `false` | in a row or column | Take a share of the space left |
| `line_mm` | `style.line_mm` | border, table, line | Line thickness |
| `radius_mm` | `style.radius_mm` | border, invert | Corner radius |
| `padding_mm` | `style.padding_mm` with border, invert or table, else `0` | any | Space inside |
| `rotate` | `grid.rotate` for items, `0` for nested blocks | any but line | Clockwise turn: `0`, `90`, `180` or `270`. `270` reads bottom to top. |

### Layout

- Each item gets its whole cell and is centered in it. An item larger than its cell prints clipped, with a warning.
- Icons, text and tables keep their size. Images and codes grow to fill what is left, with a whole number of dots per module, unless `size_mm` fixes them. A caption takes its room first.
- In a row or column, fixed blocks go first. Images, codes, `grow` blocks, and rows or columns holding them split the rest equally.
- A `border` or `invert` block that is the item fills the cell. In a row it spans the row's height, in a column the column's width.
- Table columns are as wide as their widest cell. Use `{ text = "IN", rotate = 270 }` in place of a string to turn the text inside one cell.
- A block with `rotate = 90` or `270` is laid out with its space's sides swapped, then turned (`align` and caption `position` apply before the turn). A turned barcode runs along the height. A turned `invert` block in a row makes a sideways tab the row's height.

### grid

| Field | Default | |
| --- | --- | --- |
| `columns`, `rows` | `1` | Cells across and down. Each cell is a piece to cut out. |
| `gap_mm` | `0.5` | Space between cells |
| `guides` | `ticks` | Cut marks: `none`, `ticks` in the margin, or dotted `lines` through the gaps |
| `invert` | `false` | Reverse video for every cell |
| `rotate` | `0` | Default clockwise turn for each item: `0`, `90`, `180` or `270`. An item can override it with its own `rotate`. |

### icons

| Field | Default | |
| --- | --- | --- |
| `source` | `pixel` | Default set: `pixel`, `material-rounded`, `material-sharp`, `material-outlined` or `phosphor` |
| `size_mm` | `3.5` | Longest side of the icon box |
| `weight` | `700` Material, `fill` Phosphor | Material 100 to 700 in steps of 100. Phosphor `thin`, `light`, `regular`, `bold`, `fill`, `duotone`. |
| `filled` | `true` | Material's filled variant |
| `trim` | `set` | Crop SVG padding shared by all icons (`set`), per icon (`each`), or `none` |
| `pixel_file` | | A TOML file of extra pixel icons |

### text

| Field | Default | |
| --- | --- | --- |
| `font` | `pixel` | `pixel`, a `.ttf`, `.otf` or `.ttc` file, or an installed font name such as `DejaVu Sans` |
| `size_mm` | `2` | Capital letter height |
| `shrink` | `false` | Try smaller text, captions and table lettering when an item overflows |
| `position` | `below` | Where captions go: `below` or `right` |
| `spacing_mm` | `0.5` | Space between a caption and what it labels |

The pixel font is 5 x 7 pixels: A to Z, a to z, 0 to 9, common punctuation, and accented letters such as é, ç, ã and ü. It stays sharp at any size. Outline fonts look smoother but can break up at small sizes. Set `output.threshold = false` if thin strokes vanish.

### style and output

`[style]` sets defaults: `line_mm` (0.25), `radius_mm` (0), `padding_mm` (0.5), `gap_mm` (1). `[output]` has `dir` (`out`, overridden by `-o`), `threshold` (true: pure black dots) and `preview_scale` (8).

## Icons

- `pixel`: built-in pixel art that stays sharp. `peelbit --list` names them; the names match Material Symbols.
- `material-rounded`, `material-sharp`, `material-outlined`: [Material Symbols](https://fonts.google.com/icons) by name, such as `home`, `volume_up`, `lightbulb`, `wifi`.
- `phosphor`: [Phosphor Icons](https://phosphoricons.com) by name, such as `house`.

A prefix picks another set for one icon, as in `material-rounded:home`. A name ending in `.svg` is a file. An unknown name is an error that suggests close names. The first icon from a set downloads that set once, so the first run needs the network.

```toml
label = "niimbot-d110-30x14-transparent"
items = [
  { icon = "lightbulb", text = "Ceiling" },
  { icon = "mode_fan", text = "Fan" },
]

[grid]
columns = 2
guides = "lines"

[icons]
source = "material-rounded"
size_mm = 5

[text]
size_mm = 1.8
```

## Codes

QR data is any text. Phones act on `https://...` links, `WIFI:T:WPA;S:<network>;P:<password>;;` (escape `\ ; , : "` with `\`), `mailto:` and `tel:`. On a 12 mm label, up to 26 bytes get 3 dots per module, up to 84 get 2, and longer data gets 1, which may not scan. Data Matrix packs more into short labels, and its rectangular sizes suit 12 mm tape.

| `symbology` | Data |
| --- | --- |
| `code128` | Printable ASCII. The best default. |
| `code39` | A to Z, 0 to 9, space and `- . $ / + %` |
| `code93` | Like Code 39, denser |
| `ean13`, `ean8`, `upca` | 12, 7 or 11 digits, or one more with the check digit |
| `itf` | Digits |
| `codabar` | Digits and `- $ : / . +` between letters A to D, as in `A12345B` |

A barcode does not print its digits: add `text`. Code 128 of `PB-0001` needs about 120 modules with its quiet zones, so it gets 2 dots per module on a 40 mm label and 1 on a 30 mm one.

```toml
label = "niimbot-d110-40x12"

[[items]]
row = [
  { qr = "WIFI:T:WPA;S:HomeNet;P:correct-horse;;" },
  { table = [["SSID", "HomeNet"], ["Pass", "correct-horse"]], lines = "rows" },
]
```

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

```toml
label = "niimbot-d110-40x12"

[[items]]
border = true
radius_mm = 1
column = [
  { text = "LAPTOP", invert = true },
  { barcode = "PB-0001", text = "PB-0001" },
]

[text]
size_mm = 0.9
```

## Lua

A `.lua` config returns the same structure as a table. It is Lua 5.4 with `string`, `table`, `math`, `utf8` and `coroutine`. It cannot run commands, open files or load code, and has 64 MB and 10 seconds. `print` goes to stderr. Types must match: `barcode = "123"`, not `123`.

Rows from a spreadsheet come in with `--data FILE`: a CSV or TSV file with a header row becomes the global `data`, a list of rows from column name to the cell's text. A JSON file becomes `data` as it is. Without `--data`, `data` is nil.

```lua
local rows = data or { { name = "PORT 1" }, { name = "PORT 2" } }
local items = {}
for _, row in ipairs(rows) do
  items[#items + 1] = { text = row.name }
end

return {
  label = "niimbot-d110-40x12",
  items = items,
  grid = { columns = 2 },
}
```

Run it as `peelbit peelbit.lua --data ports.csv --json -o out`.

## Output

A run writes `label-1.png`, `label-2.png` and so on, one pixel per dot, `items/NAME.png` with each item on its own, and `preview.png`, enlarged. With `--json` it prints one object:

```json
{
  "ok": true,
  "label": { "width_mm": 40.0, "height_mm": 12.0, "width_dots": 320, "height_dots": 96, "dpi": 203.0, "paper": "gaps" },
  "cell": { "width_mm": 19.27, "height_mm": 5.26, "columns": 2, "rows": 2 },
  "icon_dots": 2,
  "text_dots": 2,
  "labels": ["/home/me/labels/hdmi/out/label-1.png"],
  "items": [{ "file": "/home/me/labels/hdmi/out/items/hdmi-1.png", "width_mm": 7.26, "height_mm": 1.75, "width_dots": 58, "height_dots": 14, "fits": true }],
  "preview": "/home/me/labels/hdmi/out/preview.png",
  "warnings": [],
  "printed": 0
}
```

An error prints `{"ok": false, "error": "..."}` and exits with status 1. A run is ready to print when `ok` is true, every item `fits`, and `warnings` is empty.

## Warnings

| Warning | Fix |
| --- | --- |
| `the label is wider than the N mm print head inside its margins` | Raise `margin_mm`, or check the preset |
| `some items are larger than the W x H mm cell` | Make those items smaller, or use fewer cells |
| `some content is larger than the space inside its border` | Smaller content, or thinner padding |
| `a QR code got 1 dot per module and may not scan` | Shorten the data, lower `ecc`, or give it more room. Same for Data Matrix and barcodes. |
| `the roll's tag counted N labels left for a job of M` | The roll may run out partway. If it does, the error names the `--labels` that print the rest |
| `unknown printer model N, printed as on a D110` | Ask the user to check the labels |

## Printing

Print only when the user asks.

1. Run `peelbit --printers --json` to check if the user already configured named printers or a default in `~/.config/peelbit/config.toml`. If none is configured and `PEELBIT_PRINTER` is not set, run `peelbit --scan` (Linux), which lists Niimbot printers in range as model, address, name and transport (`classic` or `ble`). Ask the user to turn the printer on and close its phone app if none shows up. On macOS and Windows the printer must be paired in the system settings, and its serial port, such as `/dev/cu.D110-XXXX` or `COM4`, is the address. You can register a discovered printer with `peelbit --save-printer NAME --printer ADDRESS [--density N] [--default]`.
2. Run `peelbit --printer-info --json` (or pass `--printer NAME_OR_ADDRESS`). It uses no label and reports the model, battery, and the loaded roll's `paper` and labels `left`. If the roll's `paper` differs from the preset's, use the preset for that roll.
3. Run `peelbit peelbit.toml --print --json --printer ADDRESS`. `printed` counts the labels sent. `--density` sets darkness within the model's range: 1 to 3 on a D110 (2 by default), 1 to 5 on a D110-M or B1 (3 by default).
4. Print one label first with `--labels 1`, and ask the user how it came out before printing the rest with `--labels 2-`. `--labels` takes labels counting from 1, as in `label-1.png`: `3`, `1,4-9`, or `6-` for 6 to the last.

To print an existing PNG, use `peelbit --print-png artwork.png --label PRESET`. Repeat `--print-png` for each file. The image is fitted to the chosen label, and `--labels` selects by input order.

| Error | Meaning |
| --- | --- |
| `no printer given` | Pass `--printer`, or ask the user for the address |
| `Host is down` | Printer off, out of range, or connected to a phone |
| `Connection refused` | Wrong address, or it needs pairing: `bluetoothctl pair ADDRESS` |
| `the loaded roll is X and the label sets paper Y` | Use the preset for the loaded roll |
| `the ... takes density 1 to 3` | Lower `--density` |
| `the label is W x H dots and the print head prints the middle N ...` | Ink where the head cannot reach: raise `margin_mm` |
| `the printer reported error 0x..` | Lid open or no labels: ask the user to check the printer |
| `stopped after N of M labels, finish with --labels ...` | N labels came out. Once the user fixes the printer, run the same command with that `--labels` |
