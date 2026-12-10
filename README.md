# Keyboard stickers

Media key icons for a Niimbot D110 label printer, rendered as transparent PNGs that fill a 30 x 12 mm label. Made for the F keys of an 8BitDo C64 keyboard, then cut apart and stuck below each key.

![The pixel icon set on a 30 x 12 mm label](demo/pixel.png)

The default pixel set, enlarged: mic mute, previous, play/pause, next, mute, volume down and volume up for F6 to F12, twice per label.

## Requirements

- Python 3.11 or newer
- `rsvg-convert` (librsvg)
- ImageMagick

On Debian or Ubuntu: `sudo apt install librsvg2-bin imagemagick`

## Usage

```
./stickers.py              # reads stickers.toml, or sample.toml if that is missing
./stickers.py other.toml
```

Output goes to `out/`:

- `label-1.png`, `label-2.png`, ...: one full label each, one pixel per printer dot (240 x 96 at 203 dpi)
- `icons/*.png`: each icon on its own, to arrange by hand in the Niimbot app
- `preview.png`: the labels enlarged on white, for checking on screen

In the Niimbot app, import a label PNG and set it to exactly 30 x 12 mm so it prints without rescaling.

## Configuration

Copy `sample.toml` to `stickers.toml` and edit the copy. `stickers.toml` is git-ignored, so your layout stays local. Each setting has a comment. The ones you will change most:

- `source`: `pixel`, `material-rounded`, `material-sharp`, `material-outlined` or `phosphor`
- `icons` and `copies`: what goes on the label and how many times the list repeats
- `[grid]`: `columns`, `rows`, `gap_mm`, `icon_mm`, `guides` (cut marks) and `invert` (reverse video)

The script prints the size of each cut piece on every run.

## Pixel icons

`icons/pixel.toml` holds the pixel art, drawn as text grids where `#` prints. Every pixel becomes the same whole number of printer dots, so the icons stay sharp on the thermal head.

Available: `skip_previous`, `play_pause`, `skip_next`, `fast_rewind`, `fast_forward`, `play_arrow`, `pause`, `stop`, `volume_off`, `volume_down`, `volume_up`, `mic`, `mic_off`.

The names match Material Symbols, so switching `source` keeps the same `icons` list working.

## Licenses

The code and the pixel icons are MIT licensed, see [LICENSE](LICENSE).

[Material Symbols](https://fonts.google.com/icons) (Apache 2.0) and [Phosphor Icons](https://phosphoricons.com) (MIT) are downloaded from jsDelivr into `cache/` when used. They are not part of this repository.
