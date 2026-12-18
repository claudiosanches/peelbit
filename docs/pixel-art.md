# Pixel icons and fonts

The built-in icons and font are drawn as text, one character per pixel. Each pixel prints as a square of whole printer dots, so the art stays sharp at sizes where a scaled image would blur. You can add icons, or draw a whole font, in the same format.

## Format

A pixel file is TOML. Each key is a name, and each value is a grid in a multi-line string:

```toml
check = '''
.......#
......##
#....##.
##..##..
.####...
..##....
'''
```

- `#` prints. Any other character is blank. `.` reads best.
- Each line is a row. Lines with nothing on them are skipped, so a row of blank pixels must be written with dots.
- A grid is as wide as its longest row. Shorter rows are blank on the right.
- `'''` strings keep every character as written. Inside `"..."` keys, TOML escapes such as `"́"` work.

## Icons

Add a pixel file to a config with `pixel_file`, relative to the config:

```toml
items = ["check", { icon = "check", text = "Backed up" }]

[icons]
pixel_file = "my-icons.toml"
```

Its icons join the built-in ones, and one with a built-in name replaces it. `peelbit --list` shows only the built-in icons.

Every pixel icon drawn at one size gets the same whole number of dots per pixel: the icon box, `icons.size_mm` in dots, divided by the largest icon's longest side, rounded down. At the default 3.5 mm, 28 dots at 203 dpi:

| Longest side | Dots per pixel | Printed size |
| --- | --- | --- |
| 7 px | 4 | 28 dots, 3.5 mm |
| 8 px | 3 | 24 dots, 3.0 mm |
| 9 px | 3 | 27 dots, 3.4 mm |
| 10 to 14 px | 2 | 20 to 28 dots |

The built-in icons are 9 pixels at most. Keep a set the same height so icons line up, and pad a smaller icon with blank rows or columns to keep it centered the same way as the rest. The `icons` line of the [summary](cli.md#summary) shows the scale peelbit picked.

## Fonts

Set `text.font` to a pixel file to use your own font in place of the built-in one:

```toml
[text]
font = "my-font.toml"
```

Each key is a single character. The easiest start is a copy of [pixel-font.toml](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-render/assets/pixel-font.toml). A font file replaces the built-in font entirely, so a character missing from it is an error.

Glyphs follow these rules:

- Capitals and digits are 7 rows tall, and every glyph's first row is the top of a capital. `text.size_mm` is the capital height, so the font prints at the capital height in dots divided by 7, rounded down.
- A letter shorter than a capital starts with rows of dots, so it sits on the baseline. `a` starts with 2.
- Descenders go 2 rows below the baseline, 9 rows in all. Lines of text are 10 rows apart.
- A glyph is as wide as its longest row, and 1 blank pixel separates glyphs. The space character is a glyph of dots: `" " = '''...'''` is 3 pixels wide.

From the built-in font:

```toml
"a" = '''
.....
.....
.###.
....#
.####
#...#
.####
'''

"g" = '''
.....
.....
.####
#...#
#...#
#...#
.####
....#
.###.
'''
```

### Accents

A glyph for an accented letter, such as `"é"`, is used as is. Without one, peelbit builds the letter from its base letter and a combining mark, so one mark glyph covers every letter that takes it. Marks are keyed by their Unicode combining character:

```toml
# Acute: á é í ó ú
"́" = '''
...#.
..#..
'''
```

- A mark is centered over the base glyph's width, so draw it on a grid as wide as the letters, 5 pixels in the built-in font.
- A mark that Unicode places below the letter, such as the cedilla, attaches under the letter's lowest ink. Any other mark goes above the letter's highest ink, with 1 blank row between them.
- A letter can take more than one mark. They stack outward.
- An `i` with a mark above uses `ı`, the dotless i, when the font has one.
- Lines with accents above capitals get extra room, so marks never touch the line above.

The built-in font has grave `̀`, acute `́`, circumflex `̂`, tilde `̃`, diaeresis `̈`, ring `̊`, caron `̌` and cedilla `̧`. Text may be typed with precomposed or decomposed accents; both print the same.
