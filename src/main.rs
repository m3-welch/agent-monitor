//! agent-monitor: a herdr plugin pane that shows agent and subagent activity.
//!
//! M1: data layer (herdr client, harness adapters, agent tree) and the
//! `dump` debug command. The dashboard pane is still the M0 placeholder;
//! the real UI arrives in M2 (see docs/plan/).

use agent_monitor::{context, dump, herdr, monitor, placeholder};
use anyhow::Result;
use clap::{Parser, Subcommand};
use monitor::{DataRoots, Monitor, Source};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::{sync::mpsc, time::Duration};

#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Print the herdr context this process received as JSON and exit.
    #[arg(long)]
    print_context: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Print the current agent tree (debugging aid).
    Dump {
        /// Emit JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Keep running and print again whenever something changes.
        #[arg(long)]
        watch: bool,
        /// Don't use herdr; scan recently modified sessions instead.
        #[arg(long)]
        standalone: bool,
        /// Standalone mode: include sessions modified within this many minutes.
        #[arg(long, default_value_t = 60)]
        within_mins: u64,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    let ctx = context::HerdrContext::from_env();

    if args.print_context {
        println!("{}", serde_json::to_string_pretty(&ctx)?);
        return Ok(());
    }

    match args.command {
        Some(Command::Dump {
            json,
            watch,
            standalone,
            within_mins,
        }) => run_dump(&ctx, json, watch, standalone, within_mins),
        None => run_tui(&ctx),
    }
}

/// herdr if a socket is available (unless `standalone`), else scan mode.
fn make_monitor(ctx: &context::HerdrContext, standalone: bool, within_mins: u64) -> Monitor {
    let source = match herdr::socket_path().filter(|_| !standalone) {
        Some(p) => Source::Herdr(herdr::Client::new(p)),
        None => Source::Standalone {
            within: Duration::from_secs(within_mins * 60),
        },
    };
    let mut m = Monitor::new(source, DataRoots::from_env());
    m.own_pane = ctx.pane_id.clone();
    m
}

fn run_dump(
    ctx: &context::HerdrContext,
    json: bool,
    watch: bool,
    standalone: bool,
    within_mins: u64,
) -> Result<()> {
    let mut m = make_monitor(ctx, standalone, within_mins);
    let print = |m: &Monitor| -> Result<()> {
        let snap = m.snapshot();
        if json {
            println!("{}", serde_json::to_string_pretty(&snap)?);
        } else {
            print!("{}", dump::text(&snap));
        }
        Ok(())
    };
    m.refresh();
    print(&m)?;
    if !watch {
        return Ok(());
    }

    let (tx, rx) = mpsc::channel();
    let mut sub: Option<herdr::Subscriber> = None;
    loop {
        // Keep a herdr subscription for the current panes; events just wake us.
        if let Source::Herdr(client) = &m.source {
            let panes = m.herdr_pane_ids();
            if sub
                .as_ref()
                .is_none_or(|s| !s.is_alive() || s.pane_ids != panes)
            {
                sub = Some(herdr::Subscriber::spawn(client, panes, tx.clone()));
            }
        }
        // Log files are polled; herdr events or the timeout trigger a refresh.
        let _ = rx.recv_timeout(Duration::from_millis(500));
        while rx.try_recv().is_ok() {}
        if m.refresh() {
            if !json {
                println!("\n────────");
            }
            print(&m)?;
        }
    }
}

fn run_tui(ctx: &context::HerdrContext) -> Result<()> {
    // ratatui::init installs a panic hook that restores the terminal.
    let mut terminal = ratatui::init();
    let result = tui_loop(&mut terminal, ctx);
    ratatui::restore();
    result
}

fn tui_loop(terminal: &mut ratatui::DefaultTerminal, ctx: &context::HerdrContext) -> Result<()> {
    loop {
        // Every frame re-reads the current area, so resizes are handled by
        // simply redrawing; nothing caches the size between frames.
        terminal.draw(|frame| placeholder::render(frame, ctx))?;

        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(());
                }
                _ => {}
            },
            _ => {}
        }
    }
}
