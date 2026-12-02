//! Brain: the context corpus. Search goes through Context Citadel; pages are
//! read from the corpus checkout, with the links they make, the pages that
//! link to them and their history in git. The user's own edits and
//! removals are written by Citadel, the brain's one writer, each a commit
//! that `brain check` passed. Either half may be left unconfigured, and
//! then says so; without Citadel the corpus is only read.
//!
//! Commands expose search, page reads and writes, and remote corpus copies.

mod citadel;
mod corpus;
mod history;
mod links;
mod page;
mod refusal;

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use axum::http::StatusCode;

pub use ahjo_brain_contract::{
    Change, Collection, Commit, File, Found, Listed, Page, PageRef, Text,
};

pub use refusal::{Refusal, code as refusal_code};

/// How many commits the changes read when not asked, and at most.
const CHANGES_DEFAULT: usize = 30;
const CHANGES_LIMIT: usize = 200;

/// Where this node's corpus and search are.
pub struct Brain {
    corpus: Option<Arc<corpus::Corpus>>,
    citadel: Option<citadel::Citadel>,
    /// One write at a time, held until Citadel answers: each checks the
    /// page's base before it writes.
    saving: Arc<tokio::sync::Mutex<()>>,
}

/// What git could read, and why not the rest: a corpus git refused and one
/// with nothing in it differ only by `error`.
#[derive(Debug)]
pub struct Read<T> {
    pub found: T,
    pub error: Option<String>,
}

impl Brain {
    /// The Brain over the corpus checkout at `corpus`, searched through the
    /// Citadel at `citadel` (`http://host:port`). A root that is not a
    /// directory or a URL Ahjo cannot reach is an error now rather than at
    /// the first search.
    pub fn new(corpus: Option<&Path>, citadel: Option<&str>) -> Result<Brain> {
        Ok(Brain {
            corpus: corpus.map(corpus::Corpus::open).transpose()?.map(Arc::new),
            citadel: citadel.map(citadel::Citadel::new).transpose()?,
            saving: Arc::default(),
        })
    }

    /// Searches through Citadel, as the Brain tab's search does.
    pub async fn search(&self, query: &str) -> Result<Vec<Found>, Refusal> {
        let Some(citadel) = &self.citadel else {
            return Err(unconfigured(
                "No Citadel is configured for search ([brain].citadel)",
            ));
        };
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        citadel.search(query.trim()).await
    }

    /// One page of the corpus, as the Brain tab's reader shows it, with its
    /// history.
    pub async fn page(&self, path: &str) -> Result<Page, Refusal> {
        let corpus = self.corpus()?;
        let owned = path.to_owned();
        let mut page = blocking(corpus.clone(), move |c| c.page(&owned)).await?;
        let (history, error) = history::page(corpus.root(), &page.path).await;
        if let Some(last) = history.first() {
            page.updated = last.time.clone();
            page.author = last.author.clone();
        }
        page.history = history;
        page.history_error = error;
        Ok(page)
    }

    /// Has Citadel write the page at `path` and commit it, with `summary` as
    /// its message (`Edit <path>` when empty).
    pub async fn save(
        &self,
        path: &str,
        text: &str,
        summary: &str,
        base: Option<&str>,
    ) -> Result<Commit, Refusal> {
        let corpus = self.corpus()?;
        let citadel = self.writer()?;
        if text.len() as u64 > corpus::PAGE_LIMIT {
            let why = "A page is at most 1 MiB, which the reader reads";
            return Err(Refusal::new(StatusCode::PAYLOAD_TOO_LARGE, why));
        }
        let owned = path.to_owned();
        blocking(corpus.clone(), move |c| c.existing(&owned)).await?;
        let message = match summary.trim() {
            "" => format!("Edit {path}"),
            given => given.to_owned(),
        };
        let one = self.saving.clone().lock_owned().await;
        unchanged_since(corpus.root(), path, base, "saving").await?;
        let (root, path, text) = (corpus.root().to_owned(), path.to_owned(), text.to_owned());
        finished(async move {
            let _one = one;
            citadel.write(&root, &path, &text, &message).await?;
            latest(&root, &path).await.map(Option::unwrap_or_default)
        })
        .await
    }

    /// Has Citadel remove the page at `path` and commit the removal alone,
    /// with `summary` as its message. Refused while another page links to
    /// it, naming those pages: their links are fixed first.
    pub async fn delete(
        &self,
        path: &str,
        summary: &str,
        base: Option<&str>,
    ) -> Result<Commit, Refusal> {
        let corpus = self.corpus()?;
        let citadel = self.writer()?;
        if summary.trim().is_empty() {
            let why = "Say why the page goes (superseded by, abandoned, merged into)";
            return Err(Refusal::new(StatusCode::BAD_REQUEST, why));
        }
        let owned = path.to_owned();
        blocking(corpus.clone(), move |c| c.existing(&owned)).await?;
        let one = self.saving.clone().lock_owned().await;
        unchanged_since(corpus.root(), path, base, "deleting").await?;
        let kept = history::git(
            corpus.root(),
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
        )
        .await
        .map_err(|why| Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, why))?;
        let owned = path.to_owned();
        let linking = blocking(corpus.clone(), move |c| c.linking(&owned, &kept)).await?;
        if !linking.is_empty() {
            return Err(Refusal::new(
                StatusCode::CONFLICT,
                format!(
                    "{path} is still linked to from {}; remove or redirect those links first",
                    linking.join(", ")
                ),
            ));
        }
        let (root, path, message) = (
            corpus.root().to_owned(),
            path.to_owned(),
            summary.trim().to_owned(),
        );
        finished(async move {
            let _one = one;
            citadel.delete(&root, &path, &message).await?;
            latest(&root, &path).await?.ok_or_else(|| {
                let why = format!("git has no commit removing {path}");
                Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, why)
            })
        })
        .await
    }

    /// The Citadel that writes the corpus.
    fn writer(&self) -> Result<citadel::Citadel, Refusal> {
        self.citadel.clone().ok_or_else(|| {
            unconfigured(
                "Brain writes go through Citadel, and none is configured ([brain].citadel)",
            )
        })
    }

    /// The corpus's collections with their page counts.
    pub async fn collections(&self) -> Result<Vec<Collection>, Refusal> {
        blocking(self.corpus()?, |c| Ok(c.collections())).await
    }

    /// One collection's pages, each with when it last changed and by whom.
    pub async fn collection(&self, name: &str) -> Result<Read<Vec<Listed>>, Refusal> {
        let corpus = self.corpus()?;
        let owned = name.to_owned();
        let pages = blocking(corpus.clone(), move |c| c.collection(&owned)).await?;
        let (last, error) = history::last_changes(corpus.root(), name).await;
        let found = pages
            .into_iter()
            .map(|page| {
                let commit = last.get(&page.path).cloned().unwrap_or_default();
                Listed {
                    page,
                    updated: commit.time,
                    author: commit.author,
                }
            })
            .collect();
        Ok(Read { found, error })
    }

    /// The newest `limit` commits, each with the pages it touched that are
    /// still in the corpus, by title.
    pub async fn changes(&self, limit: Option<usize>) -> Result<Read<Vec<Change>>, Refusal> {
        let corpus = self.corpus()?;
        let limit = limit.unwrap_or(CHANGES_DEFAULT).min(CHANGES_LIMIT);
        let (log, error) = history::changes(corpus.root(), limit).await;
        let found = blocking(corpus, move |c| {
            Ok(log
                .into_iter()
                .map(|change| Change {
                    pages: change.files.iter().filter_map(|f| c.page_ref(f)).collect(),
                    commit: change.commit,
                })
                .collect())
        })
        .await?;
        Ok(Read { found, error })
    }

    /// Every page file with its size and when it last changed.
    pub async fn files(&self) -> Result<Vec<File>, Refusal> {
        blocking(self.corpus()?, |c| Ok(c.listing())).await
    }

    /// The whole texts of the pages at `paths`, at most
    /// [`corpus::TEXTS_LIMIT`] at a time; one not there is left out.
    pub async fn texts(&self, paths: Vec<String>) -> Result<Vec<Text>, Refusal> {
        blocking(self.corpus()?, move |c| c.texts(&paths)).await
    }

    fn corpus(&self) -> Result<Arc<corpus::Corpus>, Refusal> {
        self.corpus
            .clone()
            .ok_or_else(|| unconfigured("No corpus is configured ([brain].corpus)"))
    }
}

/// Refuses, before `doing` the page at `path`, when `base` is given and is
/// not the page's newest commit.
async fn unchanged_since(
    root: &Path,
    path: &str,
    base: Option<&str>,
    doing: &str,
) -> Result<(), Refusal> {
    let Some(base) = base else {
        return Ok(());
    };
    let (history, error) = history::page(root, path).await;
    if let Some(error) = error {
        return Err(Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, error));
    }
    let current = history.first().map_or("", |commit| commit.hash.as_str());
    if current != base {
        return Err(Refusal::new(
            StatusCode::CONFLICT,
            format!("{path} changed since the base revision; read it again before {doing}"),
        ));
    }
    Ok(())
}

/// Runs a read of the corpus off the async threads.
async fn blocking<T: Send + 'static>(
    corpus: Arc<corpus::Corpus>,
    read: impl FnOnce(&corpus::Corpus) -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(move || read(&corpus))
        .await
        .unwrap_or_else(|error| {
            Err(Refusal::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                error.to_string(),
            ))
        })
}

/// Runs a write to its end even when the caller stops waiting, so the
/// next write, waiting for the lock it holds, sees what it did.
async fn finished<T: Send + 'static>(
    write: impl std::future::Future<Output = Result<T, Refusal>> + Send + 'static,
) -> Result<T, Refusal> {
    tokio::spawn(write)
        .await
        .map_err(|error| Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
}

/// The newest commit to the page at `path`, as git now reads it.
async fn latest(root: &Path, path: &str) -> Result<Option<Commit>, Refusal> {
    match history::page(root, path).await {
        (_, Some(error)) => Err(Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, error)),
        (history, None) => Ok(history.into_iter().next()),
    }
}

fn unconfigured(message: &str) -> Refusal {
    Refusal::new(StatusCode::SERVICE_UNAVAILABLE, message)
}
