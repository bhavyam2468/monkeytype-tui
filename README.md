<div align="center">
  <img src="assets/icon.png" alt="monkeytype-tui icon" width="112" height="112" />
  <h1>monkeytype-tui</h1>
</div>

A Monkeytype-style typing test that runs in your terminal. I wanted the monkeytype feel without opening a browser, and I wanted Kitty's `cursor_trail` to actually follow the caret while I type, so the app moves the real terminal cursor instead of drawing a fake one.

![typing test in progress](assets/typing.png)

It has the usual modes (time, words, quote) with optional punctuation and numbers, a results screen with a WPM chart, personal bests, a few themes, and some small animations you can turn off one by one. If you use DankMaterialShell it picks up your wallpaper colors and follows them live.

![results screen](assets/results.png)

## Install

Grab a binary from the [releases page](https://github.com/bhavyam2468/monkeytype-tui/releases/latest). The static Linux build works on any distro:

```bash
curl -fsSL -o monkeytype-tui \
  https://github.com/bhavyam2468/monkeytype-tui/releases/latest/download/monkeytype-tui-linux-x86_64-static
chmod +x monkeytype-tui
./monkeytype-tui
```

Releases also have an AppImage, a `.deb`, an `.rpm`, an Arch `.pkg.tar.zst`, a tarball and a Windows `.exe`. There's no macOS binary in v0.2.1 (the CI job for it was broken), so on a Mac build from source for now.

If you double-click the Linux binary or AppImage from a file manager, it opens itself in a terminal. It tries `$TERMINAL` first, then kitty, ghostty, alacritty, wezterm, foot, gnome-terminal, konsole, xfce4-terminal and xterm.

To build it yourself you need Rust 1.87 or newer:

```bash
git clone https://github.com/bhavyam2468/monkeytype-tui.git
cd monkeytype-tui
cargo build --release
./target/release/monkeytype-tui
```

Arch users can also run `makepkg -si` inside `packaging/`.

## Keys

| Key | What it does |
| :--- | :--- |
| `Tab` | Restart with new words |
| `Ctrl+R` | Restart with the same words |
| `Ctrl+W`, `Ctrl+Backspace` | Delete the current word |
| `F2`, `Alt+T` | Next theme |
| `F3` | Animation settings |
| `Ctrl+L` | Toggle the software cursor trail (for terminals that aren't Kitty) |
| `Ctrl+K` | Change the software caret style |
| `Esc` | Open the config bar (arrows to move, `Enter` to pick, `q` to quit) |
| `Ctrl+C` | Quit |

On the results screen, `Tab` or `Enter` starts a new test, `Ctrl+R` repeats it and `Esc` quits. Other letters do nothing there, so finishing the last word with an extra keypress won't throw you into a new test.

Backspace can go back into the previous word only if you got that word wrong, same as on monkeytype.

## Options

```bash
monkeytype-tui --mode words --words 50 --punctuation --numbers --theme catppuccin
monkeytype-tui --mode quote
monkeytype-tui --stats
```

| Flag | Values | Default |
| :--- | :--- | :--- |
| `-m, --mode` | `time`, `words`, `quote` | `time` |
| `-t, --time` | `15`, `30`, `60`, `120` | `30` |
| `-w, --words` | `10`, `25`, `50`, `100` | `25` |
| `-p, --punctuation` | adds punctuation and capitals | off |
| `-n, --numbers` | mixes in numbers | off |
| `--theme` | `dms_sync`, `serika_dark`, `catppuccin`, `dracula`, `nord`, `gruvbox`, `matrix` | `dms_sync` |
| `--stats` | prints your personal bests and exits | |

Everything except `--stats` can also be changed from the `Esc` bar while the app is running.

## Animations

![settings modal](assets/settings.png)

`F3` opens a list of the effects: line fade when the text scrolls, a ghost caret that runs at your PB pace, a scramble effect on restart, a streak bar and PB confetti, a tiny shake on typos, theme cross-fades, sparks, the ASCII monkey in the corner, and a little equalizer under the text. `n` turns them all off, `a` turns them all back on.

## DankMaterialShell colors

If `~/.cache/dms/dms-colors.json` exists (or `$XDG_CACHE_HOME/dms/dms-colors.json`), the `dms_sync` theme uses its colors and is the default. The file is checked once a second, so changing your wallpaper or switching dark/light mode recolors the app without a restart. Without DMS the default falls back to `serika_dark`.

## Where stuff is saved

Settings and stats live in `~/.local/share/monkeytype-tui/` (or `$XDG_DATA_HOME/monkeytype-tui/`): `settings.json` for the animation toggles and `stats.json` for test count, personal bests and the last 100 results. PBs are kept per mode and length, and runs with punctuation or numbers get their own PB.

## Rough edges

The word list is the 200 most common English words and there are only eight quotes. The minimum terminal size is 52x16; below that you get a "too small" message instead of the test.

## License

MIT, see [LICENSE](LICENSE).
