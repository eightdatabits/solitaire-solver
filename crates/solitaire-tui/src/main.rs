//! `solitaire`: play, record and replay Klondike solitaire in the terminal.

mod app;
mod board;
mod play;
mod replay;
mod ui;

use std::io::stdout;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use ratatui::crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use ratatui::crossterm::execute;
use solitaire_core::{DrawMode, GameRecord, Rules};

use crate::app::{Screen, Settings, random_seed};
use crate::board::SizePref;
use crate::play::PlayScreen;
use crate::replay::ReplayScreen;

/// Play, record and replay Klondike solitaire in the terminal.
///
/// With no command, starts a new game.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Draw with ASCII characters only (for terminals without Unicode fonts).
    #[arg(long, global = true)]
    ascii: bool,

    /// Card size.
    #[arg(long, global = true, value_enum, default_value_t = SizeArg::Auto)]
    size: SizeArg,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Play a game, optionally recording it to a file.
    Play(PlayArgs),
    /// Step through a recorded game.
    Replay {
        /// Game file to replay (a recorded game or a bare game state).
        file: PathBuf,
    },
    /// Print a game's positions as plain text, without the interactive UI.
    Show {
        /// Game file to print.
        file: PathBuf,
        /// Print the position after this many moves (default: the last).
        #[arg(long, conflicts_with = "all")]
        step: Option<usize>,
        /// Print every position, with the move leading to it.
        #[arg(long)]
        all: bool,
    },
}

#[derive(Debug, Default, Args)]
struct PlayArgs {
    /// Seed for the deal; the same seed always deals the same game.
    #[arg(long, conflicts_with = "from")]
    seed: Option<u64>,

    /// Cards turned over per draw.
    #[arg(long, value_enum, default_value_t = DrawArg::One, conflicts_with = "from")]
    draw: DrawArg,

    /// Continue a recorded game (or start from a saved game state).
    #[arg(long, value_name = "FILE")]
    from: Option<PathBuf>,

    /// Record the game to this file, saving after every move.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum)]
enum DrawArg {
    #[default]
    #[value(name = "1")]
    One,
    #[value(name = "3")]
    Three,
}

impl From<DrawArg> for DrawMode {
    fn from(arg: DrawArg) -> DrawMode {
        match arg {
            DrawArg::One => DrawMode::One,
            DrawArg::Three => DrawMode::Three,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SizeArg {
    /// Full-size cards when the terminal is large enough.
    Auto,
    Full,
    Compact,
}

impl From<SizeArg> for SizePref {
    fn from(arg: SizeArg) -> SizePref {
        match arg {
            SizeArg::Auto => SizePref::Auto,
            SizeArg::Full => SizePref::Full,
            SizeArg::Compact => SizePref::Compact,
        }
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let settings = Settings {
        ascii: cli.ascii,
        size: cli.size.into(),
    };
    let screen = match cli.command {
        None => play_screen(settings, PlayArgs::default())?,
        Some(Command::Play(args)) => play_screen(settings, args)?,
        Some(Command::Replay { file }) => {
            let record = load(&file)?;
            Screen::Replay(Box::new(ReplayScreen::new(settings, record, Some(file))))
        }
        Some(Command::Show { file, step, all }) => return show(&file, step, all),
    };
    run_tui(screen)
}

fn load(path: &Path) -> Result<GameRecord> {
    // The error already names the file.
    Ok(GameRecord::load(path)?)
}

fn play_screen(settings: Settings, args: PlayArgs) -> Result<Screen> {
    let screen = match &args.from {
        Some(path) => {
            let record = load(path)?;
            PlayScreen::new(settings, record, args.out.clone(), args.out.is_some())
                .with_context(|| format!("cannot continue {}", path.display()))?
        }
        None => {
            let rules = Rules {
                draw: args.draw.into(),
            };
            let seed = args.seed.unwrap_or_else(random_seed);
            let record = GameRecord::new_game(rules, seed);
            PlayScreen::new(settings, record, args.out.clone(), args.out.is_some())
                .expect("a new game has no moves to fail")
        }
    };
    if let Some(out) = &args.out {
        // Fail early, before taking over the terminal, if the file is unwritable.
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty())
            && !parent.is_dir()
        {
            bail!(
                "cannot record to {}: directory {} does not exist",
                out.display(),
                parent.display()
            );
        }
    }
    Ok(Screen::Play(Box::new(screen)))
}

fn show(path: &Path, step: Option<usize>, all: bool) -> Result<()> {
    let record = load(path)?;
    let replay = record.replay();
    let last = replay.states.len() - 1;
    if all {
        for (i, state) in replay.states.iter().enumerate() {
            if i == 0 {
                println!("Start");
            } else {
                println!("Move {i}: {}", record.moves[i - 1]);
            }
            println!("{state}\n");
        }
    } else {
        let i = step.unwrap_or(last);
        if i > last {
            bail!("the game has only {last} playable moves");
        }
        println!("After {i} of {} moves:", record.moves.len());
        println!("{}", replay.states[i]);
        if replay.states[i].is_won() {
            println!("The game is won.");
        }
    }
    if let Some(error) = replay.error {
        bail!("{error}");
    }
    Ok(())
}

fn run_tui(screen: Screen) -> Result<()> {
    let mut terminal = ratatui::init();
    // Mouse support is a nicety; carry on without it if the terminal refuses.
    let mouse = execute!(stdout(), EnableMouseCapture).is_ok();
    let result = app::run(&mut terminal, screen);
    if mouse {
        let _ = execute!(stdout(), DisableMouseCapture);
    }
    ratatui::restore();
    Ok(result?)
}
