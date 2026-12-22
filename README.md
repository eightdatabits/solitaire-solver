# solitaire-solver

Finds optimal solutions to solitaire games.

This repository currently contains the foundations for that: a model of
Klondike solitaire and a terminal UI for playing, recording and replaying
games.

| Crate | What it is |
|-------|------------|
| [`crates/solitaire-core`](crates/solitaire-core) | Library: cards, validated game states (comparable and hashable), moves, rules, seeded deals and the JSON game-file format. |
| [`crates/solitaire-tui`](crates/solitaire-tui) | The `solitaire` binary: an interactive terminal UI built on [ratatui](https://ratatui.rs). |

## Building

The project builds with either Cargo or Bazel. Both use the same `Cargo.lock`.

### Cargo

```sh
cargo run --release              # start a new game
cargo test                       # run all tests
cargo clippy --all-targets       # lint
```

`rust-toolchain.toml` pins the Rust version, and rustup installs it automatically.

### Bazel

```sh
bazel run //crates/solitaire-tui:solitaire -- replay examples/won-draw1.json
bazel test //...
bazel build --config=clippy --config=rustfmt //...   # lint and format check
```

Bazel uses [rules_rust](https://github.com/bazelbuild/rules_rust), and
crate_universe reads third-party crates from `Cargo.lock`. After changing
dependencies in a `Cargo.toml`, run `cargo update -w` (or any `cargo build`)
so the lock file is current, and Bazel picks the change up on its next run.
If you bump the Rust version, change it in both `rust-toolchain.toml` and
`MODULE.bazel`.

On Windows, `//crates/solitaire-core:solitaire_core_doc_test` is skipped
because the rules_rust doc-test runner needs to create symlinks, which Windows
allows only with Developer Mode enabled. `cargo test` still runs the doc tests.
If Bazel struggles with long paths on Windows, add
`startup --output_user_root=C:/b` to a `user.bazelrc` file (git ignores it).

## Using the TUI

```text
solitaire [play] [--seed N] [--draw 1|3] [--out FILE] [--from FILE]
solitaire replay FILE
solitaire show FILE [--step N | --all]

Global options: --ascii (no Unicode), --size auto|full|compact
```

### Play mode

`solitaire play --out game.json` deals a new game and records it to
`game.json` after every move. Without `--out`, press `s` to save at any
time. `--from FILE` continues a saved game, or starts from any valid
position saved as a bare game state.

| Keys | Action |
|------|--------|
| arrow keys / `hjkl` | Move the cursor. In a column, ↑/↓ choose how deep a run to pick up. |
| `1`–`7`, `w` | Jump to a tableau column, or to the waste. |
| `Enter` / `Space` | Pick up the cards at the cursor, then press again on a pile to place them. |
| `Enter` on the same card | Send it wherever it fits: its foundation first, then a column. |
| `Esc` | Put the cards back down. |
| `d` / `Tab` | Draw from the stock, or recycle the waste when the stock is empty. |
| `f` | Send the card at the cursor to its foundation. |
| `a` | Send every card that fits to the foundations. |
| `u` / `r` (or `Ctrl+Z` / `Ctrl+Y`) | Undo / redo. |
| `s` / `S` | Save / save as. |
| `n` | New game. |
| `z` | Cycle the card size: auto, full or compact. |
| `?` | Help. |
| `q` | Quit. If there are unsaved moves, press `q` twice. |

Mouse: click a card to pick it up and click a pile to place it. Click the
same card twice to auto-place it. Right-click cancels.

### Replay mode

`solitaire replay examples/won-draw1.json` steps through a recorded game.
The last move's source pile is highlighted in magenta and the cards it moved
in green. When the terminal is wide enough, a move list appears on the right.

| Keys | Action |
|------|--------|
| `→` / `←` (`l`/`h`, `n`/`p`) | Step forward or back. |
| `PgDn` / `PgUp` | Ten moves forward or back. |
| `Home` / `End` | Jump to the start or end. |
| `Space`, `+` / `-` | Play or pause, faster or slower. |
| `o` / `R` | Open another file, or reload this one. |
| `c` | Continue playing from the position shown. |
| `z`, `?`, `q` | Card size, help, quit. |

If a file contains an illegal move, the replay stops just before it and
reports why.

### `show`

`solitaire show FILE` prints a position as plain text, with no UI. It is
handy for scripts and quick checks:

```text
Stock: 3 cards   Waste: TH QD [TS]
Foundations: S:9S H:8H C:9C D:8D
T1: ## KD
T2: 9H
...
```

## Rules

The game is Klondike with draw-1 or draw-3 and unlimited passes through
the stock. A face-down tableau card is turned up automatically as soon as it
is uncovered. Foundations belong to suits, so two positions that differ only
in which foundation slot a suit was started in are the same position.

## Game files

Games are JSON. Cards are written as rank (`A 2-9 T J Q K`) + suit
(`S H C D`), such as `TH` for the ten of hearts. Moves use a compact
notation:

| Move | Meaning |
|------|---------|
| `draw` / `recycle` | Stock to waste / waste back to stock. |
| `W-F`, `W-T3` | Waste to its foundation / to column 3. |
| `T2-F` | Top of column 2 to its foundation. |
| `T1-T4`, `T1-T4x3` | Top card / top three cards of column 1 onto column 4. |
| `FH-T2` | Top of the hearts foundation back onto column 2. |

```json
{
  "version": 1,
  "rules": { "draw": 1 },
  "seed": 1,
  "initial": {
    "stock": ["7D", "9C", "..."],
    "waste": [],
    "foundations": [],
    "tableau": [{ "down": [], "up": ["7H"] }, { "down": ["9S"], "up": ["6H"] }, "..."]
  },
  "moves": ["draw", "draw", "draw", "W-T1", "draw", "..."]
}
```

- `stock`, `waste` and each column's `down`/`up` list cards from bottom to
  top. The last stock card is drawn next.
- `foundations` lists the top card of each suit's foundation.
- `seed` is optional and informational. `initial` is authoritative.
- A file may also contain just a bare game state (the `initial` object on its
  own). It loads as a game with no moves.

Every position is checked when it loads. It must hold all 52 cards exactly
once, each column's face-up cards must form a descending run of alternating
colors, and no face-down card may be left uncovered.

The [`examples/`](examples) folder has two won games (draw-1 and draw-3)
and a bare endgame position.
