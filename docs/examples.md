# Examples

Every config in [examples](../examples) is shown here as its `preview.png`, enlarged 8 times. Each is a starting point to copy. `make examples` renders them all into `out/`, and `make demo` updates these images.

## Keyboard stickers

[examples/keyboard.toml](../examples/keyboard.toml): media key icons for F6 to F12, two sets on a 30 x 12 mm label, with cut marks. Every option is listed in its comments.

![Media key stickers](../demo/keyboard.png)

Shows: plain icon names as items, a 7 x 2 grid, `copies`, cut marks.

## Cable tags

[examples/cables.toml](../examples/cables.toml): two tags per row, cut apart along the dotted lines and wrapped around each end of a cable.

![Cable tags](../demo/cables.png)

Shows: text with line breaks, an icon with a caption on its right, `guides = "lines"`.

## Port numbers

[examples/ports.lua](../examples/ports.lua): `PORT 1` to `PORT 8` for a network switch, made in a loop.

![Port numbers](../demo/ports.png)

Shows: a Lua config.

## Wi-Fi

[examples/wifi.toml](../examples/wifi.toml): a QR code that phones join the network from, beside the network name and password.

![A Wi-Fi QR code beside a table](../demo/wifi.png)

Shows: a row, a QR code filling the space the table leaves, a table with lines between rows only, the smallest pixel font size.

## Asset tags

[examples/assets.lua](../examples/assets.lua): one tag per label, with the asset's name in reverse video over a Code 128 barcode of its number. `--data examples/assets.csv` takes the tags from a spreadsheet instead.

![Asset tags with barcodes](../demo/assets.png)

Shows: a framed column with rounded corners, reverse video, a barcode with a caption, items made from a list in Lua.

## Storage bins

[examples/bins.lua](../examples/bins.lua): a Data Matrix code with the bin's id, beside its name and shelf.

![Storage bin labels with Data Matrix codes](../demo/bins.png)

Shows: a rectangular Data Matrix code, a column inside a row, a table without lines.

## Warning

[examples/warning.toml](../examples/warning.toml): a framed warning with a rounded reverse-video header.

![A warning tag](../demo/warning.png)

Shows: `[[items]]` sections for blocks with many fields, a header spanning the frame, two text sizes.

## Light switches

[examples/switches.toml](../examples/switches.toml): two light switch labels on a clear 14 x 30 mm roll, cut apart along the dotted line.

![Light switch labels](../demo/switches.png)

Shows: a transparent 14 mm preset, Material Symbols icons with a caption below, cut lines that stop 1 mm from the long edges.
