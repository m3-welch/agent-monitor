//! agent-monitor: a herdr plugin pane that shows agent and subagent activity.

use agent_monitor::{
    app::{self, App},
    context::HerdrContext,
    dump, herdr,
    monitor::{self, DataRoots, Monitor, Snapshot, Source},
    prefs, ui,
};
use anyhow::Result;
use clap::{Parser, Subcommand};
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::time::{Duration, Instant};

/// How often log files and herdr are re-read without a herdr event.
const TICK: Duration = Duration::from_millis(500);
/// Redraw at least this often so elapsed times keep counting.
const CLOCK: Duration = Duration::from_secs(1);
/// How long a footer message stays.
const FLASH: Duration = Duration::from_secs(3);

#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Print the herdr context this process received as JSON and exit.
    #[arg(long)]
    print_context: bool,

    /// Don't use herdr; show recently active sessions found on disk.
    #[arg(long, global = true)]
    standalone: bool,

    /// Standalone mode: include sessions modified within this many minutes.
    #[arg(long, global = true, default_value_t = 60)]
    within_mins: u64,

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
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    let ctx = HerdrContext::from_env();

    if args.print_context {
        println!("{}", serde_json::to_string_pretty(&ctx)?);
        return Ok(());
    }

    let m = make_monitor(&ctx, args.standalone, args.within_mins);
    match args.command {
        Some(Command::Dump { json, watch }) => run_dump(m, json, watch),
        None => {
            let herdr = herdr::socket_path()
                .filter(|_| !args.standalone)
                .map(herdr::Client::new);
            run_tui(m, &ctx, herdr)
        }
    }
}

/// herdr if a socket is available (unless `standalone`), else scan mode.
fn make_monitor(ctx: &HerdrContext, standalone: bool, within_mins: u64) -> Monitor {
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

fn run_dump(mut m: Monitor, json: bool, watch: bool) -> Result<()> {
    let print = |snap: &Snapshot| -> Result<()> {
        if json {
            println!("{}", serde_json::to_string_pretty(snap)?);
        } else {
            print!("{}", dump::text(snap));
        }
        Ok(())
    };
    if !watch {
        m.refresh();
        return print(&m.snapshot());
    }
    for (i, snap) in monitor::spawn_worker(m, TICK).iter().enumerate() {
        if i > 0 && !json {
            println!("\n────────");
        }
        print(&snap)?;
    }
    Ok(())
}

fn run_tui(m: Monitor, ctx: &HerdrContext, herdr: Option<herdr::Client>) -> Result<()> {
    let prefs_path = ctx.state_dir.as_deref().map(prefs::file);
    let prefs = prefs_path.as_deref().map(prefs::load).unwrap_or_default();
    let mut app = App::new(ctx.focused_pane_id().map(String::from), prefs.hide_done);
    let snapshots = monitor::spawn_worker(m, TICK);

    // ratatui::init installs a panic hook that restores the terminal.
    let mut terminal = ratatui::init();
    let result = tui_loop(&mut terminal, &mut app, &snapshots, herdr.as_ref());
    ratatui::restore();

    if let Some(p) = prefs_path {
        prefs::save(
            &p,
            &prefs::Prefs {
                hide_done: app.hide_done,
            },
        );
    }
    result
}

fn tui_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    snapshots: &std::sync::mpsc::Receiver<Snapshot>,
    herdr: Option<&herdr::Client>,
) -> Result<()> {
    let mut snap = Snapshot {
        source: "starting".into(),
        herdr_error: None,
        roots: Vec::new(),
    };
    let mut dirty = true;
    let mut last_draw = Instant::now();
    let mut flash_since: Option<Instant> = None;
    while !app.quit {
        for e in app.effects.drain(..) {
            match e {
                app::Effect::FocusPane(pane) => {
                    let res = match herdr {
                        Some(c) => c
                            .request("agent.focus", serde_json::json!({ "target": pane }))
                            .map(|_| ()),
                        None => Err(anyhow::anyhow!("not connected to herdr")),
                    };
                    if let Err(err) = res {
                        app.flash = Some(format!("couldn't focus {pane}: {err}"));
                    }
                }
            }
            dirty = true;
        }
        // Footer messages last a few seconds.
        match (&app.flash, flash_since) {
            (Some(_), None) => flash_since = Some(Instant::now()),
            (Some(_), Some(t)) if t.elapsed() >= FLASH => {
                app.flash = None;
                flash_since = None;
                dirty = true;
            }
            (None, Some(_)) => flash_since = None,
            _ => {}
        }
        // Newest snapshot wins; older ones are skipped.
        while let Ok(s) = snapshots.try_recv() {
            snap = s;
            app.reconcile(&snap);
            dirty = true;
        }
        if dirty || last_draw.elapsed() >= CLOCK {
            // The area is re-read every frame, so a resize just means a redraw.
            // The tier is decided here (with hysteresis) and kept for next time.
            let size = terminal.size()?;
            app.tier = Some(ui::layout::tier(size.width, size.height, app.tier));
            let ctx = ui::RenderCtx::local();
            terminal.draw(|f| ui::render(f, &snap, app, &ctx))?;
            dirty = false;
            last_draw = Instant::now();
        }
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if let Some(a) = app::action_for(key, app.mode()) {
                        app.apply(a, &snap);
                        dirty = true;
                    }
                }
                Event::Resize(..) => dirty = true,
                _ => {}
            }
        }
    }
    Ok(())
}
