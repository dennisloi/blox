//! Reading / writing text files as they are: UTF-8 (with or without a byte
//! order mark) or Latin-1, LF or CRLF.

use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub latin1: bool,
    pub crlf: bool,
    /// some lines end in LF, some in CRLF: written the way most of them do
    pub mixed: bool,
    /// a UTF-8 byte order mark (some Windows editors)
    pub bom: bool,
}

const BOM: char = '\u{feff}';

pub fn read(path: &Path) -> std::io::Result<(String, Format)> {
    let bytes = std::fs::read(path)?;
    let (text, latin1) = match String::from_utf8(bytes) {
        Ok(s) => (s, false),
        Err(e) => (e.into_bytes().iter().map(|&b| b as char).collect(), true),
    };
    let (text, bom) = match text.strip_prefix(BOM) {
        Some(t) => (t.to_string(), true),
        None => (text, false),
    };
    let (pairs, ends) = (text.matches("\r\n").count(), text.matches('\n').count());
    let text = if pairs > 0 { text.replace("\r\n", "\n") } else { text };
    Ok((text, Format { latin1, crlf: pairs * 2 > ends, mixed: pairs > 0 && pairs < ends, bom }))
}

/// The text of a file, whatever its encoding (None: it cannot be read).
pub fn text(path: &Path) -> Option<String> {
    read(path).ok().map(|x| x.0)
}

/// A file that may not be there (None). One that is there but cannot be read
/// is an error, not an empty one: it must not be written over.
pub fn if_there(path: &Path) -> Result<Option<String>, String> {
    match read(path) {
        Ok((t, _)) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// New text for a file blox did not make: in the encoding and with the line
/// ends it has (a new file: UTF-8, LF).
pub fn rewrite(path: &Path, text: &str) -> std::io::Result<()> {
    let format = if path.exists() { read(path)?.1 } else { Format::default() };
    write(path, text, format).map(|_| ())
}

/// Returns the format it has now: a character Latin-1 has not makes it UTF-8.
pub fn write(path: &Path, text: &str, f: Format) -> std::io::Result<Format> {
    let latin1 = f.latin1 && text.chars().all(|c| (c as u32) < 256);
    let text = if f.crlf { text.replace('\n', "\r\n") } else { text.to_string() };
    if latin1 {
        std::fs::write(path, text.chars().map(|c| c as u8).collect::<Vec<u8>>())?;
    } else if f.bom {
        std::fs::write(path, format!("{BOM}{text}"))?;
    } else {
        std::fs::write(path, text)?;
    }
    Ok(Format { latin1, mixed: false, ..f })
}

#[cfg(test)]
mod t {
    use super::*;

    #[test]
    fn a_file_is_written_back_as_it_was() {
        let d = crate::tests::temp().join(format!("blox-vhdfile-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("x.vhd");
        for bytes in [&b"a\nb\n"[..], b"a\r\nb\r\n", b"-- d\xe9faut\r\n", "-- défaut\n".as_bytes(), b"\xef\xbb\xbfentity\r\n", b""] {
            std::fs::write(&f, bytes).unwrap();
            let (t, fmt) = read(&f).unwrap();
            assert!(!t.contains('\r') && !t.contains(BOM) && !fmt.mixed, "{t:?}");
            assert_eq!(write(&f, &t, fmt).unwrap(), fmt);
            assert_eq!(std::fs::read(&f).unwrap(), bytes);
        }
        // both line ends: known, and all as most are
        std::fs::write(&f, "a\r\nb\r\nc\n").unwrap();
        let (t, fmt) = read(&f).unwrap();
        assert!(fmt.mixed && fmt.crlf && t == "a\nb\nc\n");
        // a character that is not in Latin-1: UTF-8 from then on
        let fmt = write(&f, "é →\n", Format { latin1: true, ..Default::default() }).unwrap();
        assert!(!fmt.latin1);
        assert_eq!(read(&f).unwrap().0, "é →\n");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
