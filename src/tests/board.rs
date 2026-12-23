//! The interfaces to the board.

use super::*;

#[test]
fn board_setup_file() {
    let root = fixture("boardcfg");
    // a new project: nothing set, programming says where to set it up
    let p = crate::project::Project::load(&root);
    assert!(p.board.jtag_in_use().is_none() && p.board.serial_in_use().is_none());
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "program detect");
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains(":board setup")), "{:?}", app.msg);
    assert!(app.tasks.list.is_empty());
    set_board(&root, "jtag_in_use = \"evn\"\n\n[[jtag]]\nname = \"evn\"\ncable = \"ft2232\"\nfrequency = \"6000000\"\nmemory = \"flash\"\n");
    let p = crate::project::Project::load(&root);
    let j = p.board.jtag_in_use().unwrap();
    assert_eq!(j.cable_args(), "-c ft2232 --freq 6000000");
    assert!(j.flash());
    // a broken board.toml is a problem, and nothing is set
    set_board(&root, "jtag = 3\n");
    let p = crate::project::Project::load(&root);
    assert!(p.board.jtag.is_empty() && p.problems.iter().any(|x| x.msg.contains("board.toml")));
}

#[test]
fn board_addon() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture("board");
    let cfg = root.join(".blox/project.toml");
    // both: JTAG programming and a serial interface with its addon
    set_board(&root, "jtag_in_use = \"cable\"\nserial_in_use = \"fake card\"\n\n[[jtag]]\nname = \"cable\"\ncable = \"ft2232\"\n\n[[serial]]\nname = \"fake card\"\nport = \"/dev/null\"\naddon = \"fake\"\n\n[serial.settings]\nmode = \"fast\"\n");
    // an addon outside blox: describe + actions that print what they got
    let exe = root.join(".blox/addons/blox-board-fake");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(
        &exe,
        "#!/bin/sh\ncase \"$1\" in\n describe) echo '{\"name\":\"Fake\",\"actions\":[{\"name\":\"program\",\"help\":\"flash it\",\"bitstream\":true},{\"name\":\"reboot\",\"help\":\"restart\"},{\"name\":\"sh\",\"help\":\"a command\",\"args\":\"<cmd>\"},{\"name\":\"config-read\",\"hidden\":true}]}' ;;\n *) echo \"did $* port=$BLOX_ADDON_PORT baud=$BLOX_ADDON_BAUD mode=$BLOX_ADDON_MODE bit=$BLOX_BITSTREAM\" ;;\nesac\n",
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let p = crate::project::Project::load(&root);
    assert_eq!(p.board.jtag_in_use().unwrap().cable_args(), "-c ft2232", "the JTAG interface stays the programmer");
    assert_eq!(crate::board::find(&p).unwrap(), exe);
    assert!(crate::board::installed(&root).contains(&"fake".to_string()));
    let a = crate::board::describe(&exe).unwrap();
    assert_eq!(a.name, "Fake");
    assert!(a.action("program").unwrap().bitstream);
    let mut app = App::new(Some(cfg.display().to_string()));
    let wait = |app: &mut App| {
        let t0 = std::time::Instant::now();
        while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
            app.poll_background();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        app.poll_background();
    };
    // the picker lists the addon's actions
    cmd(&mut app, "board");
    let pk = app.picker.as_ref().expect("board picker");
    assert!(pk.items.iter().any(|i| i.label == "reboot"));
    assert!(!pk.items.iter().any(|i| i.label == "config-read"), "hidden: blox runs it itself");
    app.picker = None;
    // no bitstream yet: the addon's program is refused, reboot runs with the settings
    cmd(&mut app, "board program");
    assert!(app.tasks.list.is_empty(), "program without a bitstream");
    cmd(&mut app, "board reboot");
    wait(&mut app);
    let t = app.tasks.list.last().unwrap();
    assert_eq!(t.status, Some(0));
    assert!(t.lines.iter().any(|l| l.contains("did reboot port=/dev/null baud=115200 mode=fast bit=")), "{:?}", t.lines);
    cmd(&mut app, "board sh ls /");
    wait(&mut app);
    assert!(app.tasks.list.last().unwrap().lines.iter().any(|l| l.contains("did sh ls /")));
    let bit = p.bitstream.clone().unwrap();
    std::fs::create_dir_all(bit.parent().unwrap()).unwrap();
    std::fs::write(&bit, b"\xff\x00").unwrap();
    cmd(&mut app, "board program");
    // it writes the card: asked first, and n does nothing
    let n = app.tasks.list.len();
    assert!(render(&mut app).contains("program the card?"));
    key(&mut app, KeyCode::Char('n'));
    assert!(app.ask.is_none() && app.tasks.list.len() == n);
    cmd(&mut app, "board program");
    key(&mut app, KeyCode::Char('y'));
    wait(&mut app);
    let t = app.tasks.list.last().unwrap();
    assert!(t.lines.iter().any(|l| l.contains("did program") && l.contains("build/top.bit")), "{:?}", t.lines);
    cmd(&mut app, "board nope");
    assert_eq!(app.tasks.list.len(), 3);
    // the built-in :program is still openFPGALoader's, not the addon's (not
    // run here: a cable may be plugged in)
    let s = app.program_spec(None).unwrap();
    assert!(s.cmd.starts_with("openFPGALoader -c ft2232 ") && s.cmd.ends_with("build/top.bit"), "{}", s.cmd);
    // no serial interface in use: :board opens the board setup
    set_board(&root, "");
    cmd(&mut app, "project reload");
    cmd(&mut app, "board");
    assert!(app.board_view.is_some());
}

#[test]
fn board_view_setup() {
    use std::os::unix::fs::PermissionsExt;
    let root = fixture("boardview");
    let exe = root.join(".blox/addons/blox-board-demo");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, "#!/bin/sh\necho '{\"name\":\"Demo\",\"actions\":[{\"name\":\"detect\",\"help\":\"find it\"}]}'\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let saved = || crate::boardcfg::load(&root).0;
    cmd(&mut app, "board setup");
    assert!(app.board_view.is_some());
    let s = screen(&mut app, 150, 40);
    for want in ["board interfaces", "JTAG", "Serial", "Nothing set up yet"] {
        assert!(s.contains(want), "{want}:\n{s}");
    }
    // what a scan offers, picked: a cable (the first one: in use)
    cmd(&mut app, "board add jtag |0403:6010|USB cable");
    let c = saved();
    let j = c.jtag_in_use().expect("the first one is in use");
    assert_eq!((j.name.as_str(), j.cable.as_str()), ("USB cable on this machine", "ft2232"));
    // its form is open: go to a field, type into it
    assert!(app.board_view.as_ref().unwrap().form.is_some());
    let names: Vec<&str> = crate::app::boardview::fields(crate::app::boardview::Sec::Jtag).iter().map(|f| f.0).collect();
    let at = |app: &mut App, field: &str| {
        let want = names.iter().position(|f| *f == field).unwrap();
        for _ in 0..names.len() {
            let now = app.board_view.as_ref().unwrap().form.as_ref().unwrap().field;
            match now.cmp(&want) {
                std::cmp::Ordering::Less => key(app, KeyCode::Char('j')),
                std::cmp::Ordering::Greater => key(app, KeyCode::Char('k')),
                std::cmp::Ordering::Equal => break,
            }
        }
    };
    at(&mut app, "frequency");
    typ(&mut app, "\n6000000\n");
    assert_eq!(saved().jtag[0].frequency, "6000000");
    // memory: Enter cycles
    at(&mut app, "memory");
    key(&mut app, KeyCode::Enter);
    assert!(saved().jtag[0].flash());
    key(&mut app, KeyCode::Enter);
    assert!(!saved().jtag[0].flash());
    // renamed: still in use
    at(&mut app, "name");
    key(&mut app, KeyCode::Enter);
    app.board_view.as_mut().unwrap().input.as_mut().unwrap().text.clear();
    typ(&mut app, "bench cable\n");
    assert_eq!(saved().jtag_in_use, "bench cable");
    key(&mut app, KeyCode::Esc);
    assert!(app.board_view.as_ref().unwrap().form.is_none());
    // a serial port: the addon guessed from the product (Demo board → demo)
    cmd(&mut app, "board add serial |1209:0001|Demo board");
    let c = saved();
    let s = c.serial_in_use().unwrap();
    assert_eq!((s.port.as_str(), s.addon.as_str()), ("usb:1209:0001", "demo"));
    key(&mut app, KeyCode::Esc);
    // a second cable: not in use until Enter on it
    cmd(&mut app, "board add jtag |0403:6014|Other cable");
    key(&mut app, KeyCode::Esc);
    let c = saved();
    assert_eq!(c.jtag_in_use, "bench cable");
    assert_eq!(c.jtag[1].cable, "ft232");
    let rows = crate::app::boardview::rows(app.ws.project.as_ref().unwrap());
    let second = rows.iter().position(|x| *x == crate::app::boardview::Row::Jtag(1)).unwrap();
    app.board_view.as_mut().unwrap().sel = second;
    key(&mut app, KeyCode::Enter);
    assert_eq!(saved().jtag_in_use, "Other cable on this machine");
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("● Other cable on this machine") && s.contains("○ bench cable"), "{s}");
    // x: none in use · d: deleted
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(saved().jtag_in_use, "");
    key(&mut app, KeyCode::Char('d'));
    assert_eq!(saved().jtag.len(), 1);
    key(&mut app, KeyCode::Char('q'));
    assert!(app.board_view.is_none());
}

/// A card here: its tty now, and who it is (the addon follows it by that).
#[test]
fn a_usb_port_is_found_and_followed() {
    let root = fixture("usbport");
    set_board(&root, "serial_in_use = \"card\"\n\n[[serial]]\nname = \"card\"\nport = \"usb:1209:0001:A1B2\"\naddon = \"fake\"\n");
    let app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let s = app.board_spec(std::path::Path::new("/x/blox-board-fake"), "reboot", None).unwrap();
    let env = |k: &str| s.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    assert_eq!(env("BLOX_ADDON_PORT_USB").as_deref(), Some("usb:1209:0001:A1B2"), "{:?}", s.env);
    assert!(env("BLOX_ADDON_PORT").is_some());
}

#[test]
fn board_actions_after_a_build_keep_a_short_title() {
    let mut t = crate::tasks::Tasks::default();
    let spec = |name: &str, kind| crate::tasks::Spec { name: name.into(), kind, cmd: "true".into(), cwd: temp(), env: vec![], before: None, then: None };
    let id = t.spawn(spec("build", crate::tasks::Kind::Build));
    let t0 = std::time::Instant::now();
    while t.list[id].running && t0.elapsed().as_secs() < 5 {
        t.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for a in ["card program", "card status", "card reboot"] {
        let j = t.spawn(spec(a, crate::tasks::Kind::Program));
        assert_eq!(j, id, "on in the build's log");
        let t0 = std::time::Instant::now();
        while t.list[id].running && t0.elapsed().as_secs() < 5 {
            t.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    assert_eq!(t.list[id].name, "card reboot", "the action running, not the build");
}

/// A project with a card on `/dev/null`, a JTAG cable with a note about its
/// plug, and a bitstream.
fn card_app(name: &str) -> (App, PathBuf) {
    let root = fixture(name);
    set_board(&root, "jtag_in_use = \"cable\"\nserial_in_use = \"card\"\n\n[[jtag]]\nname = \"cable\"\ncable = \"ft2232\"\nnote = \"P1 is the FPGA's, P2 looks the same\"\n\n[[serial]]\nname = \"card\"\nport = \"/dev/null\"\naddon = \"card\"\n");
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("build/top.bit"), b"\xff\x00").unwrap();
    (App::new(Some(root.join("src/top.vhd").display().to_string())), root)
}

/// (Never answered with yes: a cable may be plugged in where this runs.)
#[test]
fn programming_says_what_goes_where() {
    if crate::tasks::which("openFPGALoader").is_none() {
        return;
    }
    let (mut app, _root) = card_app("program-ask");
    cmd(&mut app, "program");
    let s = render(&mut app);
    for want in ["program the FPGA?", "demo · top.bit", "SRAM: until power-off", "cable · this machine · -c ft2232", "P1 is the FPGA's", "n no"] {
        assert!(s.contains(want), "{want}\n{s}");
    }
    // nothing else takes keys, a paste or the mouse meanwhile
    typ(&mut app, "ix:");
    app.on_paste("text");
    assert!(app.ask.is_some());
    typ(&mut app, "q");
    assert!(app.ask.is_none() && app.tasks.list.is_empty() && !app.quit, "q is no");
    cmd(&mut app, "program flash");
    assert!(render(&mut app).contains("the SPI flash: kept at power-up"));
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "build program");
    assert!(render(&mut app).contains("built first, then loaded if there are no errors"));
    key(&mut app, KeyCode::Char('n'));
    assert!(app.ask.is_none() && app.tasks.list.is_empty());
}

#[test]
fn a_scan_asks_about_a_plug_with_a_note() {
    let (mut app, _root) = card_app("scan-ask");
    let j = app.ws.project.as_ref().unwrap().board.jtag[0].clone();
    let go = || crate::app::program::Go::Detect("cable".into());
    assert!(!app.scan_allowed(&j, go()));
    let s = render(&mut app);
    assert!(s.contains("is the JTAG cable on the FPGA's connector?") && s.contains("P2 looks the same"), "{s}");
    key(&mut app, KeyCode::Esc);
    assert!(app.ask.is_none() && app.tasks.list.is_empty());
    // once a session is enough
    app.plug_ok.insert("cable".into());
    assert!(app.scan_allowed(&j, go()) && app.ask.is_none());
    // nothing to say about the plug: no question
    app.plug_ok.clear();
    assert!(app.scan_allowed(&crate::boardcfg::Jtag { note: String::new(), ..j }, go()));
}

#[test]
fn why_a_scan_finds_nothing() {
    let why = |t: &str| crate::tasks::no_fpga(t, None).join("\n");
    assert!(why("found 0 devices\nRaw IDCODE: 0xffffffff").contains("all ones"));
    assert!(why("Raw IDCODE:\n- 0 -> 0x00000000").contains("all zeros"));
    assert!(why("unable to open ftdi device: -3 (device not found)").contains("not plugged in"));
    assert!(crate::tasks::found_fpga(&["index 0:".into(), "\tidcode 0x81113043".into()]) && !crate::tasks::found_fpga(&["empty".into()]));
}

#[test]
fn a_port_is_set_up_once() {
    let (mut app, root) = card_app("port-once");
    cmd(&mut app, "board setup");
    cmd(&mut app, "board add serial |1209:0001:A1|Demo");
    app.board_view.as_mut().unwrap().form = None;
    let n = app.ws.project.as_ref().unwrap().board.serial.len();
    assert_eq!(n, 2);
    // the same card again: the one that is there is selected
    cmd(&mut app, "board add serial |1209:0001:A1|Demo");
    assert_eq!(app.ws.project.as_ref().unwrap().board.serial.len(), n);
    assert!(app.msg.as_ref().unwrap().0.contains("already here: Demo"), "{:?}", app.msg);
    // typed by hand on another interface: refused
    app.board_view.as_mut().unwrap().form = Some(crate::app::boardview::Form { sec: crate::app::boardview::Sec::Serial, idx: 0, field: crate::app::boardview::fields(crate::app::boardview::Sec::Serial).iter().position(|f| f.0 == "port").unwrap() });
    typ(&mut app, "\n");
    app.board_view.as_mut().unwrap().input.as_mut().unwrap().text = "usb:1209:0001:A1".to_string().into();
    typ(&mut app, "\n");
    assert!(app.msg.as_ref().unwrap().1 && app.msg.as_ref().unwrap().0.contains("is this port already"), "{:?}", app.msg);
    assert_eq!(app.ws.project.as_ref().unwrap().board.serial[0].port, "/dev/null");
    // a file that has one twice: said in the list
    set_board(&root, "[[serial]]\nname = \"a\"\nport = \"/dev/x\"\n\n[[serial]]\nname = \"b\"\nport = \"/dev/x\"\n");
    cmd(&mut app, "project reload");
    app.board_view.as_mut().unwrap().form = None;
    assert!(render(&mut app).contains("(the same port as a)"));
}

/// An interface on another machine, in a blox without the addon that reaches
/// it: never the cable that is plugged in here.
#[test]
#[cfg(not(blox_addon))]
fn a_board_on_another_machine_is_not_the_one_here() {
    if crate::addons::machines().is_some() {
        return;
    }
    let root = fixture("elsewhere");
    set_board(&root, "jtag_in_use = \"cable\"\nserial_in_use = \"port\"\nremotes = [\"lab-pc\"]\n\n[[jtag]]\nname = \"cable\"\ncable = \"ft2232\"\nhost = \"lab-pc\"\n\n[[serial]]\nname = \"port\"\nport = \"/dev/ttyACM0\"\nhost = \"lab-pc\"\n");
    let mut app = App::new(Some(root.display().to_string()));
    let j = app.jtag().expect("in use");
    assert_eq!(j.host(), "lab-pc");
    let cmd = crate::app::run::ofl_cmd(&j, "-c ft2232", None);
    let out = std::process::Command::new("bash").arg("-c").arg(&cmd).output().unwrap();
    assert!(!out.status.success() && !cmd.contains("openFPGALoader -c"), "{cmd}");
    assert!(!app.can_ofl(&j));
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains("lab-pc is another machine")), "{:?}", app.msg);
    app.detect("cable");
    assert!(app.tasks.list.is_empty());
    let sr = app.ws.project.as_ref().unwrap().board.serial[0].clone();
    let s = app.board_spec_for(&sr, Path::new("/x/blox-board-demo"), "status", None).unwrap();
    assert!(s.cmd.contains("exit 1") && !s.cmd.contains("blox-board-demo"), "{}", s.cmd);
    // kept in the file, and said in the setup
    app.board_change(|c| c.jtag_in_use.clear(), None);
    let text = std::fs::read_to_string(root.join(".blox/board.toml")).unwrap();
    assert!(text.matches("host = \"lab-pc\"").count() == 2 && text.contains("remotes = [\"lab-pc\"]"), "{text}");
    app.open_board_view();
    let s = screen(&mut app, 150, 30);
    assert!(s.contains("this blox has no addon that reaches it"), "{s}");
}
