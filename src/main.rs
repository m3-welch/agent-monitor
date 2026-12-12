//! agent-monitor: a herdr plugin pane that shows agent and subagent activity.
//!
//! M0 scaffold: a resize-aware placeholder screen that proves the plugin pane
//! launches inside herdr and receives herdr's runtime context. The real
//! dashboard arrives in M1/M2 (see docs/plan/).

mod context;
mod placeholder;

use anyhow::Result;
use clap::Parser;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Print the herdr context this process received as JSON and exit.
    #[arg(long)]
    print_context: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let ctx = context::HerdrContext::from_env();

    if args.print_context {
        println!("{}", serde_json::to_string_pretty(&ctx)?);
        return Ok(());
    }

    // ratatui::init installs a panic hook that restores the terminal.
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &ctx);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal, ctx: &context::HerdrContext) -> Result<()> {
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
            // Redraw on resize (and ignore other events) via the loop.
            _ => {}
        }
    }
}
