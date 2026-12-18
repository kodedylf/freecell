# FreeCell

FreeCell for the Linux desktop, with a modern, flat look. It is a
single native executable written in Rust, with the fonts and artwork built in.

![A game in progress on the midnight blue table](docs/screenshot.png)

## Features

- The 32,000 classic numbered deals, matching the original Windows numbering
- Random games skip number 11982, the only one of them known to be unwinnable
- Hints come from a built-in solver, so they lead to a win and not just to a legal move
- Drag cards, or click one to send it to its best spot
- Move whole sequences at once, as far as the empty cells and columns allow
- Cards that are no longer needed go to the foundations by themselves
- Unlimited undo, and restarting the same deal
- Three themes: midnight, fog and spruce
- Your current game, win streak and best time are saved automatically

## Requirements

- Linux with Wayland or X11, and working OpenGL drivers
- To build: [Rust](https://rustup.rs) 1.95 or newer, and a C compiler for linking
  (such as `gcc`)

Developed and tested on Arch-based Linux (CachyOS) with Hyprland. Other systems
are untested.

## Installation

Clone this repository, then run the installer from its folder:

```sh
./install.sh
```

This builds the game and installs it for the current user:

| File | Location |
|---|---|
| Program | `~/.local/bin/freecell` |
| Launcher entry | `~/.local/share/applications/freecell.desktop` |
| Icon | `~/.local/share/icons/hicolor/scalable/apps/freecell.svg` |

Start it from your app launcher, or run `freecell` if `~/.local/bin` is on your
`PATH`. To uninstall, delete those three files.

To play without installing:

```sh
cargo run --release
```

## Controls

| Key | Action |
|---|---|
| Z or U | Undo |
| H | Hint |
| T | Change theme |
| N | Open or close the new game panel |
| Esc | Close the new game panel |

In the new game panel:

| Key | Action |
|---|---|
| 0 to 9 | Type the number of a specific deal |
| Enter | Start that deal, or a random one |
| R | Restart the current deal |

## Saved data

Your game and statistics are stored in `~/.local/share/freecell/save.json`, or
under `$XDG_DATA_HOME` if it is set. Delete the file to start afresh.

## Development

```sh
cargo test
```

| File | Contents |
|---|---|
| `src/game.rs` | The rules, independent of the interface |
| `src/solver.rs` | Search for a winning line, used for hints |
| `src/app.rs` | Layout, animation, input and drawing |
| `src/art.rs` | Card artwork and theme colours |
| `src/store.rs` | Saved games and statistics |

## License

The code and artwork are released under the [MIT License](LICENSE). The bundled
Fira Sans fonts are licensed under the
[SIL Open Font License 1.1](assets/fonts/OFL.txt).
