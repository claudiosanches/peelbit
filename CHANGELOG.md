# Changelog

All notable changes to peelbit are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.4] - 2026-12-22

### Fixed

- The Linux x86-64 archive runs on glibc 2.39 and newer again, such as Ubuntu 24.04 and Debian 13. The 0.1.3 one needed glibc 2.43.

## [0.1.3] - 2026-12-22

### Fixed

- Links and pictures in the README on crates.io, which pointed inside the crate's folder and were broken.

## [0.1.2] - 2026-12-22

### Fixed

- Release archives for every platform. The 0.1.1 release stopped before publishing because its Windows build failed, so 0.1.0 and 0.1.1 have no archives and are not on crates.io.

## [0.1.1] - 2026-12-22

### Fixed

- Release archives for every platform. The 0.1.0 release stopped before publishing because GitHub never ran its Apple silicon macOS build, so the Apple silicon archive is now built on an Intel Mac runner. 0.1.0 has no archives and is not on crates.io.

## [0.1.0] - 2026-12-22

### Added

- Label PNGs at the printer's exact resolution from TOML or Lua configs, with a preview and each item in its own file.
- Label presets for Niimbot rolls, for the D110 (12, 14 and 15 mm rolls, white and transparent) and the B1 (40 x 30 and 50 x 30 mm rolls). Each preset sets its printer's `feed`, so margins, cut guides, warnings and portrait labels follow the side the print head spans. `--list` shows them.
- Items made of icons, text, PNG images, QR codes, Data Matrix codes, barcodes, tables, borders and lines, in rows and columns, with reverse video.
- Material Symbols and Phosphor icons, downloaded once from npm and checked against pinned SHA-512 checksums. Unknown icon names get suggestions.
- Built-in pixel icons and a pixel font with accents, and outline fonts from the system or a file.
- `rotate` turns any block by 90, 180 or 270 degrees, and a label with its sides swapped prints in portrait.
- `[grid] rotate` sets the default turn for each item. Table cells can turn their text independently.
- A grid of items per label, with cut marks and copies.
- Lua configs that run without access to the system, and `--data` to pass them rows from a CSV, TSV or JSON file.
- `--json` for the summary, warnings and errors.
- `--schema` for editor completion and AI tools, and `--watch` to rerender a design when its inputs change.
- `[text] shrink = true` to fit text into tight spaces and `mirror = true` for clear labels viewed through glass.
- `--print-png` to print existing PNG files at the chosen label size.
- Printing on Niimbot printers over classic Bluetooth and BLE on Linux and serial ports on Linux, macOS and Windows, with `--print`, `--density` and `--labels`. Supports the D110, B1 and D110M_V4 sequences (verified on the D110-M and the B1 over BLE), and checks the roll's RFID tag before printing.
- `--printer-info` for the printer's model, battery and loaded roll, `--printers`, `--save-printer` and `--remove-printer` to manage configured printers, and `--scan` to find printers on Linux.
- User configuration in `~/.config/peelbit/config.toml` (`$XDG_CONFIG_HOME`, `%APPDATA%` on Windows, or `$PEELBIT_CONFIG`) for named `[printers.<name>]`, default `printer`, default `density`, default `label` and custom `[presets.<name>]`.
- `--completions` and `--man`, installed by `make install`.
- `--skill` and `make install-skill` for a self-contained AI assistant skill.
- Release archives for Linux, macOS and Windows.

[Unreleased]: https://github.com/claudiosanches/peelbit/compare/v0.1.4...HEAD
[0.1.4]: https://github.com/claudiosanches/peelbit/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/claudiosanches/peelbit/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/claudiosanches/peelbit/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/claudiosanches/peelbit/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/claudiosanches/peelbit/releases/tag/v0.1.0
