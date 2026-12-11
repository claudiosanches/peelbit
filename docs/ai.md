# AI assistants

peelbit is built so an AI assistant can make labels on its own: it writes a config, runs peelbit, and checks the result from JSON, without anyone reading pixels. The config schema is strict, so a wrong field is an error that names it, and the JSON output says whether every item fits.

## The loop

1. Read the [config reference](config.md). It is the whole schema, with the layout rules and sizes in millimeters and dots.
2. Write the config to a file. TOML suits most labels. Lua suits items that follow a pattern, such as numbered tags. A Lua config cannot run commands or open files, so a script an assistant wrote can only describe labels. Rows from a spreadsheet go in with `--data`.
3. Run `peelbit label.toml --json -o out/NAME`.
4. If `ok` is false, read `error`. It names the field, as in `items[2].row[0].barcode`. Fix it and run again.
5. If an item has `fits: false`, or `warnings` is not empty, change the config and run again. [Errors and warnings](cli.md#errors-and-warnings) says what each warning needs.
6. If the assistant can see images, look at `preview`.
7. Print only when asked, with `--print`. Run `--printer-info` first, which uses no label.

Things that help:

- `peelbit --list --json` gives the presets and pixel icon names.
- Sizes are in millimeters. At 203 dpi, 1 mm is 8 dots. The pixel font's capitals are 7 pixels tall, so 0.9, 1.8, 2.7 and 3.5 mm give 1 to 4 dots per pixel, and sizes in between round down.
- A QR code or barcode with 1 dot per module may not scan. The warning says so. Give the code more room, shorten its data, or use a larger label.
- `text` with `\n` makes several lines. In TOML, write it inside `"..."`.

## A skill

A skill is a set of instructions an assistant loads when a task calls for it. For Claude Code, install peelbit with `make install`, save this as `~/.claude/skills/labels/SKILL.md`, and replace `/path/to/peelbit` with where this repository is:

```markdown
---
name: labels
description: Design and print labels and stickers with peelbit on the Niimbot D110 label printer. Use when asked for a label, sticker, tag, cable tag, asset tag, keyboard key label, QR code, Data Matrix or barcode label, or to print one.
---

peelbit renders labels from a TOML or Lua config into 1-bit PNGs at the printer's resolution, and can print them. Its docs are in /path/to/peelbit/docs.

1. Read docs/config.md before writing a config. It is the whole schema. Run
   `peelbit --list --json` for the presets and pixel icon names.
2. Write the config to a new folder under ~/labels, named after the job. Use TOML,
   or Lua when items follow a pattern. Use the preset for the roll that is
   loaded, from `peelbit --list`, and ask the user if it is not clear.
3. From that folder, run `peelbit CONFIG --json -o out`.
4. If `ok` is false, `error` names the field: fix it and run again. If an item has
   `fits: false` or `warnings` is not empty, change the config and run again.
   docs/cli.md lists each warning and what it needs.
5. Look at `out/preview.png`, then show it and the config to the user.
6. Print only when the user asks. Run `peelbit --printer-info` first, then
   `peelbit CONFIG --print`. If either says no printer was given, ask the user for
   the printer's Bluetooth address and pass it with `--printer`.
```

Set `PEELBIT_PRINTER` in your shell profile so the skill needs no address. Change the presets and folders to suit your printer and habits. The assistant follows these steps the same way each time, and the error messages and JSON fields tell it what to change.
