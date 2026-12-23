//! The git view.

use super::*;

/// `git` with a fixed identity (tests).
fn g(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "protocol.file.allow=always", "-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// A library repository (tags v1, v2; a develop branch) and a project using
/// it as a submodule at `proj/libs/lib`, following develop.
fn git_fixture(name: &str) -> (PathBuf, PathBuf) {
    let base = temp().join(format!("blox-git-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let lib = base.join("lib");
    let top = base.join("top");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&top).unwrap();
    g(&lib, &["init", "-q"]);
    std::fs::write(lib.join("a.vhd"), "-- 1\n").unwrap();
    g(&lib, &["add", "."]);
    g(&lib, &["commit", "-qm", "lib one"]);
    g(&lib, &["tag", "v1"]);
    std::fs::write(lib.join("a.vhd"), "-- 2\n").unwrap();
    g(&lib, &["commit", "-qam", "lib two"]);
    g(&lib, &["tag", "v2"]);
    g(&lib, &["branch", "develop"]);
    g(&top, &["init", "-q"]);
    std::fs::create_dir_all(top.join("proj")).unwrap();
    std::fs::write(top.join("proj/top.vhd"), "-- top\n").unwrap();
    g(&top, &["add", "."]);
    g(&top, &["commit", "-qm", "project"]);
    g(&top, &["submodule", "add", "-q", "-b", "develop", lib.to_str().unwrap(), "proj/libs/lib"]);
    g(&top, &["commit", "-qm", "add lib"]);
    (top, lib)
}

#[test]
fn git_status_submodules_log_branches() {
    let (top, _lib) = git_fixture("backend");
    let sub = top.join("proj/libs/lib");
    // status: a modified, a staged, an untracked file
    std::fs::write(top.join("proj/top.vhd"), "-- top changed\n").unwrap();
    std::fs::write(top.join("proj/new.vhd"), "-- new\n").unwrap();
    std::fs::write(top.join("proj/staged.vhd"), "x\n").unwrap();
    g(&top, &["add", "proj/staged.vhd"]);
    let st = crate::git::status(&top).unwrap();
    assert_eq!(st.head.branch.as_deref(), Some("main"));
    let area = |p: &str| st.changes.iter().find(|c| c.path == p).map(|c| c.areas()).unwrap_or_default();
    assert_eq!(area("proj/top.vhd"), vec![crate::git::Area::Unstaged]);
    assert_eq!(area("proj/new.vhd"), vec![crate::git::Area::Untracked]);
    assert_eq!(area("proj/staged.vhd"), vec![crate::git::Area::Staged]);
    assert!(crate::git::diff(&top, st.changes.iter().find(|c| c.path == "proj/top.vhd").unwrap(), false).contains("+-- top changed"));
    // the submodule: on develop (v2), as recorded
    let s = crate::git::submodules(&top).unwrap();
    assert_eq!(s.len(), 1);
    let m = &s[0];
    assert_eq!((m.path.as_str(), m.branch_cfg.as_deref(), m.inited), ("proj/libs/lib", Some("develop"), true));
    assert_eq!(m.tags, vec!["v2".to_string()]);
    assert!(!m.moved() && m.dirty == 0);
    // check out v1 in it: detached, moved against the record
    g(&sub, &["checkout", "-q", "v1"]);
    std::fs::write(sub.join("b.vhd"), "-- dirty\n").unwrap();
    let m = crate::git::submodules(&top).unwrap().remove(0);
    assert_eq!(m.branch, None);
    assert!(m.moved() && m.dirty == 1 && m.tags == vec!["v1".to_string()], "{m:?}");
    assert!(m.contained_in.iter().any(|b| b == "develop" || b == "main"), "{:?}", m.contained_in);
    let st = crate::git::status(&top).unwrap();
    let c = st.changes.iter().find(|c| c.path == "proj/libs/lib").expect("the submodule changed");
    assert_eq!(c.sub, Some((true, false, true)));
    // log and branches
    let l = crate::git::log(&top, 10, None).unwrap();
    assert_eq!(l.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), vec!["add lib", "project"]);
    assert!(l[0].refs.contains("HEAD -> main"), "{}", l[0].refs);
    let b = crate::git::branches(&sub).unwrap();
    assert!(b.iter().any(|x| x.name == "develop" && !x.remote));
}

#[test]
fn git_view_stage_commit_submodules_branches() {
    use crate::app::gitview::Tab;
    let (top, _lib) = git_fixture("view");
    std::fs::write(top.join("proj/top.vhd"), "-- top changed\n").unwrap();
    std::fs::write(top.join("proj/scratch.vhd"), "-- throw away\n").unwrap();
    let mut app = App::new(Some(top.join("proj/top.vhd").display().to_string()));
    // git commits need an identity in this test's environment
    g(&top, &["config", "user.name", "t"]);
    g(&top, &["config", "user.email", "t@t"]);
    cmd(&mut app, "git");
    let v = app.git.as_ref().expect("the git view");
    assert_eq!(v.project, "proj");
    assert_eq!(v.rows.len(), 2, "{:?}", v.status.changes);
    let s = screen(&mut app, 200, 40);
    assert!(s.contains("⎇ git · top · main") && s.contains("changes (1)") && s.contains("untracked (1)"), "{s}");
    assert!(s.contains("+-- top changed"), "the diff on the right: {s}");
    // the untracked file: d, then y deletes it
    let pos = |app: &App, p: &str| app.git.as_ref().unwrap().rows.iter().position(|(_, i)| app.git.as_ref().unwrap().status.changes[*i].path == p).unwrap();
    let i = pos(&app, "proj/scratch.vhd");
    app.git.as_mut().unwrap().sel[0] = i;
    key(&mut app, KeyCode::Char('d'));
    key(&mut app, KeyCode::Char('y'));
    assert!(!top.join("proj/scratch.vhd").exists());
    // stage, commit with a message
    app.git.as_mut().unwrap().sel[0] = pos(&app, "proj/top.vhd");
    key(&mut app, KeyCode::Char('s'));
    assert_eq!(app.git.as_ref().unwrap().rows[0].0, crate::git::Area::Staged);
    key(&mut app, KeyCode::Char('c'));
    typ(&mut app, "change the top");
    key(&mut app, KeyCode::Enter);
    let v = app.git.as_ref().unwrap();
    assert!(v.rows.is_empty(), "{:?}", app.msg);
    assert_eq!(v.log[0].subject, "change the top");
    // the submodule: on develop (v2), as recorded
    key(&mut app, KeyCode::Char('2'));
    assert_eq!(app.git.as_ref().unwrap().tab, Tab::Submodules);
    let s = screen(&mut app, 200, 40);
    assert!(s.contains("libs/lib") && s.contains("develop v2 ✓") && !s.contains("⚠"), "{s}");
    assert!(s.contains("(.gitmodules: develop)"), "the details: {s}");
    // c: a branch or a tag of it; v1 checked out, then a: recorded in the parent; commit
    key(&mut app, KeyCode::Char('c'));
    let pk = app.picker.as_ref().expect("branches and tags");
    let act = pk.items.iter().find(|i| i.label == "v1").map(|i| i.act.clone()).expect("tag v1");
    app.picker = None;
    let crate::app::picker::PickAct::Cmd(c) = act else { panic!("a command") };
    cmd(&mut app, &c);
    let m = &app.git.as_ref().unwrap().subs[0];
    assert!(m.moved() && m.tags == vec!["v1".to_string()], "{m:?}");
    let s = screen(&mut app, 200, 40);
    assert!(s.contains("≠ recorded") && s.contains("⚠1"), "{s}");
    key(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('1'));
    let v = app.git.as_ref().unwrap();
    assert!(v.rows.iter().any(|(a, i)| *a == crate::git::Area::Staged && v.status.changes[*i].path == "proj/libs/lib"), "{:?}", v.status.changes);
    key(&mut app, KeyCode::Char('c'));
    typ(&mut app, "lib to v1");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char('2'));
    let m = &app.git.as_ref().unwrap().subs[0];
    assert!(!m.moved(), "recorded: {m:?}");
    // Enter: the submodule's own repository; q back to the parent
    key(&mut app, KeyCode::Enter);
    let v = app.git.as_ref().unwrap();
    assert_eq!(v.stack.len(), 2);
    assert!(v.status.head.branch.is_none(), "detached at v1");
    let s = screen(&mut app, 200, 40);
    assert!(s.contains("top › proj/libs/lib"), "{s}");
    key(&mut app, KeyCode::Char('q'));
    assert_eq!(app.git.as_ref().unwrap().stack.len(), 1);
    // branches: a new one
    key(&mut app, KeyCode::Char('4'));
    key(&mut app, KeyCode::Char('n'));
    typ(&mut app, "feature");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.git.as_ref().unwrap().status.head.branch.as_deref(), Some("feature"));
    // a remote operation is a task
    key(&mut app, KeyCode::Char('f'));
    assert!(app.tasks.list.last().map(|t| t.cmd.starts_with("git fetch")).unwrap_or(false));
    app.tasks.stop();
    // : still opens the command line; q closes
    key(&mut app, KeyCode::Char(':'));
    assert_eq!(app.mode, crate::app::Mode::Command);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('q'));
    assert!(app.git.is_none());
}

#[test]
fn git_takes_names_with_spaces_and_stars_as_they_are() {
    let (top, lib) = git_fixture("names");
    g(&top, &["submodule", "add", "-q", lib.to_str().unwrap(), "proj/libs/my lib"]);
    g(&top, &["commit", "-qm", "another"]);
    for f in ["a*.vhd", "ab.vhd"] {
        std::fs::write(top.join("proj").join(f), "-- new\n").unwrap();
    }
    let mut app = App::new(Some(top.join("proj/top.vhd").display().to_string()));
    cmd(&mut app, "git");
    // `s` on `a*.vhd` stages that file, not all it matches
    let v = app.git.as_mut().unwrap();
    v.sel[0] = v.rows.iter().position(|(_, i)| v.status.changes[*i].path == "proj/a*.vhd").unwrap();
    key(&mut app, KeyCode::Char('s'));
    let s = g(&top, &["status", "--porcelain"]);
    assert!(s.contains("A  proj/a*.vhd") && s.contains("?? proj/ab.vhd"), "{s}");
    // a tag checked out in a submodule whose path has a space
    key(&mut app, KeyCode::Char('2'));
    let v = app.git.as_mut().unwrap();
    v.sel[1] = v.subs.iter().position(|m| m.path == "proj/libs/my lib").unwrap();
    key(&mut app, KeyCode::Char('c'));
    let act = app.picker.take().unwrap().items.into_iter().find(|i| i.label == "v1").unwrap().act;
    let crate::app::picker::PickAct::Cmd(c) = act else { panic!("a command") };
    cmd(&mut app, &c);
    assert_eq!(std::fs::read_to_string(top.join("proj/libs/my lib/a.vhd")).unwrap(), "-- 1\n", "{:?}", app.msg);
}
