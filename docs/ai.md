# AI assistants

peelbit is built so an AI assistant can make labels on its own: it writes a config, runs peelbit, and checks the result from JSON, without anyone reading pixels. The config schema is strict, so a wrong field is an error that names it, and the JSON output says whether every item fits.

## The loop

1. Read the [config reference](config.md). It is the whole schema, with the layout rules and sizes in millimeters and dots.
2. Write the config to a file. TOML suits most labels. Lua suits items that follow a pattern, such as numbered tags.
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

A skill is a set of instructions an assistant loads when a task calls for it. For Claude Code, save this as `~/.claude/skills/labels/SKILL.md`, and replace `/path/to/peelbit` with where this repository is:

```markdown
---
name: labels
description: Design and print labels and stickers with peelbit on the Niimbot label printer. Use when asked for a label, sticker, tag, cable tag, asset tag, QR code or barcode label.
---

1. Read /path/to/peelbit/docs/config.md before writing a config.
2. Write the config to a new folder under ~/labels, named after the job. Use the
   niimbot-d110-40x12 or niimbot-d110-30x12 preset unless asked otherwise.
3. Run `peelbit CONFIG --json -o FOLDER/out` from that folder.
4. Fix and rerun until `ok` is true, every item `fits`, and `warnings` is empty.
5. Look at the preview image, then show it to the user with the config.
6. Print with `peelbit CONFIG --print` only when the user asks to print.
```

Set `PEELBIT_PRINTER` in your shell profile so the skill needs no address. Change the presets and folders to suit your printer and habits. The assistant follows these steps the same way each time, and the error messages and JSON fields tell it what to change.
