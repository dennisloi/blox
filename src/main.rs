//! blox: a terminal IDE for VHDL, edited as blocks (command line and main loop).

#[macro_use]
mod log;
// what an addon adds: nothing, or the addon this blox is built with (build.rs)
#[cfg(not(blox_addon))]
mod addon;
#[cfg(blox_addon)]
include!(concat!(env!("OUT_DIR"), "/addon_mod.rs"));
mod addons;
mod analysis;
mod app;
mod board;
mod boardcfg;
mod changes;
mod check;
mod clipboard;
mod clocks;
mod cross;
mod compile;
mod constraints;
mod cstcheck;
mod design;
mod device;
mod diagram;
mod doc;
mod docs;
mod doxy;
mod drivers;
mod fsm;
mod expr;
mod extract;
mod git;
mod highlight;
mod import;
mod inline;
mod lang;
mod lint;
mod live;
mod nextpnr;
mod order;
mod project;
mod results;
mod scan;
mod signature;
mod sim;
mod snippets;
mod tasks;
mod template;
mod testbench;
mod ui;
mod values;
mod vhdfile;
mod vsg;
mod warnings;
mod wave;
mod why;
mod widths;
mod workspace;
#[cfg(test)]
mod tests;

use app::{App, Mode};
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event};
use ratatui::crossterm::execute;
use std::io::{self, stdout};
use std::time::Duration;

/// `0.2.0-alpha (3b8b66f, built 2026-11-20 10:12)`
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (", env!("BLOX_GIT"), ", built ", env!("BLOX_BUILT"), ")");

/// The same and ` with net 1a2b3c4`: the addons it was built with.
pub fn version() -> String {
    let with: Vec<String> = addons::WITH.iter().map(|(name, _, commit)| format!("{name} {commit}")).collect();
    format!("{VERSION}{}{}", if with.is_empty() { "" } else { " with " }, with.join(", "))
}

fn main() -> io::Result<()> {
    // the path, before `cargo build` replaces the file (then /proc/self/exe
    // names the old, deleted one)
    let exe = std::env::current_exe().ok();
    let arg = std::env::args().nth(1);
    if matches!(arg.as_deref(), Some("-V" | "--version")) {
        println!("blox {}", version());
        return Ok(());
    }
    if matches!(arg.as_deref(), Some("-h" | "--help")) {
        println!(
            "usage: blox [file.vhd | file.lpf | file.ldc | project folder]\n\
             \x20      blox --check <files or directories>   import / save round trip (VHDL, LPF, LDC)\n\
             \x20      blox --lint <files or project folders> widths, drivers, latches...; constraints against the project\n\
             \x20      blox --changes [rev | rev..rev] [folder] what changed in the design since then, in blocks\n\
             \x20      blox --project [folder]                what blox reads from the project, and its problems\n\
             \x20      blox --regen <file.vhd>                what saving the file would write\n\
             \x20      blox --testbench <file.vhd>            a testbench of each entity in the file\n\
             \x20      blox --version\n\
             in blox: ? or :help the keys, :keys every key and command, :doc the documentation"
        );
        return Ok(());
    }
    let rest: Vec<String> = std::env::args().skip(2).collect();
    if let Some(code) = addons::all().find_map(|a| a.start(arg.as_deref(), &rest)).or_else(|| addon::start(arg.as_deref(), &rest)) {
        std::process::exit(code);
    }
    if arg.as_deref() == Some("--doc-keys") {
        print!("{}", app::leader::reference_md());
        return Ok(());
    }
    if arg.as_deref() == Some("--regen") {
        for f in std::env::args().skip(2) {
            print!("{}", check::regenerate(std::path::Path::new(&f)).unwrap_or_default());
        }
        return Ok(());
    }
    if arg.as_deref() == Some("--testbench") {
        for f in std::env::args().skip(2) {
            testbench::of_file(std::path::Path::new(&f)).iter().for_each(|t| print!("{t}"));
        }
        return Ok(());
    }
    if arg.as_deref() == Some("--project") {
        let dir = std::env::args().nth(2).unwrap_or_else(|| ".".into());
        match project::find_root(std::path::Path::new(&dir)) {
            Some(root) => {
                let p = project::Project::load(&root);
                println!("{}\nroot {}", p.summary(), p.root.display());
                println!("lpf {:?}\nldc {:?}\ntop file {:?}", p.lpf.as_ref().map(|f| p.rel_path(f)), p.ldc.as_ref().map(|f| p.rel_path(f)), p.top_file().map(|f| p.rel_path(&f)));
                addon::project_lines(&p).into_iter().chain(addons::all().flat_map(|a| a.project_lines(&p))).for_each(|l| println!("{l}"));
                for (n, c) in &p.tasks {
                    println!("task {n}: {c}");
                }
                for pr in &p.problems {
                    println!("{:?}: {}", pr.sev, pr.msg);
                }
            }
            None => println!("no project at or above {dir}"),
        }
        return Ok(());
    }
    if arg.as_deref() == Some("--lint") {
        let rest: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(lint::run(&rest));
    }
    if arg.as_deref() == Some("--changes") {
        std::process::exit(app::changes::run(&rest));
    }
    if arg.as_deref() == Some("--check") {
        let rest: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(check::run(&rest));
    }
    log_info!("start", "blox {VERSION}, pid {}, file {:?}, log level {}", std::process::id(), arg, log::filter().spec());
    let mut terminal = ratatui::init();
    // in place of ratatui's, which gives the terminal back whatever thread panics
    log::install_panic_hook(give_back_terminal);
    let _ = execute!(stdout(), EnableBracketedPaste, EnableMouseCapture);
    let mut app = App::new(arg);
    app.restore_after_reload();
    app.offer_recovered();
    // a crash (the hook has given the terminal back and logged it): what is
    // not saved is kept, then it ends as a crash does
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut terminal, &mut app))).unwrap_or_else(|crash| {
        let n = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.keep_unsaved())).unwrap_or(0);
        if n > 0 {
            eprintln!("blox: {n} unsaved buffer(s) kept: the next blox offers them");
        }
        std::panic::resume_unwind(crash)
    });
    give_back_terminal();
    if res.is_ok() {
        app.forget_unsaved();
    } else {
        app.keep_unsaved();
    }
    match &res {
        Ok(()) => log_info!("start", "quit{}", if app.reload.is_some() { " (reload)" } else { "" }),
        Err(e) => log_error!("start", "ended: {e}"),
    }
    addon::end();
    app::listedit::clean_lists();
    if let (Ok(()), Some(args)) = (&res, app.reload.take()) {
        reexec(exe, args);
    }
    res
}

/// The terminal as it was before blox.
fn give_back_terminal() {
    let _ = execute!(stdout(), DisableBracketedPaste, DisableMouseCapture, SetCursorStyle::DefaultUserShape);
    ratatui::restore();
}

/// `␣R`: replace this process with the binary on disk (the new build).
fn reexec(exe: Option<std::path::PathBuf>, args: Vec<String>) {
    use std::os::unix::process::CommandExt;
    let exe = exe.map(|p| {
        // already replaced before we got its path
        let s = p.to_string_lossy();
        s.strip_suffix(" (deleted)").map(std::path::PathBuf::from).unwrap_or(p.clone())
    });
    let Some(exe) = exe else {
        eprintln!("blox: reload: where is the binary?");
        return;
    };
    let err = std::process::Command::new(&exe).args(args).exec();
    eprintln!("blox: reload {}: {err}", exe.display());
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> io::Result<()> {
    let mut redraw = true;
    let mut shape = None;
    loop {
        if redraw {
            terminal.draw(|f| ui::draw(f, app))?;
            let want = app.mode;
            if shape != Some(want) {
                let style = match want {
                    Mode::Insert | Mode::Command | Mode::Search => SetCursorStyle::SteadyBar,
                    Mode::Normal | Mode::Visual | Mode::VisualChar => SetCursorStyle::SteadyBlock,
                };
                let _ = execute!(stdout(), style);
                shape = Some(want);
            }
            redraw = false;
        }
        if event::poll(Duration::from_millis(16))? {
            // drain everything that is queued before drawing again
            loop {
                match event::read()? {
                    Event::Key(k) => app.on_key(k),
                    Event::Paste(s) => app.on_paste(&s),
                    Event::Mouse(m) => app.on_mouse(m),
                    _ => {}
                }
                redraw = true;
                if app.quit || !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
        if app.poll_background() {
            redraw = true;
        }
        if app.quit {
            return Ok(());
        }
    }
}
