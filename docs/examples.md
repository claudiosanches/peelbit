# Examples

Every config in [examples](https://github.com/claudiosanches/peelbit/tree/main/examples) is shown here as its `preview.png`, enlarged 8 times. Each is a starting point to copy. `make examples` renders them all into `out/`, and `make demo` updates these images.

## Keyboard stickers

[examples/keyboard.toml](https://github.com/claudiosanches/peelbit/blob/main/examples/keyboard.toml): media key icons for F6 to F12, two sets on a 30 x 12 mm label, with cut marks. Every option is listed in its comments.

![Media key stickers](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/keyboard.png)

Shows: plain icon names as items, a 7 x 2 grid, `copies`, cut marks.

## Cable tags

[examples/cables.toml](https://github.com/claudiosanches/peelbit/blob/main/examples/cables.toml): two tags per row, cut apart along the dotted lines and wrapped around each end of a cable.

![Cable tags](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/cables.png)

Shows: text with line breaks, an icon with a caption on its right, `guides = "lines"`.

## Port numbers

[examples/ports.lua](https://github.com/claudiosanches/peelbit/blob/main/examples/ports.lua): `PORT 1` to `PORT 8` for a network switch, made in a loop.

![Port numbers](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/ports.png)

Shows: a Lua config.

## Wi-Fi

[examples/wifi.toml](https://github.com/claudiosanches/peelbit/blob/main/examples/wifi.toml): a QR code that phones join the network from, beside the network name and password.

![A Wi-Fi QR code beside a table](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/wifi.png)

Shows: a row, a QR code filling the space the table leaves, a table with lines between rows only, the smallest pixel font size.

## Asset tags

[examples/assets.lua](https://github.com/claudiosanches/peelbit/blob/main/examples/assets.lua): one tag per label, with the asset's name in reverse video over a Code 128 barcode of its number. `--data examples/assets.csv` takes the tags from a spreadsheet instead.

![Asset tags with barcodes](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/assets.png)

Shows: a framed column with rounded corners, reverse video, a barcode with a caption, items made from a list in Lua.

## Power supply label

[examples/rotation.toml](../examples/rotation.toml) puts a sideways power supply ID beside a voltage table on a 40 × 12 mm label.

![A sideways power supply ID next to a voltage table with turned IN and OUT headings](../demo/rotation.png)

`[grid] rotate = 270` turns the ID and its frame together. The table stays upright with `rotate = 0`, and its IN and OUT headings each turn inside their own cell.

## Storage bins

[examples/bins.lua](https://github.com/claudiosanches/peelbit/blob/main/examples/bins.lua): a Data Matrix code with the bin's id, beside its name and shelf.

![Storage bin labels with Data Matrix codes](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/bins.png)

Shows: a rectangular Data Matrix code, a column inside a row, a table without lines.

## Warning

[examples/warning.toml](https://github.com/claudiosanches/peelbit/blob/main/examples/warning.toml): a framed warning with a rounded reverse-video header.

![A warning tag](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/warning.png)

Shows: `[[items]]` sections for blocks with many fields, a header spanning the frame, two text sizes.

## Light switches

[examples/switches.toml](https://github.com/claudiosanches/peelbit/blob/main/examples/switches.toml): two light switch labels on a clear 14 x 30 mm roll, cut apart along the dotted line.

![Light switch labels](https://raw.githubusercontent.com/claudiosanches/peelbit/main/demo/switches.png)

Shows: a transparent 14 mm preset, Material Symbols icons with a caption below, cut lines that stop 1 mm from the long edges.
