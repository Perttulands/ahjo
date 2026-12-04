//! The launcher's Folder field, as CHROTE's FolderField: one input that
//! takes a folder three ways. Untouched, the list under it offers the
//! launcher's folders; a fragment ranks them with every project on the
//! node; a path lists the folders
//! under what is typed, on the launcher's node. Tab completes the lit row
//! and, once the folder is written out, goes on; the arrows move, Enter takes the lit row or the typed path.
//! A click on a row goes into its folder (AH63), listing its folders, and
//! the field keeps the keyboard, so Enter launches there; the rows are the
//! kit's pick list, lit by the pointer's motion or the arrows. The list
//! takes the room its rows need until typing starts, then keeps the room of
//! its most rows while the launcher is open, so nothing moves as it fills.
//! Its rules live in `store::launch`.

use crate::store::launch::{self, FolderList, Suggestion};
use crate::theme::{size, theme};
use ahjo_app_kit::Host;
use ahjo_app_kit::widgets::field::{FieldEvent, TextField};
use ahjo_app_kit::widgets::finder::marked_letters;
use ahjo_app_kit::widgets::kit;
use ahjo_app_kit::widgets::pick::{Highlight, Pick};
use ahjo_core::NodeId;
use ahjo_terminals_contract::commands::{ListProjects, ProjectSummary, SessionListFolders};
use gpui::{Context, Entity, EventEmitter, Focusable, Window, div, point, prelude::*, px};

/// Rows the list shows at once, at most.
const ROWS: usize = 6;
const ROW_H: f32 = 20.;

pub enum FolderEvent {
    /// The folder a launch takes changed: typed, gone into, or lit.
    Changed,
    /// Enter: launch with the folder as it now stands.
    Submit,
    /// Tab with nothing left to complete: on to the next field.
    Next,
}

/// One folder listing, or the node's reason it could not be read.
struct Listing {
    node: String,
    dir: String,
    folders: Result<Vec<String>, String>,
}

pub struct FolderField {
    id: usize,
    pub field: Entity<TextField>,
    /// The node paths are listed on.
    node: String,
    host: Host,
    /// What the list offers before anything is typed.
    offered: Vec<String>,
    /// Typing has given the list its full room, which it keeps until the
    /// launcher starts afresh.
    grown: bool,
    offered_user: String,
    /// The node's home folder for that user, when the node said.
    home: Option<String>,
    /// Typing turns the list into suggestions; a folder picked, launched
    /// or left alone is not being typed.
    editing: bool,
    /// The lit row, by its path.
    lit: Highlight<String>,
    /// The value the lit row was moved on: another value lights its own
    /// first row ([`launch::first_lit`]).
    lit_for: Option<String>,
    /// The folders read since the field took the keyboard, so a folder
    /// typed again, or one read ahead, lists at once.
    listings: Vec<Listing>,
    /// The (node, folder)s being read now.
    reading: Vec<(String, String)>,
    /// Every project on the node, which a fragment searches with what is
    /// offered: the node's last walk, for the node it came from.
    projects: Option<(String, Vec<ProjectSummary>)>,
    /// Why the node last asked could not say its projects.
    projects_failed: Option<(String, String)>,
    /// The node whose projects are being asked for.
    asking: Option<String>,
}

/// Keep existing rows in place while a launcher is open; new choices join
/// the end rather than moving underneath the pointer.
fn keep_recent_order(current: &mut Vec<String>, offered: Vec<String>) {
    for folder in offered {
        if !current.contains(&folder) {
            current.push(folder);
        }
    }
}

impl EventEmitter<FolderEvent> for FolderField {}

impl FolderField {
    pub fn new(id: usize, host: Host, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| TextField::new(cx, "~"));
        cx.subscribe_in(&field, window, |f: &mut Self, _, ev, window, cx| {
            f.on_field(ev, window, cx)
        })
        .detach();
        Self {
            id,
            field,
            node: String::new(),
            host,
            offered: vec![],
            grown: false,
            offered_user: String::new(),
            home: None,
            editing: false,
            lit: Highlight::new(),
            lit_for: None,
            listings: Vec::new(),
            reading: Vec::new(),
            projects: None,
            projects_failed: None,
            asking: None,
        }
    }

    pub fn text(&self, cx: &gpui::App) -> String {
        self.field.read(cx).text.clone()
    }

    /// Writes a folder without it counting as typed.
    pub fn set(&mut self, value: &str, cx: &mut Context<Self>) {
        self.field.update(cx, |f, cx| f.set(value, false, cx));
        self.editing = false;
        cx.notify();
    }

    /// Where paths are listed and what is offered: the launcher's node now.
    pub fn serve(
        &mut self,
        node: &str,
        user: &str,
        offered: Vec<String>,
        home: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.node != node || self.offered_user != user {
            self.listings.clear();
            self.offered.clear();
        }
        let asked = self.projects.as_ref().map(|p| p.0.as_str()) == Some(node)
            || self.asking.as_deref() == Some(node);
        if !asked {
            self.ask_projects(node, cx);
        }
        self.node = node.to_string();
        self.offered_user = user.to_string();
        self.home = home;
        keep_recent_order(&mut self.offered, offered);
    }

    pub fn reset_recent(&mut self) {
        self.offered.clear();
        self.grown = false;
    }

    fn value(&self, cx: &gpui::App) -> String {
        self.field.read(cx).text.clone()
    }

    fn list(&self, cx: &gpui::App) -> FolderList {
        launch::folder_list(&self.value(cx), self.editing)
    }

    /// The node's projects, as it last said them.
    fn projects(&self) -> &[ProjectSummary] {
        match &self.projects {
            Some((node, projects)) if *node == self.node => projects,
            _ => &[],
        }
    }

    /// Why the node could not say its projects, if it could not.
    fn projects_failed(&self) -> Option<&str> {
        match &self.projects_failed {
            Some((node, why)) if *node == self.node => Some(why),
            _ => None,
        }
    }

    /// The rows for what is typed now, a project's ending in its note.
    fn suggestions(&self, list: &FolderList, cx: &gpui::App) -> Vec<Suggestion> {
        let projects = self.projects();
        let home = self.home.as_deref();
        let mut rows = match list {
            FolderList::Offered => self
                .offered
                .iter()
                .map(|p| Suggestion {
                    path: p.clone(),
                    complete: p.clone(),
                    ..Default::default()
                })
                .collect(),
            FolderList::Matching => {
                let paths: Vec<String> = projects.iter().map(|p| p.path.clone()).collect();
                launch::matching(
                    &self.value(cx),
                    &launch::searched(&self.offered, &paths, home),
                )
            }
            FolderList::Inside { dir, segment } => match self.listed(dir) {
                Some(l) => launch::inside(dir, segment, l.folders.as_deref().unwrap_or_default()),
                None => vec![],
            },
        };
        launch::note_projects(&mut rows, projects, home);
        rows
    }

    /// The lit row among `rows`: the one moved to on this value, while it
    /// is listed, or the list's own first.
    fn lit(&self, list: &FolderList, rows: &[Suggestion], cx: &gpui::App) -> Option<usize> {
        if self.lit_for.as_deref() == Some(self.value(cx).as_str()) {
            // Moved off every row on this value (Up above the first).
            let path = self.lit.lit()?;
            if let Some(i) = rows.iter().position(|r| r.path == *path) {
                return Some(i);
            }
        }
        launch::first_lit(list, rows.len())
    }

    /// Lights row `at` of `rows` for the value now.
    fn light(&mut self, rows: &[Suggestion], at: Option<usize>, cx: &gpui::App) {
        self.lit
            .set(at.and_then(|i| rows.get(i)).map(|r| r.path.clone()));
        self.lit_for = Some(self.value(cx));
    }

    /// The folder a launch takes now: what Enter would take, so the lit
    /// match of a fragment rather than the fragment.
    pub fn chosen(&self, cx: &gpui::App) -> String {
        self.chosen_for_enter(cx)
    }

    fn on_field(&mut self, ev: &FieldEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            FieldEvent::Changed => {
                self.editing = true;
                // The list keeps its height while you type, so rows do not
                // jump under the pointer; emptied, it is Recent again and
                // only as tall as what it holds.
                self.grown = !self.field.read(cx).text.is_empty();
                self.lit.scroll().set_offset(point(px(0.), px(0.)));
                self.read(cx);
                cx.emit(FolderEvent::Changed);
            }
            // Folders and projects made since the last look show on the next.
            FieldEvent::Focused => {
                // The folder standing there was not typed: the first key
                // replaces it, as in an address bar.
                if !self.editing {
                    self.field.update(cx, |f, cx| f.select_everything(cx));
                }
                self.listings.clear();
                let node = self.node.clone();
                self.ask_projects(&node, cx);
            }
            FieldEvent::Up | FieldEvent::Down => {
                let list = self.list(cx);
                let rows = self.suggestions(&list, cx);
                let lit = self.lit(&list, &rows, cx);
                let next = launch::step(lit, rows.len(), matches!(ev, FieldEvent::Down), &list);
                self.light(&rows, next, cx);
                // What a launch takes moved with it.
                cx.emit(FolderEvent::Changed);
            }
            FieldEvent::Tab => {
                let list = self.list(cx);
                let rows = self.suggestions(&list, cx);
                let Some(row) = self
                    .lit(&list, &rows, cx)
                    .or(Some(0))
                    .and_then(|i| rows.get(i))
                else {
                    cx.emit(FolderEvent::Next);
                    return;
                };
                let complete = row.complete.clone();
                // The folder is written out already: Tab is the way on, as
                // anywhere. A separator typed after it lists inside.
                let value = self.value(cx);
                if complete == value || row.path == value {
                    cx.emit(FolderEvent::Next);
                    return;
                }
                self.field.update(cx, |f, cx| f.set(&complete, false, cx));
                self.editing = true;
                self.read(cx);
                cx.emit(FolderEvent::Changed);
            }
            FieldEvent::Submit => {
                // An empty field launches where its placeholder and the
                // launch button say, as the button does.
                let chosen = self.chosen(cx);
                if !chosen.is_empty() {
                    self.set(&chosen, cx);
                }
                cx.emit(FolderEvent::Submit);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Enter takes the lit row, or the typed path when none is lit.
    fn chosen_for_enter(&self, cx: &gpui::App) -> String {
        let list = self.list(cx);
        let rows = self.suggestions(&list, cx);
        match self.lit(&list, &rows, cx) {
            Some(i) => rows[i].path.clone(),
            None => self.value(cx).trim().to_string(),
        }
    }

    /// What the user did to a row: the pointer lit it, or a click goes
    /// into its folder as Tab does, listing what is in it.
    fn on_pick(&mut self, pick: &Pick<String>, cx: &mut Context<Self>) {
        let list = self.list(cx);
        let rows = self.suggestions(&list, cx);
        match pick {
            Pick::Point(path) => {
                let at = rows.iter().position(|r| r.path == *path);
                if at.is_some() {
                    self.light(&rows, at, cx);
                    cx.emit(FolderEvent::Changed);
                }
            }
            Pick::Take(path) => {
                let Some(row) = rows.iter().find(|r| r.path == *path) else {
                    return;
                };
                let inside = launch::inside_of(&row.complete);
                self.field.update(cx, |f, cx| f.set(&inside, false, cx));
                self.editing = true;
                self.grown = true;
                self.lit_for = None;
                self.lit.scroll().set_offset(point(px(0.), px(0.)));
                self.read(cx);
                cx.emit(FolderEvent::Changed);
            }
            // The second click of a double click lands in the folder the
            // first went into: one click is one folder deeper.
            Pick::Act(_) => return,
        }
        cx.notify();
    }

    /// What the node said is in `dir`, when it has.
    fn listed(&self, dir: &str) -> Option<&Listing> {
        self.listings
            .iter()
            .find(|l| l.node == self.node && l.dir == dir)
    }

    /// Reads the folder typed so far on the node, once per folder, and
    /// the one folder in it the typing leads to, so the separator after
    /// its name lists it at once.
    fn read(&mut self, cx: &mut Context<Self>) {
        let FolderList::Inside { dir, segment } = self.list(cx) else {
            return;
        };
        let ahead = self
            .listed(&dir)
            .and_then(|l| launch::leads_to(&dir, &segment, l.folders.as_deref().ok()?));
        for dir in std::iter::once(dir).chain(ahead) {
            self.read_dir(dir, cx);
        }
    }

    fn read_dir(&mut self, dir: String, cx: &mut Context<Self>) {
        let at = (self.node.clone(), dir);
        if self.listed(&at.1).is_some() || self.reading.contains(&at) || self.node.is_empty() {
            return;
        }
        self.reading.push(at.clone());
        let task = self.host.call(
            NodeId(at.0.clone()),
            SessionListFolders { path: at.1.clone() },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let answer = task.await.map(|a| a.folders).map_err(|e| e.message);
            let _ = this.update(cx, |f, cx| {
                f.reading.retain(|r| *r != at);
                f.listings.push(Listing {
                    node: at.0,
                    dir: at.1,
                    folders: answer,
                });
                f.read(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the node for its projects. Its answer is its last walk, so it
    /// comes at once; one made since shows on the next ask.
    fn ask_projects(&mut self, node: &str, cx: &mut Context<Self>) {
        if node.is_empty() || self.asking.as_deref() == Some(node) {
            return;
        }
        self.asking = Some(node.to_string());
        let task = self
            .host
            .call(NodeId(node.to_string()), ListProjects::default(), cx);
        let node = node.to_string();
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let _ = this.update(cx, |f, cx| {
                if f.asking.as_deref() == Some(node.as_str()) {
                    f.asking = None;
                }
                // A node that could not say keeps what it said last, and the
                // list says why it has nothing newer.
                match answer {
                    Ok(answer) => {
                        f.projects_failed = None;
                        f.projects = Some((node, answer.projects));
                    }
                    Err(error) => f.projects_failed = Some((node, error.message)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the list says when it holds nothing.
    fn note(&self, list: &FolderList) -> String {
        match list {
            FolderList::Offered => "Nothing recent".into(),
            FolderList::Matching => "No folder matches".into(),
            FolderList::Inside { dir, .. } => match self.listed(dir) {
                Some(l) => match l.folders {
                    Err(ref why) => why.clone(),
                    Ok(_) => "No folders here".into(),
                },
                _ => "Reading…".into(),
            },
        }
    }
}

impl Render for FolderField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        // Leaving the field ends the typing, as CHROTE's blur does.
        if self.editing && !self.field.read(cx).is_focused(window) {
            self.editing = false;
        }
        let list = self.list(cx);
        let rows = self.suggestions(&list, cx);
        let lit = self.lit(&list, &rows, cx);
        let value = self.value(cx);
        let label = match list {
            FolderList::Offered => "Recent",
            FolderList::Matching => "Matching",
            FolderList::Inside { .. } => "Folders",
        };
        let shown_rows = if self.grown {
            ROWS
        } else {
            rows.len().clamp(1, ROWS)
        };
        let picks = self
            .lit
            .rows(
                format!("folder-rows-{}", self.id),
                cx,
                cx.listener(|f, pick, _, cx| f.on_pick(pick, cx)),
            )
            // Lit as Enter would take it: a fragment's best match too.
            .lit(lit.map(|i| rows[i].path.clone()))
            .keeps(&self.field.read(cx).focus_handle(cx));
        let mut body = picks
            .scroll()
            .debug_selector({
                let id = self.id;
                move || format!("folder-list-{id}")
            })
            .h(px(ROW_H * shown_rows as f32));
        if rows.is_empty() {
            body = body.child(kit::note(&t, self.note(&list), None));
        }
        for (n, row) in rows.iter().enumerate() {
            let path = row.path.clone();
            let shown = row.path == value;
            body = body.child(
                picks
                    .row(path.clone())
                    .debug_selector({
                        let id = self.id;
                        let path = path.clone();
                        move || format!("folder-row-{id}-{path}")
                    })
                    .flex_none()
                    .h(px(ROW_H))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .rounded(px(size::RADIUS_SMALL))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(size::NOTE))
                    .text_color(if shown || lit == Some(n) {
                        t.text
                    } else {
                        t.text2
                    })
                    // Its middle gives way: the end of a path says which
                    // folder it is.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis_middle()
                            .child(marked_letters(&row.path, &row.at, &t)),
                    )
                    // A note cut short reads whole on hover.
                    .when_some(row.note.clone(), |d, note| {
                        d.tooltip(kit::tip(note.clone())).child(
                            div()
                                .flex_none()
                                .max_w(px(size::FINDER_FOUND_BY))
                                .pl(px(8.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(px(size::SMALL))
                                .text_color(t.dim)
                                .child(note),
                        )
                    }),
            );
        }
        // Projects the node could not say are not quietly missing.
        let failed = match list {
            FolderList::Inside { .. } => None,
            _ => self
                .projects_failed()
                .map(|why| kit::note(&t, format!("Projects unavailable: {why}"), Some(t.dim))),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(self.field.clone())
            .child(kit::label(&t, label))
            .child(body)
            .children(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::keep_recent_order;

    #[test]
    fn recent_folders_do_not_move_when_session_activity_changes() {
        let mut rows = vec!["/first".into(), "/second".into()];
        keep_recent_order(
            &mut rows,
            vec!["/second".into(), "/first".into(), "/third".into()],
        );
        assert_eq!(rows, ["/first", "/second", "/third"]);
    }
}
