//! Which groups there are, as the kernel says: an inotify watch on each
//! slice below the meter's tops, where cgroupfs reports each child cgroup
//! made and removed at once. Nothing is polled. Each user's manager
//! (`user@1000.service`) holds slices, so it is watched like one; any
//! other folder is a group, and what is below a group belongs to it.
//!
//! Checked on 2026-12-11 (ahjo-qznb): a scope made and removed under a
//! watched slice gave `IN_CREATE` and `IN_DELETE` with `IN_ISDIR` at
//! once, and the same path made again got a higher inode.

use std::collections::HashMap;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use inotify::{EventMask, EventStream, Inotify, WatchDescriptor, WatchMask};

/// A folder below the cgroup root, as a path below it.
pub type Rel = PathBuf;

/// Whether a cgroup folder holds groups (a slice, or a user's manager) or
/// is one.
pub fn is_slice(name: &str) -> bool {
    name.ends_with(".slice") || (name.starts_with("user@") && name.ends_with(".service"))
}

/// A change in the tree.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Appeared(Rel),
    Removed(Rel),
    /// The kernel dropped events: the caller compares [`Tree::groups`]
    /// with what it knows.
    Lost,
    /// A slice that could not be watched (the kernel's watch limit, say):
    /// its groups are not measured.
    Unwatched(Rel, String),
}

pub struct Tree {
    root: PathBuf,
    tops: Vec<Rel>,
    events: EventStream<Vec<u8>>,
    watched: HashMap<WatchDescriptor, Rel>,
    /// Watches that failed since the last [`Tree::next`].
    failed: Vec<(Rel, String)>,
}

const MASK: WatchMask = WatchMask::CREATE
    .union(WatchMask::DELETE)
    .union(WatchMask::ONLYDIR);

impl Tree {
    /// Watches `tops` below `root` and every slice in them. A top that is
    /// not there is an error: the meter would measure nothing.
    pub fn open(root: &Path, tops: &[Rel]) -> io::Result<Tree> {
        let inotify = Inotify::init()?;
        let events = inotify.into_event_stream(vec![0; 16 * 1024])?;
        let mut tree = Tree {
            root: root.to_owned(),
            tops: tops.to_vec(),
            events,
            watched: HashMap::new(),
            failed: Vec::new(),
        };
        for top in tops {
            tree.watch(top)?;
        }
        Ok(tree)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Watches the slice at `rel` and the slices in it, before listing
    /// them, so a child made meanwhile is either listed or reported.
    fn watch(&mut self, rel: &Path) -> io::Result<()> {
        let wd = self.events.watches().add(self.root.join(rel), MASK)?;
        self.watched.insert(wd, rel.to_owned());
        for child in children(&self.root.join(rel)) {
            if is_slice(&child) {
                self.watch_below(&rel.join(child));
            }
        }
        Ok(())
    }

    /// Watches a slice found below a top; a failure is kept for
    /// [`Tree::next`] to report. A slice removed between its listing and
    /// its watch is simply not there.
    fn watch_below(&mut self, rel: &Path) {
        match self.watch(rel) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => self.failed.push((rel.to_owned(), error.to_string())),
        }
    }

    /// The groups now, from a listing of every watched slice.
    pub fn groups(&self) -> Vec<Rel> {
        let mut found = Vec::new();
        for slice in self.watched.values() {
            for child in children(&self.root.join(slice)) {
                if !is_slice(&child) {
                    found.push(slice.join(child));
                }
            }
        }
        found.sort();
        found
    }

    /// The slices watched now, and `extra` (such as `system.slice`) when
    /// it is there, for the machine's line.
    pub fn slices(&self, extra: &[Rel]) -> Vec<Rel> {
        let mut slices: Vec<Rel> = self.watched.values().cloned().collect();
        slices.extend(
            extra
                .iter()
                .filter(|rel| self.root.join(rel).is_dir())
                .cloned(),
        );
        slices.sort();
        slices.dedup();
        slices
    }

    /// The next changes, waiting for the kernel to report one.
    pub async fn next(&mut self) -> Vec<Change> {
        let mut changes = self.next_event().await;
        changes.extend(
            self.failed
                .drain(..)
                .map(|(rel, error)| Change::Unwatched(rel, error)),
        );
        changes
    }

    async fn next_event(&mut self) -> Vec<Change> {
        let Some(event) = self.events.next().await else {
            return vec![Change::Lost];
        };
        let event = match event {
            Ok(event) => event,
            Err(_) => return vec![Change::Lost],
        };
        if event.mask.contains(EventMask::Q_OVERFLOW) {
            self.rewatch();
            return vec![Change::Lost];
        }
        if event.mask.contains(EventMask::IGNORED) {
            self.watched.remove(&event.wd);
            return Vec::new();
        }
        let (Some(parent), Some(name)) = (self.watched.get(&event.wd).cloned(), event.name) else {
            return Vec::new();
        };
        let name = name.to_string_lossy().into_owned();
        let rel = parent.join(&name);
        if !event.mask.contains(EventMask::ISDIR) {
            return Vec::new();
        }
        if event.mask.contains(EventMask::CREATE) {
            if is_slice(&name) {
                // Groups made in it before its watch are found by listing.
                let before = self.groups();
                self.watch_below(&rel);
                return self
                    .groups()
                    .into_iter()
                    .filter(|group| group.starts_with(&rel) && !before.contains(group))
                    .map(Change::Appeared)
                    .collect();
            }
            return vec![Change::Appeared(rel)];
        }
        if event.mask.contains(EventMask::DELETE) {
            if is_slice(&name) {
                self.watched.retain(|_, watched| !watched.starts_with(&rel));
                return Vec::new();
            }
            return vec![Change::Removed(rel)];
        }
        Vec::new()
    }

    /// After lost events: watch again whatever slice is there now.
    fn rewatch(&mut self) {
        self.watched
            .retain(|_, rel| self.root.join(rel.as_path()).is_dir());
        for top in self.tops.clone() {
            self.watch_below(&top);
        }
    }

    /// A group's identity: its inode, which this boot never gives
    /// another cgroup.
    pub fn inode(&self, rel: &Path) -> Option<u64> {
        std::fs::metadata(self.root.join(rel)).ok().map(|m| m.ino())
    }
}

/// The folders in `dir`, by name.
fn children(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// The uid of the user whose slice holds `rel`, from its `user-<uid>.slice`.
pub fn uid(rel: &Path) -> Option<u32> {
    rel.components().find_map(|part| {
        part.as_os_str()
            .to_str()?
            .strip_prefix("user-")?
            .strip_suffix(".slice")?
            .parse()
            .ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn slices_and_managers_hold_groups_and_the_uid_comes_from_the_users_slice() {
        assert!(is_slice("heavyjobs.slice"));
        assert!(is_slice("user@1000.service"));
        assert!(!is_slice("ahjo.service"));
        assert!(!is_slice("run-r1beb.scope"));
        let rel = Path::new("user.slice/user-1002.slice/user@1002.service/app.slice/x.service");
        assert_eq!(uid(rel), Some(1002));
        assert_eq!(uid(Path::new("system.slice/cron.service")), None);
    }

    async fn changes(tree: &mut Tree) -> Vec<Change> {
        tokio::time::timeout(Duration::from_secs(5), tree.next())
            .await
            .expect("the kernel reports the change")
    }

    #[tokio::test]
    async fn a_group_made_and_removed_is_reported_and_one_in_a_new_slice_too() {
        let root = ahjo_testkit::fresh_dir("meter-tree");
        let manager = Path::new("user.slice/user-1000.slice/user@1000.service");
        std::fs::create_dir_all(root.join(manager).join("app.slice/ahjo.service")).unwrap();
        let mut tree = Tree::open(&root, &[PathBuf::from("user.slice")]).unwrap();
        assert_eq!(tree.groups(), vec![manager.join("app.slice/ahjo.service")]);

        let job = manager.join("heavyjobs.slice/heavy-1.scope");
        std::fs::create_dir_all(root.join(&job)).unwrap();
        let mut seen = changes(&mut tree).await;
        if seen.is_empty() {
            // The slice's own event, and its group found by listing.
            seen = changes(&mut tree).await;
        }
        assert_eq!(seen, vec![Change::Appeared(job.clone())]);
        std::fs::remove_dir(root.join(&job)).unwrap();
        assert_eq!(changes(&mut tree).await, vec![Change::Removed(job)]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
