//! A menu's rows. Each row carries what it does, so the shell that draws
//! the menu knows nothing of what its rows are about.

use crate::chords::Run;
use gpui::{App, Window};
use std::rc::Rc;

#[derive(Clone)]
pub struct MenuRow {
    pub label: String,
    pub chord: Option<String>,
    pub run: Option<Run>,
    /// Destroys something: the first click arms it, the second runs it.
    pub danger: bool,
    pub checked: bool,
    /// Offered and refused; its hint says why.
    pub refused: bool,
    /// A line under the label: what the row does, or why it is refused.
    pub hint: Option<String>,
    /// The rows it opens beside itself.
    pub sub: Vec<MenuRow>,
}

impl MenuRow {
    pub fn new(label: impl Into<String>, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let mut row = Self::note(label);
        row.run = Some(Rc::new(run));
        row
    }
    /// A row that opens `rows` beside itself; `state` reads beside it.
    pub fn sub(label: impl Into<String>, state: Option<String>, rows: Vec<MenuRow>) -> Self {
        let mut row = Self::note(label);
        row.chord = Some(match state {
            Some(s) => format!("{s} ›"),
            None => "›".into(),
        });
        row.sub = rows;
        row
    }
    /// A row that does nothing now, saying why.
    pub fn refused(mut self, why: impl Into<String>) -> Self {
        self.refused = true;
        self.hint = Some(why.into());
        self
    }
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.hint = Some(text.into());
        self
    }
    /// A row that only says something.
    pub fn note(label: impl Into<String>) -> Self {
        let mut row = Self::rule();
        row.label = label.into();
        row
    }
    pub fn chord(mut self, c: &str) -> Self {
        self.chord = Some(c.into());
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
    pub fn rule() -> Self {
        Self {
            label: String::new(),
            chord: None,
            run: None,
            danger: false,
            checked: false,
            refused: false,
            hint: None,
            sub: vec![],
        }
    }
    pub fn is_rule(&self) -> bool {
        self.run.is_none() && self.sub.is_empty() && self.label.is_empty()
    }
    /// A note, or a row refused now: it reads dim and takes no click.
    pub fn inert(&self) -> bool {
        self.refused || (self.run.is_none() && self.sub.is_empty())
    }
}

/// An open menu's rows, the danger row armed, the keyboard's row and the
/// sub-menu standing beside one of its rows; a popup
/// ([`crate::popup::Popup::menu`]) says where it stands.
#[derive(Clone)]
pub struct Menu {
    pub rows: Vec<MenuRow>,
    pub armed: Option<usize>,
    /// The lit row (AH63, one highlight): the pointer's motion or Up and
    /// Down move it, Enter or Right picks it. None until the pointer or a
    /// key moves it, or from a key that opened it.
    pub cursor: Option<usize>,
    /// The row whose sub-rows stand beside it, as a menu of their own.
    pub open: Option<(usize, Box<Menu>)>,
}

/// What a click on row `index` of a menu comes to.
pub enum Pick {
    /// Nothing: a note, a rule or a refused row.
    Nothing,
    /// The row's sub-menu now stands beside it, or its danger row is armed.
    Stays,
    /// The menu closes and the row runs.
    Run(Run),
}

impl Menu {
    pub fn new(rows: Vec<MenuRow>) -> Self {
        Self {
            rows,
            armed: None,
            cursor: None,
            open: None,
        }
    }

    /// The menu the keyboard is in: this one, or the sub-menu a key went
    /// into (one with a keyboard row), as deep as it goes.
    pub fn keyboard_menu(&mut self) -> &mut Menu {
        let path = self.keyboard_path();
        self.at(&path)
            .expect("the keyboard's path runs through open sub-menus")
    }

    /// The path to the menu the keyboard is in ([`Menu::keyboard_menu`]).
    pub fn keyboard_path(&self) -> Vec<usize> {
        match &self.open {
            Some((at, child)) if child.cursor.is_some() => {
                let mut path = vec![*at];
                path.extend(child.keyboard_path());
                path
            }
            _ => vec![],
        }
    }

    /// The menu at `path`: each step a row whose sub-menu stands open.
    pub fn at(&mut self, path: &[usize]) -> Option<&mut Menu> {
        match path.split_first() {
            None => Some(self),
            Some((row, rest)) => match &mut self.open {
                Some((at, child)) if at == row => child.at(rest),
                _ => None,
            },
        }
    }

    /// The pointer moved onto row `index`: it is lit, so the keys go on
    /// from it and Enter picks it, and its sub-menu opens beside it while
    /// any other row's closes. Back on the row whose sub-menu stands open,
    /// the keys are this menu's again. A note or a rule lights nothing.
    pub fn point(&mut self, index: usize) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        if !row.inert() {
            self.cursor = Some(index);
        }
        if let Some((at, child)) = &mut self.open
            && *at == index
        {
            child.cursor = None;
            child.open = None;
            return;
        }
        self.open = self
            .rows
            .get(index)
            .filter(|row| !row.inert() && !row.sub.is_empty())
            .map(|row| (index, Box::new(Menu::new(row.sub.clone()))));
    }

    /// Left, or Escape, in a sub-menu the keyboard went into: it closes and
    /// the keyboard is back on its row. False when the keyboard is in the
    /// top menu.
    pub fn back(&mut self) -> bool {
        let Some((_, child)) = &mut self.open else {
            return false;
        };
        if child.cursor.is_none() {
            return false;
        }
        if child.back() {
            return true;
        }
        self.open = None;
        true
    }

    /// Opened from a key: its first row it can pick is the keyboard's, so
    /// Enter runs it and the arrows move on.
    pub fn keyed(mut self) -> Self {
        self.step(1);
        self
    }

    /// Row `index`, a danger row, armed already: one click or Enter runs
    /// it, as when a key asked for the danger.
    pub fn armed(mut self, index: usize) -> Self {
        self.armed = Some(index);
        self.cursor = Some(index);
        self
    }

    /// Moves the keyboard's row `by` rows over the rows it can pick,
    /// round the ends; from none, Down takes the first and Up the last.
    pub fn step(&mut self, by: isize) {
        let live: Vec<usize> = (0..self.rows.len())
            .filter(|i| !self.rows[*i].inert())
            .collect();
        if live.is_empty() {
            self.cursor = None;
            return;
        }
        let n = live.len() as isize;
        let at = match self.cursor.and_then(|c| live.iter().position(|i| *i == c)) {
            Some(at) => (at as isize + by).rem_euclid(n),
            None if by < 0 => n - 1,
            None => 0,
        };
        self.cursor = Some(live[at as usize]);
    }

    pub fn pick(&mut self, index: usize) -> Pick {
        let Some(row) = self.rows.get(index).cloned() else {
            return Pick::Nothing;
        };
        if row.inert() {
            return Pick::Nothing;
        }
        if !row.sub.is_empty() {
            self.armed = None;
            let mut child = Menu::new(row.sub);
            // Opened from the keyboard, the keyboard goes on in it.
            if self.cursor.is_some() {
                self.cursor = Some(index);
                child.step(1);
            }
            self.open = Some((index, Box::new(child)));
            return Pick::Stays;
        }
        if row.danger && self.armed != Some(index) {
            self.armed = Some(index);
            return Pick::Stays;
        }
        match row.run {
            Some(run) => Pick::Run(run),
            None => Pick::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_danger_row_runs_on_the_second_click_and_a_sub_row_opens_beside_it() {
        let mut m = Menu::new(vec![
            MenuRow::note("Says"),
            MenuRow::new("Kill", |_, _| {}).danger(),
            MenuRow::sub(
                "Windows",
                Some("2".into()),
                vec![MenuRow::new("1", |_, _| {})],
            ),
            MenuRow::new("Claim", |_, _| {}).refused("Nothing to claim."),
        ]);
        assert!(matches!(m.pick(0), Pick::Nothing));
        assert!(matches!(m.pick(3), Pick::Nothing), "refused");
        assert!(matches!(m.pick(1), Pick::Stays));
        assert_eq!(m.armed, Some(1));
        assert!(matches!(m.pick(1), Pick::Run(_)));
        assert!(matches!(m.pick(2), Pick::Stays));
        assert_eq!(m.rows.len(), 4, "the menu stays as it was");
        assert!(matches!(m.at(&[2]).unwrap().pick(0), Pick::Run(_)));
        assert!(
            m.at(&[1]).is_none(),
            "only the row picked has its menu open"
        );
        assert!(MenuRow::rule().is_rule() && !MenuRow::note("x").is_rule());
    }

    #[test]
    fn the_keyboard_steps_over_rows_it_cannot_pick_and_goes_on_into_a_sub_menu() {
        let mut m = Menu::new(vec![
            MenuRow::note("Says"),
            MenuRow::new("Split", |_, _| {}),
            MenuRow::rule(),
            MenuRow::new("Claim", |_, _| {}).refused("Nothing to claim."),
            MenuRow::sub(
                "Windows",
                None,
                vec![MenuRow::note("Pick one"), MenuRow::new("1", |_, _| {})],
            ),
        ]);
        m.step(1);
        assert_eq!(m.cursor, Some(1));
        m.step(1);
        assert_eq!(m.cursor, Some(4), "past the rule and the refused row");
        m.step(1);
        assert_eq!(m.cursor, Some(1), "round the end");
        m.step(-1);
        assert_eq!(m.cursor, Some(4));
        assert!(matches!(m.pick(4), Pick::Stays));
        assert_eq!(m.cursor, Some(4), "the row stays the keyboard's");
        assert_eq!(
            m.keyboard_menu().cursor,
            Some(1),
            "on the sub-menu's first row"
        );
        assert!(m.back(), "Left closes the sub-menu");
        assert!(m.open.is_none() && m.cursor == Some(4));
        assert!(!m.back(), "the top menu has nothing to go back from");
        m.cursor = None;
        m.step(-1);
        assert_eq!(m.cursor, Some(4), "Up from none takes the last");
    }

    #[test]
    fn the_pointer_lights_the_row_the_keys_go_on_from_and_opens_its_sub_menu() {
        let mut m = Menu::new(vec![
            MenuRow::new("Close", |_, _| {}),
            MenuRow::sub(
                "Split",
                None,
                vec![
                    MenuRow::new("Right", |_, _| {}),
                    MenuRow::new("Down", |_, _| {}),
                ],
            ),
            MenuRow::sub("Off", None, vec![]),
            MenuRow::note("Says"),
        ]);
        m.point(1);
        assert_eq!(m.open.as_ref().map(|(at, _)| *at), Some(1));
        assert_eq!(m.cursor, Some(1), "the row pointed at is lit");
        assert!(
            m.keyboard_path().is_empty(),
            "the keys are not in the sub-menu yet"
        );
        m.at(&[1]).unwrap().point(1);
        assert_eq!(
            m.keyboard_menu().cursor,
            Some(1),
            "pointed into, the sub-menu has the keys"
        );
        m.point(1);
        assert!(
            m.keyboard_menu().cursor == Some(1) && m.keyboard_path().is_empty(),
            "back on its row, the keys are the menu's"
        );
        m.point(0);
        assert!(m.open.is_none(), "another row closes it");
        m.step(1);
        assert_eq!(m.cursor, Some(1), "Down goes on from the row pointed at");
        m.point(3);
        assert_eq!(m.cursor, Some(1), "a note lights nothing");
        m.point(2);
        assert!(m.open.is_none(), "a row with no sub-rows opens nothing");
    }
}
