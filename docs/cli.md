# Command line

```
peelbit [OPTIONS] [CONFIG]
```

`CONFIG` is a TOML file, or a Lua script ending in `.lua`. Without it, peelbit reads `peelbit.toml`, then `peelbit.lua`, from the current folder.

| Option | |
| --- | --- |
| `-o`, `--out DIR` | Output folder. Overrides `output.dir` from the config. |
| `--data FILE` | Data for a Lua config: a CSV or TSV file with a header row, or a JSON file. The script reads it as the global `data`. See [Data files](config.md#data-files). |
| `--list` | Show the label presets and built-in pixel icons, then exit |
| `--json` | Print the summary, warnings and errors as JSON on stdout |
| `--schema` | Print the label config's JSON Schema for editors and AI tools. |
| `--watch` | Render initially and again when an input file changes. Stop with Ctrl+C. |
| `--print` | Send the labels to the printer after writing them. See [Printing](printing.md). |
| `--print-png FILE` | Print a PNG directly. Repeat the option for multiple files. See [Print an existing PNG](printing.md#print-an-existing-png). |
| `--label PRESET` | Label size, resolution and paper preset for `--print-png`. If omitted, use the default label from the user config. |
| `--labels LIST` | With `--print` or `--print-png`, print only these labels, in this order. Labels count from 1: `3`, `1,4-9`, or `6-` for 6 to the last. |
| `--printer DEVICE` | The printer: a configured name from `config.toml`, a Bluetooth address such as `AA:BB:CC:DD:EE:FF` (classic or BLE on Linux, optionally prefixed with `bt:` or `ble:`), or a serial port such as `/dev/ttyACM0` or `COM4`. Defaults to `$PEELBIT_PRINTER`, then `config.toml`. |
| `--density N` | Print darkness, 1 to 5. Overrides per-printer and global `density` in `config.toml`, else defaults to the printer's own: 2 on a D110 (1 to 3), 3 on a D110-M or B1 (1 to 5). |
| `--printer-info` | Show the printer's model, battery, firmware and loaded roll, then exit. Uses no label. |
| `--printers` | Show configured printers, defaults and the user config file path (`~/.config/peelbit/config.toml`), then exit. |
| `--save-printer NAME` | Save or update a named printer in the user config file (with `--printer DEVICE`, optional `--density N` and `--default`), then exit. |
| `--default` | With `--save-printer`, make that printer the default. |
| `--remove-printer NAME` | Remove a named printer from the user config file, then exit. |
| `--scan` | Look for Niimbot printers nearby over Bluetooth (classic and BLE) and show their addresses, then exit. Linux only. |
| `--completions SHELL` | Print a completion script for `bash`, `zsh`, `fish`, `elvish` or `powershell`, then exit |
| `--man` | Print the man page, then exit |
| `--skill` | Print the skill for AI assistants, then exit. See [AI assistants](ai.md#a-skill). |
| `-h`, `--help` | Show the options |
| `-V`, `--version` | Show the version |

```
peelbit examples/keyboard.toml         # render a config into out/
peelbit label.toml -o ~/labels/hdmi    # render into another folder
peelbit --list                         # presets and pixel icon names
peelbit label.toml --json              # machine-readable result
peelbit tags.lua --data tags.csv       # one label per spreadsheet row
peelbit label.toml --print             # render, then print
```

## Editor completion

Save the schema beside your TOML file with `peelbit --schema > peelbit.schema.json`. In a Taplo-based editor, add `#:schema ./peelbit.schema.json` at the top of your TOML file. The same schema describes the structure of the table a Lua config returns. Run peelbit to check preset names, which fields go together, and whether the content fits. [Taplo schema directives](https://taplo.tamasfe.dev/configuration/directives.html)

## Watch for changes

Run `peelbit label.toml --watch` while editing a design. It watches the config, the user config, any `--data` file, and PNGs, SVGs, font files and pixel icon files referenced by the config. When a save has an error, it reports the problem and keeps watching for the next edit. `--watch` is for rendering previews. Use a separate `--print` command when the design is ready.

With `--watch --json`, stdout carries one JSON object per render attempt, on its own line. A failed attempt carries the same `ok: false` and `error` fields as a one-shot failure.

## Output files

The output folder is `out` in the current directory unless `output.dir` or `--out` says otherwise. A run writes:

| File | |
| --- | --- |
| `label-1.png`, `label-2.png`, ... | One whole label each, one pixel per printer dot, black on transparent, with the printer's dpi recorded in the file. These are the files to print. |
| `items/NAME.png` | Each distinct item on its own, cropped to its size, to place by hand in the printer's app |
| `preview.png` | Every label enlarged `output.preview_scale` times on white, each with a grey outline, stacked top to bottom |

Items fill the grid's cells left to right and top to bottom, then continue on the next label. The item list repeats `copies` times. An item that appears more than once is drawn once and written once to `items/`.

Item file names come from the item's content, joined with `-`: the icon name without its set prefix, the image file name, `qr`, the barcode or Data Matrix data, the text, and a table's first cell, in that order, for every block in the item. Text and data are lowercased, accents are dropped, and other characters become `-`. Names are cut to about 48 characters. `{ icon = "volume_up", text = "Speakers" }` gives `volume_up-speakers.png`. Two items with the same name get `-2`, `-3` and so on.

Each run first deletes `label-*.png`, `preview.png` and `items/*.png` from the folder, so labels from a longer earlier run do not linger. Other files are left alone.

## Summary

Without `--json`, peelbit prints what it made:

```
label  40.0 x 12.0 mm = 320 x 96 dots at 203 dpi
cell   19.27 x 5.26 mm, 2 x 2 per label
item   14.26 mm max side
icons  2 dots per pixel
text   2 dots per pixel
wrote  1 label(s) and 4 item(s) to /home/me/labels/out, preview at /home/me/labels/out/preview.png
```

| Line | |
| --- | --- |
| `label` | Label size in millimeters and printer dots |
| `cell` | The space each item gets, which is also the size of each piece once cut, and the grid |
| `item` | The longest side of the largest item |
| `icons` | Dots per pixel of the pixel icons, when there are any |
| `text` | Dots per pixel of the pixel font, when text uses it |
| `wrote` | What was written, and where |
| `print` | How many labels went to the printer, with `--print` |

Warnings go to stderr, before the summary, each starting with `warning:`.

## JSON

`--json` prints one JSON object on stdout and nothing on stderr, for scripts and AI assistants:

```json
{
  "ok": true,
  "label": { "width_mm": 40.0, "height_mm": 12.0, "width_dots": 320, "height_dots": 96, "dpi": 203.0, "paper": "gaps" },
  "cell": { "width_mm": 19.27, "height_mm": 5.26, "columns": 2, "rows": 2 },
  "icon_dots": 2,
  "text_dots": 2,
  "labels": ["/home/me/labels/out/label-1.png"],
  "items": [
    { "file": "/home/me/labels/out/items/hdmi-1.png", "width_mm": 7.26, "height_mm": 1.75, "width_dots": 58, "height_dots": 14, "fits": true }
  ],
  "preview": "/home/me/labels/out/preview.png",
  "warnings": [],
  "printed": 0
}
```

| Field | |
| --- | --- |
| `ok` | `true`. Errors print `{"ok": false, "error": "..."}` instead. |
| `label` | Label size in millimeters and dots, the printer's dpi, and the kind of roll |
| `cell` | Cell size in millimeters, and the grid's columns and rows |
| `icon_dots` | Dots per pixel of the pixel icons, or `null` |
| `text_dots` | Dots per pixel of the pixel font, or `null` |
| `labels` | Label files, in order |
| `items` | Each distinct item: its file, size, and `fits`, false when it is larger than its cell |
| `preview` | The preview file |
| `warnings` | Warning messages, the same as the text output's |
| `printed` | Labels sent to the printer: 0 without `--print` |

Paths are absolute. A run is good to print when `ok` is true, every item `fits`, and `warnings` is empty.

`peelbit --list --json` prints the presets and pixel icon names:

```json
{
  "presets": {
    "niimbot-d110-30x12": { "width_mm": 30.0, "height_mm": 12.0, "dpi": 203.0, "margin_mm": 0.5, "print_width_mm": 12.0, "paper": "gaps", "feed": "left" }
  },
  "pixel_icons": ["fast_forward", "fast_rewind", "mic", "mic_off", "..."]
}
```

`peelbit --printer-info --json` prints `ok`, `model` (the number), `model_name` (`null` for a model peelbit does not know), `battery_percent`, `firmware`, `hardware`, `serial` and `roll`, with `null` for anything the printer did not report. `roll` comes from the roll's RFID tag: `paper` (`null` for a kind peelbit does not know), `type` (the printer's code for it), `total`, `used` and `left` labels, `barcode` and `serial`.

`peelbit --printers --json` prints `ok`, `config` (the user config path), `exists`, `default_printer`, `density`, `label` and `printers` (each with `device`, `density` and `default`). `--save-printer` and `--remove-printer` also accept `--json`.

`peelbit --scan --json` prints `ok`, `printers`, each with `address`, `name`, `model` and `transport`, and `others`, the number of other Bluetooth devices that answered.

## Exit status

| Status | |
| --- | --- |
| `0` | Done. Warnings do not change the status. |
| `1` | An error: an invalid config, a missing file, a failed download, or a printer problem |
| `2` | An unknown option or a bad option value |

## Errors and warnings

An error in the config stops the run before anything is written. A printer error comes after the files are written. The message names the config file and the block, as in `items[0].column[1]`, counting from 0. [Errors](config.md#errors) has examples.

A warning does not stop the run. The labels are written, but may not come out as meant:

| Warning | What to do |
| --- | --- |
| `the label is wider than the N mm print head inside its margins` | Part of the label inside its margins is out of the head's reach. Raise `margin_mm`, as the 14 mm presets do, or check the label size. |
| `some items are larger than the W x H mm cell` | Those items print clipped. Make them smaller, or use fewer cells. `fits` in the JSON output says which. |
| `some content is larger than the space inside its border` | A border or inverted box is too small for what it holds. Make the content smaller or the padding thinner. |
| `a QR code got 1 dot per module and may not scan: give it more room` | Shorten the data, lower `ecc`, or give the code more space. The same applies to Data Matrix codes and barcodes. |
| `the roll's tag counted N labels left for a job of M` | With `--print`. The roll may run out partway. If it does, the error names the `--labels` that print the rest. |
| `unknown printer model N, printed as on a D110` | With `--print`. Check the labels, and report the model number. |
