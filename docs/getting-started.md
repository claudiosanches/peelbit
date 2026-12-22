# Getting started

This walks through a first config, from an empty folder to a label ready to print. It uses a Niimbot D110 with 40 x 12 mm labels. For another printer or label size, see [label](config.md#label).

## Install

### Prebuilt binaries

Download the archive for your system and `SHA256SUMS.txt` from the same release on [GitHub Releases](https://github.com/claudiosanches/peelbit/releases). The archive name ends with the platform suffix below.

| System | Archive suffix |
| --- | --- |
| Linux x86-64 | `x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 (such as a Raspberry Pi running Ubuntu 24.04) | `aarch64-unknown-linux-gnu.tar.gz` |
| macOS (Apple silicon) | `aarch64-apple-darwin.tar.gz` |
| macOS (Intel) | `x86_64-apple-darwin.tar.gz` |
| Windows x86-64 | `x86_64-pc-windows-msvc.zip` |

The Linux archives need glibc 2.39 or newer, as on Ubuntu 24.04, Debian 13 or Fedora 40 and later. On an older system, install with cargo instead.

Before extracting the archive, run the command for your system with `ARCHIVE` replaced by the downloaded filename. Compare the result with the SHA-256 hash for that filename in `SHA256SUMS.txt`.

- Linux: `sha256sum ARCHIVE`
- macOS: `shasum -a 256 ARCHIVE`
- Windows (PowerShell): `Get-FileHash ARCHIVE -Algorithm SHA256`

If the hashes match, extract the archive and move `peelbit` (`peelbit.exe` on Windows) to a directory on your `PATH`. The archive also includes the man page, shell completions and `THIRD-PARTY-LICENSES.txt`.

The binaries are not signed. If macOS refuses to open `peelbit` because it cannot check it, remove the download's quarantine flag: `xattr -d com.apple.quarantine peelbit`.

### With cargo

With Rust 1.89 or newer, and on Linux a C compiler such as `gcc`, install the latest release from [crates.io](https://crates.io/crates/peelbit):

```
cargo install --locked peelbit
```

This puts only the binary in `~/.cargo/bin`. Run the same command to update it, and `cargo uninstall peelbit` to remove it. For the man page and shell completions, see the end of [Build from source](#build-from-source).

### Build from source

Building from source needs Rust 1.89 or newer, `make`, and on Linux a C compiler such as `gcc`.

```
git clone https://github.com/claudiosanches/peelbit.git
cd peelbit
make install
```

This puts `peelbit` in `~/.local/bin`, its man page in `~/.local/share/man`, and completions for bash, zsh and fish under `~/.local/share`. Set `PREFIX` to install elsewhere, or run `make install-cargo` to install only the binary into `~/.cargo/bin` instead.

zsh looks for completions in the folders listed in `fpath`. If `~/.local/share/zsh/site-functions` is not one of them, add this to `~/.zshrc` before `compinit`:

```
fpath=(~/.local/share/zsh/site-functions $fpath)
```

`peelbit --completions SHELL` prints the script for bash, zsh, fish, elvish or PowerShell, and `peelbit --man` prints the man page, for other setups.

### Check the installation

```
peelbit --list
```

## A first label

Make a folder for your labels, and write `peelbit.toml` in it:

```toml
label = "niimbot-d110-40x12"
items = [{ text = "HDMI 1" }]
```

`label` picks a preset: the label size, the printer's resolution and the kind of roll. Pick the one for the roll you have loaded from `peelbit --list`, such as `niimbot-d110-30x14-transparent` for clear 14 x 30 mm labels. `items` lists what to print. Run peelbit with no arguments, and it reads `peelbit.toml` from the current folder:

```
$ peelbit
label  40.0 x 12.0 mm = 320 x 96 dots at 203 dpi
cell   39.04 x 11.01 mm, 1 x 1 per label
item   7.26 mm max side
text   2 dots per pixel
wrote  1 label(s) and 1 item(s) to /home/me/labels/out, preview at /home/me/labels/out/preview.png
```

Open `out/preview.png` to see the label. `out/label-1.png` is the file to print. It has one pixel per printer dot: the 40 mm label is 320 dots wide at 203 dpi. The text uses the built-in pixel font, which prints every pixel as a square of whole dots, 2 by 2 here, so it stays sharp.

## Several items on one label

A label is split into a grid of cells, one item each. Items fill the cells left to right and top to bottom, and continue on a second label when the first is full.

```toml
label = "niimbot-d110-40x12"
items = [
  { text = "HDMI 1" },
  { text = "HDMI 2" },
  { icon = "volume_up", text = "Speakers" },
  { text = "USB-C\nDock" },
]

[grid]
columns = 2
rows = 2
guides = "lines"
```

`\n` starts a new line. An item with `icon` and `text` puts the text under the icon as a caption. `guides = "lines"` draws dotted lines to cut along. Run it:

```
$ peelbit
warning: some items are larger than the 19.27 x 5.26 mm cell
label  40.0 x 12.0 mm = 320 x 96 dots at 203 dpi
cell   19.27 x 5.26 mm, 2 x 2 per label
...
```

The icon with its caption below is taller than the 5.26 mm cell, so it would print clipped. Make the icons smaller and put captions on the right:

```toml
[icons]
size_mm = 2.5

[text]
position = "right"
```

Run it again and the warning is gone. Each item is also written alone to `out/items/`, as `hdmi-1.png`, `volume_up-speakers.png` and so on, to place by hand in the printer's app.

[examples/cables.toml](https://github.com/claudiosanches/peelbit/blob/main/examples/cables.toml) is this label with a little more space beside the icon.

## Codes and layout

An item can hold more than one thing. `row` puts blocks side by side, and `column` stacks them:

```toml
label = "niimbot-d110-40x12"

[[items]]
row = [
  { qr = "https://example.com/manual" },
  { text = "Manual\nscan me" },
]
```

The text keeps its size, and the QR code grows into the space left, as large as fits with a whole number of dots per module, so it scans. `[[items]]` writes one item as its own TOML section, which reads better than an inline table once an item has many fields.

Blocks also take `border`, `invert` for reverse video, and `padding_mm`. Barcodes, Data Matrix codes, tables, images and lines work the same way. The [config reference](config.md) lists every field, and the [examples](examples.md) show them together.

## When something is wrong

peelbit checks the whole config first, and an error names the field:

```
$ peelbit
error: in peelbit.toml: items[0]: ecc does not apply to a text block
```

`items[0]` is the first item, counting from 0. A misspelled field is caught too, with a list of the fields that block accepts.

## Print

Import `out/label-1.png` in the printer's app at the label's exact size, or send it from the terminal:

```
peelbit --printer-info --printer AA:BB:CC:DD:EE:FF
peelbit --print --printer AA:BB:CC:DD:EE:FF
```

[Printing](printing.md) covers both, and how to find the printer's address.

## Next

- [Config reference](config.md): every field, the layout rules, barcode types and sizes
- [Examples](examples.md): ready configs with pictures
- [Command line](cli.md): options, output files and JSON output
- [Pixel icons and fonts](pixel-art.md): draw your own
- [AI assistants](ai.md): let an assistant write and check configs
