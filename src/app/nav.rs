//! Moving in a list: the same keys in every list of every view.
//!
//! `j` `k` `^j` `^k` `↓` `↑`, `^d` `^u` half a page, `PageDown` `PageUp` `^f` `^b` a
//! page, `g` `Home` the first, `G` `End` the last.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Where `k` moves in a list of `n` rows, `page` of them on screen, from row
/// `at`. None: not a movement key.
pub fn list_key(k: KeyEvent, at: usize, n: usize, page: usize) -> Option<usize> {
    let last = n.saturating_sub(1);
    let page = page.max(2);
    let (down, up) = (|d: usize| at.saturating_add(d).min(last), |d: usize| at.min(last).saturating_sub(d));
    if k.modifiers.contains(KeyModifiers::CONTROL) {
        return match k.code {
            // (as in the pickers, where the letters are the filter's)
            KeyCode::Char('j') => Some(down(1)),
            KeyCode::Char('k') => Some(up(1)),
            KeyCode::Char('d') => Some(down(page / 2)),
            KeyCode::Char('u') => Some(up(page / 2)),
            KeyCode::Char('f') => Some(down(page - 1)),
            KeyCode::Char('b') => Some(up(page - 1)),
            _ => None,
        };
    }
    match k.code {
        KeyCode::Char('j') | KeyCode::Down => Some(down(1)),
        KeyCode::Char('k') | KeyCode::Up => Some(up(1)),
        KeyCode::PageDown => Some(down(page - 1)),
        KeyCode::PageUp => Some(up(page - 1)),
        KeyCode::Char('g') | KeyCode::Home => Some(0),
        KeyCode::Char('G') | KeyCode::End => Some(last),
        _ => None,
    }
}

/// The same in a list where some rows (titles) are not stopped on: past them
/// in the direction of the move, else the nearest one before.
pub fn list_key_over(k: KeyEvent, at: usize, n: usize, page: usize, stops: impl Fn(usize) -> bool) -> Option<usize> {
    let to = list_key(k, at, n, page)?;
    let after = (to..n).find(|&i| stops(i));
    let before = (0..to.min(n)).rev().find(|&i| stops(i));
    let up = to < at || (to == 0 && at == 0);
    // moving up onto the first title: stay below it
    let found = if up { if stops(to) { Some(to) } else { before.or(after) } } else { after.or(before) };
    Some(found.unwrap_or(at))
}

#[cfg(test)]
mod t {
    use super::*;

    fn at(c: KeyCode, m: KeyModifiers, from: usize, n: usize) -> Option<usize> {
        list_key(KeyEvent::new(c, m), from, n, 10)
    }

    #[test]
    fn lists_move_and_stop_at_their_ends() {
        const N: KeyModifiers = KeyModifiers::NONE;
        const C: KeyModifiers = KeyModifiers::CONTROL;
        assert_eq!(at(KeyCode::Char('j'), N, 3, 5), Some(4));
        assert_eq!(at(KeyCode::Char('j'), N, 4, 5), Some(4));
        assert_eq!(at(KeyCode::Char('j'), C, 3, 5), Some(4));
        assert_eq!(at(KeyCode::Char('k'), C, 3, 5), Some(2));
        assert_eq!(at(KeyCode::Char('d'), C, 0, 100), Some(5));
        assert_eq!(at(KeyCode::PageUp, N, 20, 100), Some(11));
        assert_eq!(at(KeyCode::End, N, 0, 100), Some(99));
        assert_eq!(at(KeyCode::Char('d'), N, 0, 100), None, "d alone is the list's");
        // an empty list, and one that got shorter
        for c in [KeyCode::Down, KeyCode::Up, KeyCode::Home, KeyCode::End, KeyCode::PageDown] {
            assert_eq!(at(c, N, 0, 0), Some(0));
        }
        assert_eq!(at(KeyCode::Up, N, 50, 3), Some(1));
    }

    #[test]
    fn titles_are_stepped_over() {
        // rows 0 and 3 are titles
        let stops = |i: usize| i != 0 && i != 3;
        let go = |c: KeyCode, from: usize| list_key_over(KeyEvent::new(c, KeyModifiers::NONE), from, 6, 10, stops);
        assert_eq!(go(KeyCode::Down, 2), Some(4));
        assert_eq!(go(KeyCode::Up, 4), Some(2));
        assert_eq!(go(KeyCode::Up, 1), Some(1));
        assert_eq!(go(KeyCode::Home, 5), Some(1));
        assert_eq!(go(KeyCode::End, 1), Some(5));
        assert_eq!(list_key_over(KeyEvent::from(KeyCode::Down), 0, 1, 10, |_| false), Some(0));
    }
}
