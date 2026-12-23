use super::*;

const BLOX: &str = "[package]\nname = \"blox\"\nversion = \"0.2.0\"\n\n[workspace]\nmembers = [\"xtask\"]\n\n[dependencies]\n# a comment\nserde_json = \"1\"\nregex = \"1\"\n\n[profile.release]\nlto = \"thin\"\n";

fn addon(text: &str, folder: &str) -> Addon {
    parse(text, folder).unwrap()
}

#[test]
fn the_dependencies_of_all_in_one_manifest() {
    let a = addon("name = \"acme\"\nvendor = true\n[dependencies]\nserde_json = { version = \"1\", features = [\"preserve_order\"] }\nusb = { git = \"https://x.invalid/usb\", rev = \"1\", optional = true }\n[features]\ndefault = [\"debug\"]\ndebug = [\"dep:usb\"]\n", "acme");
    let b = addon("name = \"net\"\n[dependencies]\nregex = \"1\"\nown = { path = \"crates/own\" }\n[features]\ndefault = [\"fast\"]\nfast = []\n", "../net");
    let t = manifest(BLOX, "..", &[a, b]).unwrap();
    let m: DocumentMut = t.parse().unwrap();
    assert!(t.starts_with("# written by") && t.contains("# a comment"), "{t}");
    let d = &m["dependencies"];
    assert_eq!(d["serde_json"]["features"][0].as_str(), Some("preserve_order"));
    assert_eq!(d["regex"].as_str(), Some("1"), "as it was");
    assert_eq!(d["usb"]["optional"].as_bool(), Some(true));
    assert_eq!(d["own"]["path"].as_str(), Some("../net/crates/own"), "from the package's folder");
    assert_eq!(m["features"]["default"].as_array().unwrap().len(), 2, "{t}");
    assert!(m["workspace"].as_table().unwrap().is_empty() && m["profile"]["release"]["lto"].as_str() == Some("thin"));
    assert_eq!(m["bin"][0]["path"].as_str(), Some("../src/main.rs"));
    assert_eq!(m["package"]["version"].as_str(), Some("0.2.0+addons"), "not the one of blox alone");
    assert_eq!(m["package"]["description"].as_str(), Some("blox with acme, net"));
}

#[test]
fn two_versions_are_said() {
    let a = addon("name = \"one\"\n[dependencies]\nusb = \"1\"\n", "one");
    let b = addon("name = \"two\"\n[dependencies]\nusb = \"2\"\n", "two");
    assert_eq!(manifest(BLOX, "..", &[a, b]).unwrap_err(), "one and two want usb in two versions: { version = \"1\" } and \"2\"");
    let c = addon("name = \"three\"\n[dependencies]\nregex = \"0.9\"\n", "three");
    assert!(manifest(BLOX, "..", &[c]).unwrap_err().starts_with("blox and three want regex"));
}

#[test]
fn which_go_together() {
    let all = || vec![addon("name = \"a\"\nneeds = [\"z\"]\n", "a"), addon("name = \"b\"\n", "b"), addon("name = \"z\"\nvendor = true\n", "z")];
    assert_eq!(names(&ordered(all()).unwrap()), "b, z, a", "after what it needs");
    assert_eq!(names(&ordered(picked(all(), Some(vec!["b"])).unwrap()).unwrap()), "b");
    assert_eq!(ordered(picked(all(), Some(vec!["a", "b"])).unwrap()).unwrap_err(), "a needs the addon z");
    assert!(picked(all(), Some(vec!["c"])).unwrap_err().starts_with("c is not in addons/"));
    let mut two = all();
    two.push(addon("name = \"y\"\nvendor = true\n", "y"));
    assert!(ordered(two).unwrap_err().contains("room for one"));
    let mut twice = all();
    twice.push(addon("name = \"b\"\n", "b2"));
    assert_eq!(ordered(twice).unwrap_err(), "two addons are called b: b and b2");
    assert!(ordered(vec![addon("name = \"p\"\nneeds = [\"q\"]\n", "p"), addon("name = \"q\"\nneeds = [\"p\"]\n", "q")]).unwrap_err().contains("need each other"));
}

#[test]
fn what_is_no_addon() {
    assert!(parse("name = \"My-Addon\"\n", "x").unwrap_err().contains("small letters"));
    assert!(parse("vendor = true\n", "x").unwrap_err().contains("small letters"), "no name");
    assert!(parse("name = \"a\"\ndependencis = 1\n", "x").unwrap_err().starts_with("dependencis: not one of"));
}

#[test]
fn the_build_script_and_paths() {
    let all = [addon("name = \"acme\"\nvendor = true\n", "acme"), addon("name = \"net\"\n", "../n")];
    let t = build_rs("..", "..", &all);
    assert!(t.contains("#[path = \"../build.rs\"]"), "{t}");
    assert!(t.contains("blox::build(&at(\"..\"), &at(\"..\"), Some((\"acme\", &at(\"acme\"))), &[\n        (\"net\", &at(\"../n\")),\n    ]);"), "{t}");
    assert!(build_rs("..", ".", &[]).contains("None, &[]);"));
    assert_eq!(relative(Path::new("/a/b"), Path::new("/a/c/d")), "../c/d");
    assert_eq!(relative(Path::new("/a"), Path::new("/a")), ".");
    assert_eq!(absolute(Path::new("/a/b/../c/./d")).unwrap(), Path::new("/a/c/d"));
}
