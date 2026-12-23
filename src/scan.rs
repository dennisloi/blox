//! What is plugged into this machine: FTDI cables (what openFPGALoader
//! programs through) and serial ports, from Linux's sysfs. Nothing is
//! opened: opening a serial port can restart the card behind it.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// an FTDI cable: VID:PID, product, accessible
    Jtag { id: String, product: String, ok: bool },
    /// a serial port: /dev path, VID:PID, product, accessible, USB serial number
    Tty { dev: String, id: String, product: String, ok: bool, serial: String },
}

const FTDI: &str = "0403";

/// The cables and serial ports of this machine.
pub fn local() -> Result<Vec<Found>, String> {
    of(Path::new("/sys"), &|p| {
        let p = p.display().to_string();
        std::process::Command::new("test").args(["-r", &p, "-a", "-w", &p]).status().is_ok_and(|s| s.success())
    })
}

fn of(sys: &Path, usable: &dyn Fn(&Path) -> bool) -> Result<Vec<Found>, String> {
    let usb = sys.join("bus/usb/devices");
    if !usb.is_dir() {
        return Err(format!("{}: not there (the scan reads Linux's sysfs)", usb.display()));
    }
    let mut out = Vec::new();
    for d in sorted(&usb) {
        let Some(dev) = Usb::at(&d).filter(|u| u.vendor == FTDI) else { continue };
        let number = |f: &str| read(&d, f).parse::<u32>().unwrap_or(0);
        let node = PathBuf::from(format!("/dev/bus/usb/{:03}/{:03}", number("busnum"), number("devnum")));
        out.push(Found::Jtag { id: dev.id(), product: dev.product, ok: usable(&node) });
    }
    for t in sorted(&sys.join("class/tty")) {
        let name = t.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !(name.starts_with("ttyACM") || name.starts_with("ttyUSB")) {
            continue;
        }
        // the USB device a port is on is a few folders above it
        let Ok(at) = std::fs::canonicalize(t.join("device")) else { continue };
        let Some(dev) = at.ancestors().take(5).find_map(Usb::at) else { continue };
        let node = format!("/dev/{name}");
        out.push(Found::Tty { ok: usable(Path::new(&node)), dev: node, id: dev.id(), product: dev.product, serial: dev.serial });
    }
    Ok(out)
}

struct Usb {
    vendor: String,
    number: String,
    product: String,
    serial: String,
}

impl Usb {
    fn at(d: &Path) -> Option<Usb> {
        let (vendor, number) = (read(d, "idVendor").to_ascii_lowercase(), read(d, "idProduct").to_ascii_lowercase());
        if vendor.is_empty() || number.is_empty() {
            return None;
        }
        let product = Some(read(d, "product")).filter(|p| !p.is_empty()).unwrap_or_else(|| "USB device".into());
        Some(Usb { vendor, number, product, serial: read(d, "serial") })
    }

    fn id(&self) -> String {
        format!("{}:{}", self.vendor, self.number)
    }
}

fn read(d: &Path, f: &str) -> String {
    std::fs::read_to_string(d.join(f)).map(|t| t.trim().to_string()).unwrap_or_default()
}

fn sorted(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

/// The /dev path of a port: one as it is, or `usb:VID:PID[:SERIAL]` looked up
/// (the serial number tells apart cards with the same VID:PID).
pub fn port(port: &str) -> Option<String> {
    let Some(want) = port.strip_prefix("usb:") else { return Some(port.to_string()) };
    of(Path::new("/sys"), &|_| true).ok()?.into_iter().find_map(|f| match f {
        Found::Tty { dev, id, serial, .. } if same_card(want, &id, &serial) => Some(dev),
        _ => None,
    })
}

/// `VID:PID[:SERIAL]` names the card with this id and serial number.
pub fn same_card(want: &str, id: &str, serial: &str) -> bool {
    let mut it = want.splitn(3, ':');
    let (v, p, s) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next());
    format!("{v}:{p}").eq_ignore_ascii_case(id) && s.is_none_or(|s| s.eq_ignore_ascii_case(serial))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cables_and_ports() {
        let sys = crate::tests::temp().join("scan-sys");
        let _ = std::fs::remove_dir_all(&sys);
        let device = |name: &str, files: &[(&str, &str)]| {
            let d = sys.join("bus/usb/devices").join(name);
            std::fs::create_dir_all(&d).unwrap();
            for (f, t) in files {
                std::fs::write(d.join(f), format!("{t}\n")).unwrap();
            }
            d
        };
        device("1-1", &[("idVendor", "0403"), ("idProduct", "6010"), ("product", "Dual RS232-HS"), ("busnum", "1"), ("devnum", "4")]);
        device("1-2", &[("idVendor", "046d"), ("idProduct", "c08b"), ("product", "Mouse")]);
        let card = device("1-3", &[("idVendor", "1209"), ("idProduct", "0001"), ("product", "Demo board"), ("serial", "A1")]);
        std::fs::create_dir_all(card.join("1-3:1.0")).unwrap();
        std::fs::create_dir_all(sys.join("class/tty/ttyACM0")).unwrap();
        std::fs::create_dir_all(sys.join("class/tty/tty0")).unwrap();
        std::os::unix::fs::symlink(card.join("1-3:1.0"), sys.join("class/tty/ttyACM0/device")).unwrap();
        let found = of(&sys, &|p| p.starts_with("/dev/bus")).unwrap();
        assert_eq!(found, vec![
            Found::Jtag { id: "0403:6010".into(), product: "Dual RS232-HS".into(), ok: true },
            Found::Tty { dev: "/dev/ttyACM0".into(), id: "1209:0001".into(), product: "Demo board".into(), ok: false, serial: "A1".into() },
        ]);
        assert!(of(&sys.join("none"), &|_| true).is_err());
    }

    #[test]
    fn a_card_by_its_ids() {
        assert!(same_card("1209:0001", "1209:0001", "A1"));
        assert!(same_card("1209:0001:a1", "1209:0001", "A1"));
        assert!(!same_card("1209:0001:B2", "1209:0001", "A1"));
        assert!(!same_card("1209:0002", "1209:0001", "A1"));
    }
}
