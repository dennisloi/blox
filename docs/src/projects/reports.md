# Reports and reloading

* **`␣!`** (`:report [text]`) writes down a problem or a suggestion from
  inside blox. `␣!` keeps the screen as it is (drawn again without the
  menu), and opens the command line as `report `: type the text, Enter
  saves it (Esc or an empty line: nothing). Each report is a
  `<date>_<time>.md` with the text, the blox build (commit, date), the
  file and row, the mode, the open view (diagram, waveform…), the
  last message and the screen as text; a `.ans` next to it holds the same
  screen with its colours (`cat` it in a terminal). They go to
  `$BLOX_REPORTS`, else `reports/` in the blox sources the binary was built
  from (ignored by git: the screens show your projects), else
  `~/.local/share/blox/reports`. `:reports` lists them, newest first.
* **`␣R`** (`:reload`) reloads blox itself: every modified buffer is saved,
  then the binary is executed again (the one `cargo build` just wrote) on
  the same file, at the same line, with the explorer as it was.
* **`:debuglog`** (`:dlog`) opens blox's own log, at its end: what it ran
  (tasks, addons, git), with exit codes and times, the commands
  typed, the messages shown, the analyzer, and any panic with its
  backtrace. Each line has the time, the pid (several blox write to the
  same file), the level and a topic. The file is `$BLOX_LOG_FILE`, else
  `logs/blox.log` in the blox sources (ignored by git), else
  `~/.local/state/blox/blox.log`; past 4 MiB it becomes `blox.log.1`.
  What is written: `$BLOX_LOG` at start, else `info`; `:dlog debug`,
  `:dlog task=trace,addon=debug`, `:dlog off` change it while blox runs,
  `:dlog ?` shows it. Levels: `error warn info debug trace`. Topics: `start
  cmd msg file task addon git analysis key report panic`; `trace`
  adds every output line of tasks and addons, and every key. A report
  (`␣!`) carries the last 80 lines of the session.
