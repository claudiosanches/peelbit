# Printing

There are two ways to print: import the label PNGs in the printer's app, or send them from the terminal with `--print`.

## From the printer's app

1. Render the config: `peelbit label.toml`.
2. Copy `out/label-1.png` to the device running the printer's app.
3. In the app, make a new label of the same size, such as 40 x 12 mm, add the PNG as an image, and size it to cover the whole label.

The PNG has one pixel per printer dot, so at the label's exact size nothing gets rescaled. With `output.threshold` on, the default, every dot is pure black or blank, so the app has no grey to dither. For a grid label, the files in `out/items/` are single items to arrange by hand.

## From the terminal

`--print` sends the labels straight to a Niimbot printer, over classic Bluetooth, Bluetooth Low Energy (BLE), or a USB serial port. On Linux, peelbit connects to a Bluetooth address over classic Bluetooth (RFCOMM) or BLE (via BlueZ). On macOS and Windows, the system makes a serial port for a paired printer, and peelbit uses that. It asks the printer for its model and protocol version first, then uses that model's print sequence, density range and resolution, as documented by the [NiimBlue project](https://printers.niim.blue).

Printing has been verified on a D110-M and a B1, both over BLE. Other models are not verified on hardware yet, so start with `--printer-info`, which uses no label, and print one label with `--labels 1` before a batch.

### Find the printer

Turn the printer on and close its phone app, since the printer takes one connection at a time. Then, on Linux, scan:

```
peelbit --scan
```

It scans via BlueZ for a few seconds and lists each Niimbot printer in range by model, address, name and transport (`classic` or `ble`):

```
D110-M     05:59:39:79:05:02  D110_M-H901020579 (classic)
D110-M     C5:59:39:02:05:79  D110_M-H901020579 (ble)
```

Niimbot printers often have two Bluetooth addresses: one for Bluetooth Low Energy (BLE) and one for classic Bluetooth. On Linux, peelbit works with either address and picks the right transport automatically (or prefix the address with `ble:` or `bt:` to choose explicitly). If connecting fails, pair first:

```
bluetoothctl pair AA:BB:CC:DD:EE:FF
```

A printer connected by USB may show up as a serial device such as `/dev/ttyACM0`. Pass that path instead of an address. Opening it needs permission on the device, which usually means being in the `dialout` group, or `uucp` on Arch.

On macOS and Windows, pair the printer in the system's Bluetooth settings, then find its serial port:

- **macOS:** `ls /dev/cu.*` lists ports such as `/dev/cu.D110-XXXX`. Use the `cu.` port, since a `tty.` port waits for a carrier signal the printer does not send.
- **Windows:** Device Manager lists it under "Ports (COM & LPT)" as "Standard Serial over Bluetooth link (COM4)". Paired printers often get two ports: use the outgoing one, listed in Bluetooth settings under "More Bluetooth settings", then "COM Ports". Pass the port name, such as `COM4`.

### Check the connection

```
peelbit --printer-info --printer AA:BB:CC:DD:EE:FF
```

It prints the printer's model name and number, battery level, firmware and hardware versions, serial number, and the loaded roll, one per line. The roll line comes from the roll's RFID tag, such as `transparent, 148 of 160 labels left`. Anything the printer does not report shows as `unknown`.

Set `PEELBIT_PRINTER` to skip `--printer` from then on, or save your printer in `~/.config/peelbit/config.toml` (`$XDG_CONFIG_HOME/peelbit/config.toml`, `%APPDATA%\peelbit\config.toml` on Windows, or `$PEELBIT_CONFIG`):

```
peelbit --save-printer desk --printer C5:59:39:02:05:79 --density 5
peelbit --save-printer office --printer AA:BB:CC:DD:EE:FF --default
peelbit --printers
peelbit --remove-printer office
```

The first printer saved becomes the default automatically. You can also edit `config.toml` directly to set a default `density`, a default `label`, or custom `[presets.<name>]`:

```toml
printer = "desk"
density = 5
label = "niimbot-d110-40x12"

[printers.desk]
device = "C5:59:39:02:05:79"
density = 5

[printers.office]
device = "AA:BB:CC:DD:EE:FF"

[presets.desk-40]
preset = "niimbot-d110-40x12"
margin_mm = 1
```

Then `peelbit --printer-info` and `peelbit label.toml --print` use the default printer, and `--printer office` (or `PEELBIT_PRINTER=office`) switches to another configured printer by name. If only one printer is listed under `[printers.*]`, it is used automatically without needing `printer = "..."`. Precedence is `--printer` > `PEELBIT_PRINTER` > `printer` in `config.toml`, and `--density` > per-printer `density` > top-level `density` > model default. `peelbit --printers` shows the config path, defaults and configured printers.

Or with an environment variable only:

```
export PEELBIT_PRINTER=AA:BB:CC:DD:EE:FF
```

### Print

```
peelbit label.toml --print
peelbit label.toml --print --density 3
peelbit label.toml --print --labels 1
```

peelbit writes the files as usual, then sends the labels as one print job, one page per label, and waits until they are out.

- `--labels` prints only some of them, in the order given. Labels count from 1, as in `label-1.png`: `--labels 3`, `--labels 1,4-9`, or `--labels 6-` for 6 to the last. `--labels 1` prints a test label before a batch.

- `--density` sets the darkness, within the model's range: 1 to 3 on a D110 (2 by default), 1 to 5 on a D110-M or B1 (3 by default). Without it, the model's default is used. Raise it if thin lines come out faint.
- On printers for narrow labels, such as the D110, the head runs across the label's short side. A label longer than the head is turned a quarter clockwise, so its left edge comes out first. Printers for wide labels, such as the B1, print labels as drawn, top first. The presets say which kind they are for, with `feed`, and peelbit refuses to send a label to the other kind.
- A portrait label, drawn with a preset's width and height swapped, is turned a quarter clockwise on either kind, so it fits the roll.
- The head width comes from the label's `print_width_mm`. Without it, the head is taken to be as wide as the label's side across it: the short side on a narrow-label printer, or the roll's width on a wide-label printer. A label narrower than the head is centered on it.
- A label wider than the head, such as a 14 mm label on the D110's 12 mm head, prints its middle, so its edges must be blank. The 14 mm presets keep them blank with a 1 mm margin. That the D110 centers a 14 mm roll under its head has not been checked yet.
- The label's `paper` tells the printer which kind of roll is loaded: `gaps` unless set, or `transparent` for clear labels. The model must take it. The D110 takes both. When the roll has an RFID tag, as Niimbot rolls do, peelbit reads it first and stops if the roll is another kind.
- The label's `dpi` must match the printer's: 203, or 300 for the M2-H.
- Each label prints once. For more, raise `copies` in the config, which repeats the item list, or run the command again. `--labels 2,2,2` prints label 2 three times.

### Print an existing PNG

```
peelbit --print-png artwork.png --label niimbot-d110-40x12
```

If the PNG is already the label's size in printer dots, peelbit keeps its geometry. For any other size, it fits the image inside the label's margins and print area, keeping its proportions and centering it. Transparent pixels stay blank, and the image is converted to black and white. The same printer, roll and resolution checks apply as with `--print`.

Repeat `--print-png` for one label per file. Use `--labels` to select by input order, starting at 1. Omit `--label` to use the `label` from your user config. With `--json`, the result contains `ok`, `printed` and `warnings`. The command sends the images directly and writes no output files.

### Problems

| Message | Cause |
| --- | --- |
| `no printer given` | Pass `--printer`, or set `PEELBIT_PRINTER`. |
| `Host is down` | The printer is off, out of range, or connected to a phone. Close the phone app, or turn Bluetooth off on the phone. |
| `le-connection-abort-by-local` | The same over BLE: the printer is off, out of range, or connected to a phone. |
| `Connection refused` | The address may be the Bluetooth Low Energy one. Try the other address, or pair first. |
| `Permission denied` | For a serial device, your user cannot open it. Join the `dialout` group and log in again. |
| `Bluetooth addresses work on Linux only` | On macOS and Windows, pass the printer's serial port. See [Find the printer](#find-the-printer). |
| `no reply from the printer` | Connected, but the printer did not answer. It may be a model that speaks another version of the protocol. |
| `peelbit cannot print on the ... yet` | The model needs a print sequence peelbit does not have. See [Models](#models). |
| `the ... takes density 1 to 3` | Pass a lower `--density`. |
| `the ... takes paper gaps, transparent` | The label's `paper` is a roll the model does not take. |
| `the loaded roll is transparent and the label sets paper gaps` | Use the preset for the loaded roll, or set `paper` in the config's `label` table. |
| `the print head prints the middle ...` | The label has ink where the head cannot reach. Raise `margin_mm`. |
| `the label is for a printer with feed top and the D110-M has feed left` | The label's preset is for another kind of printer, such as a B1 preset sent to a D110. Use a preset for the printer you print on. |
| `the ... prints at 300 dpi` | Set `dpi` in the config's `label` table to the printer's resolution. |
| `warning: unknown printer model` | peelbit does not know the model number, and printed with the D110's sequence. Check the result, and report the number. |
| `warning: the roll's tag counted N labels left` | The roll may run out partway through the job. |
| `stopped after N of M labels, finish with --labels ...` | The printer failed partway, after N labels came out. Fix the cause, such as an empty roll, and run the same command with that `--labels`. |
| `--labels asks for label N, and the last label is M` | The job has fewer labels. Check the label files in the output folder. |
| `the printer refused the density` | The density is out of the printer's range. Try a lower `--density`. |
| `the printer reported error 0x..` | The printer stopped with an error, such as no labels loaded or the lid open. The [protocol page](https://printers.niim.blue/interfacing/proto/) lists the codes. |

### Models

The protocol is shared across Niimbot printers, but the print sequence differs by model and firmware. peelbit has three of NiimBlue's sequences:

| Sequence | Models | Labels |
| --- | --- | --- |
| D110 | D110 | narrow, turned |
| D110 | B21S, B21S C2B | wide, as drawn |
| B1 | D110-M (older firmware), N1, D101 | narrow, turned |
| B1 | B1, B21 C2B, M2-H | wide, as drawn |
| D110M_V4 | D110-M (protocol v4), D11-H, C1, EP1C | narrow, turned |
| D110M_V4 | B21 Pro, B1 Pro | wide, as drawn |

The `D110M_V4` sequence has been verified on a D110-M, and the `B1` sequence on a B1 with 50 x 30 mm labels, both over BLE. The `D110` sequence has not been tried on hardware yet. The D11, D11S, B21, B21 L2B and H1S need other sequences, and peelbit stops with an error on them. A model it does not know prints with the D110's sequence, with a warning. Adding a model or a sequence happens in [crates/peelbit-niimbot/src/protocol.rs](https://github.com/claudiosanches/peelbit/blob/main/crates/peelbit-niimbot/src/protocol.rs).

For another printer's label size and resolution, set them in the config's [label](config.md#label) table.
