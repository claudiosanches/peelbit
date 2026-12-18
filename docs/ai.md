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
- `peelbit --schema` prints a JSON Schema for the config fields and block shapes.
- Sizes are in millimeters. At 203 dpi, 1 mm is 8 dots. The pixel font's capitals are 7 pixels tall, so 0.9, 1.8, 2.7 and 3.5 mm give 1 to 4 dots per pixel, and sizes in between round down.
- A QR code or barcode with 1 dot per module may not scan. The warning says so. Give the code more room, shorten its data, or use a larger label.
- `text` with `\n` makes several lines. In TOML, write it inside `"..."`.

## A skill

A skill is a set of instructions an assistant loads when a task calls for it. peelbit carries one, in [skill.md](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit/assets/skill.md): the steps above, the whole config schema in short, the JSON output, every warning and what it needs, and how to print, in one file. The assistant needs no copy of this repository and nothing from the internet to use it, and a test renders every config in it, so it stays true to the binary.

For Claude Code, from this repository:

```
make install-skill
```

This writes it to `~/.claude/skills/labels/SKILL.md`. Set `SKILL_DIR` to put it elsewhere. Without the repository, as after `cargo install` or from a release archive, write it from the binary:

```
mkdir -p ~/.claude/skills/labels
peelbit --skill > ~/.claude/skills/labels/SKILL.md
```

Install it again after updating peelbit, so it matches the new version. Other assistants can read the same file as instructions.

The skill asks which roll is loaded when it does not know. To skip the question, say so where the assistant keeps your standing instructions, such as `~/.claude/CLAUDE.md`: "My label printer is a Niimbot D110 with a 30 x 14 mm transparent roll." Set `PEELBIT_PRINTER` in your shell profile so it needs no printer address.
