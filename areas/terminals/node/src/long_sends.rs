//! Text too long to paste goes as a file: every delivery into a pane (the
//! app's Send, `session send`, `session reply`, a launch's brief, and what
//! other areas deliver through [`ahjo_term::Sessions`]) passes through
//! [`LongSends::pasted`]. Text over the threshold is written to a file of its
//! own in the node's `sends` folder (a drop, [`ahjo_node_kit::drops`]: named
//! by the time and a random id, readable by the pane's user alone), and one
//! line naming that file, its size and its lines is pasted instead, worded
//! for the agent reading it.
//!
//! Nothing removes these files yet. A sweep of the folders older than a
//! week, at the node's start, would go in [`LongSends::new`].

use std::path::PathBuf;
use std::sync::Arc;

use ahjo_node_kit::drops::Drops;
use anyhow::{Context, Result};

/// The threshold when nothing sets one: `[terminals] send_file_above_kib`,
/// and the app's Settings, start here.
pub const DEFAULT_ABOVE_KIB: u32 = 16;

/// The file each long send is written to, in its folder.
const FILE: &str = "message.txt";

pub struct LongSends {
    drops: Arc<Drops>,
    /// Text longer than this many bytes goes as a file, unless the sender
    /// says otherwise.
    above: usize,
}

impl LongSends {
    /// Long sends written under `dir`, for the service user and `users`,
    /// above `above_kib` KiB unless a sender says otherwise.
    pub fn new(dir: PathBuf, users: Vec<String>, above_kib: u32) -> LongSends {
        LongSends {
            drops: Arc::new(Drops::new(dir, users)),
            above: kib(above_kib),
        }
    }

    /// What is pasted for `text` into a pane of `user`'s server (empty for
    /// the service user's own): the text itself, or, when it is longer than
    /// `above` bytes (the node's threshold when `None`), the line naming the
    /// file it was written to.
    pub async fn pasted(&self, text: String, user: &str, above: Option<usize>) -> Result<String> {
        if text.len() <= above.unwrap_or(self.above) {
            return Ok(text);
        }
        let (bytes, lines) = (text.len(), text.lines().count());
        let (drops, user) = (self.drops.clone(), user.to_owned());
        let path = tokio::task::spawn_blocking(move || drops.write(FILE, &user, text.as_bytes()))
            .await
            .context("writing a long send")?
            .context("writing a long send to a file")?;
        Ok(pointer(&path, bytes, lines))
    }
}

/// `n` KiB in bytes; at least one KiB.
pub fn kib(n: u32) -> usize {
    n.max(1) as usize * 1024
}

/// The line pasted in place of a text of `bytes` and `lines`, which is in
/// the file at `path`.
fn pointer(path: &std::path::Path, bytes: usize, lines: usize) -> String {
    let size = bytes as f64 / 1024.;
    format!(
        "This message is too long to paste ({size:.1} KiB, {lines} {}), so it is in a file: \
         read {} whole and act on it as the message.",
        if lines == 1 { "line" } else { "lines" },
        path.display()
    )
}
