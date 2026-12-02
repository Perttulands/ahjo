//! The corpus checkout: pages read off disk, with the links they make and the
//! pages that link to them.
//!
//! Every page is named by its corpus-relative path with `/` separators. A path
//! that is absolute, climbs out, passes through a dot-folder, or resolves
//! through a symlink to somewhere outside the corpus is refused. Links and
//! backlinks come from one walk of the corpus on each read: nothing is
//! indexed or cached, so the reader always sees the checkout as it is.

use ahjo_brain_contract::{Collection, File, Link, Page, PageRef, Text};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use axum::http::StatusCode;

use super::links::{Index, Reference, references};
use super::page;
use super::refusal::Refusal;

/// The most bytes read from one page: the Brain shows prose, not archives.
pub const PAGE_LIMIT: u64 = 1 << 20;

/// The most pages one read of texts takes: an app asks in batches.
pub const TEXTS_LIMIT: usize = 500;

pub struct Corpus {
    root: PathBuf,
}

/// A page as the walk saw it.
struct Entry {
    page: PageRef,
    references: Vec<Reference>,
    tags: Vec<String>,
}

impl Corpus {
    /// The corpus at `root`, which must be a directory.
    pub fn open(root: &Path) -> Result<Corpus> {
        let root = root
            .canonicalize()
            .with_context(|| format!("brain corpus {}", root.display()))?;
        if !root.is_dir() {
            bail!("brain corpus {} is not a directory", root.display());
        }
        Ok(Corpus { root })
    }

    /// Reads the page at `path`, with its links and backlinks.
    pub fn page(&self, path: &str) -> Result<Page, Refusal> {
        let file = self.resolve(path)?;
        let text = read_page(&file).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Refusal::new(StatusCode::NOT_FOUND, "No such page"),
            _ => Refusal::new(StatusCode::FORBIDDEN, error.to_string()),
        })?;
        let parsed = page::parse(path, &text);
        let entries = self.walk();
        let index = Index::new(
            entries
                .iter()
                .map(|e| (e.page.path.as_str(), e.page.title.as_str())),
        );
        let named = |reference: &Reference| {
            index
                .resolve(&reference.to)
                .map(|at| entries[at].page.clone())
        };
        let mut links: Vec<Link> = Vec::new();
        for reference in references(path, parsed.body) {
            if links.iter().all(|l| l.target != reference.written) {
                links.push(Link {
                    page: named(&reference),
                    target: reference.written,
                });
            }
        }
        let mut backlinks: Vec<PageRef> = entries
            .iter()
            .filter(|e| e.page.path != path)
            .filter(|e| {
                e.references
                    .iter()
                    .any(|r| named(r).is_some_and(|p| p.path == path))
            })
            .map(|e| e.page.clone())
            .collect();
        backlinks.sort_by_key(|p| p.title.to_lowercase());
        let selective_tags: Vec<&String> = parsed
            .tags
            .iter()
            .filter(|tag| {
                entries
                    .iter()
                    .filter(|entry| entry.tags.contains(tag))
                    .count()
                    * 4
                    <= entries.len()
            })
            .collect();
        let mut related: Vec<PageRef> = entries
            .iter()
            .filter(|entry| {
                if entry.page.path == path {
                    return false;
                }
                let linked = links.iter().any(|link| {
                    link.page
                        .as_ref()
                        .is_some_and(|p| p.path == entry.page.path)
                }) || backlinks.iter().any(|p| p.path == entry.page.path);
                linked || selective_tags.iter().any(|tag| entry.tags.contains(tag))
            })
            .map(|entry| entry.page.clone())
            .collect();
        related.sort_by_key(|p| p.title.to_lowercase());
        Ok(Page {
            path: path.to_owned(),
            file: self.root.join(path).display().to_string(),
            title: parsed.title,
            kind: parsed.kind,
            summary: parsed.summary,
            front: text[..text.len() - parsed.body.len()].to_owned(),
            body: parsed.body.to_owned(),
            links,
            related,
            backlinks,
            updated: String::new(),
            author: String::new(),
            history: Vec::new(),
            history_error: None,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The corpus's top-level folders with their page counts, by name.
    pub fn collections(&self) -> Vec<Collection> {
        let mut counts: Vec<Collection> = Vec::new();
        let Ok(listing) = fs::read_dir(&self.root) else {
            return counts;
        };
        for item in listing.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if !name.starts_with('.') && item.file_type().is_ok_and(|k| k.is_dir()) {
                counts.push(Collection { name, pages: 0 });
            }
        }
        for (_, path) in self.files() {
            let top = path.split_once('/').map(|(top, _)| top);
            if let Some(c) = counts.iter_mut().find(|c| Some(c.name.as_str()) == top) {
                c.pages += 1;
            }
        }
        counts.sort_by(|a, b| a.name.cmp(&b.name));
        counts
    }

    /// The pages of one collection, by path.
    pub fn collection(&self, name: &str) -> Result<Vec<PageRef>, Refusal> {
        if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) {
            return Err(Refusal::new(StatusCode::FORBIDDEN, "No such collection"));
        }
        if !self.root.join(name).is_dir() {
            return Err(Refusal::new(StatusCode::NOT_FOUND, "No such collection"));
        }
        let prefix = format!("{name}/");
        Ok(self
            .files()
            .into_iter()
            .filter(|(_, path)| path.starts_with(&prefix))
            .filter_map(|(file, path)| reference(&file, path))
            .collect())
    }

    /// What the page at `path` is called, if it is there.
    pub fn page_ref(&self, path: &str) -> Option<PageRef> {
        reference(&self.resolve(path).ok()?, path.to_owned())
    }

    /// The file a page names, which must be there.
    pub fn existing(&self, path: &str) -> Result<PathBuf, Refusal> {
        let file = self.resolve(path)?;
        match file.is_file() {
            true => Ok(file),
            false => Err(Refusal::new(StatusCode::NOT_FOUND, "No such page")),
        }
    }

    /// The file a corpus-relative page path names, inside the corpus.
    fn resolve(&self, path: &str) -> Result<PathBuf, Refusal> {
        let outside = || Refusal::new(StatusCode::FORBIDDEN, "That path is outside the corpus");
        let relative = Path::new(path);
        let plain = relative.components().all(|c| match c {
            Component::Normal(part) => !part.to_string_lossy().starts_with('.'),
            _ => false,
        });
        if path.is_empty() || path.contains('\\') || !plain {
            return Err(outside());
        }
        if page::strip_md(path) == path {
            return Err(Refusal::new(
                StatusCode::BAD_REQUEST,
                "A page is a .md file",
            ));
        }
        let file = self.root.join(relative);
        match file.canonicalize() {
            Ok(real) if real.starts_with(&self.root) => Ok(real),
            Ok(_) => Err(outside()),
            Err(_) => Err(Refusal::new(StatusCode::NOT_FOUND, "No such page")),
        }
    }

    /// Every page file, with its size and when it last changed.
    pub fn listing(&self) -> Vec<File> {
        self.files()
            .into_iter()
            .filter_map(|(file, path)| {
                let meta = fs::metadata(&file).ok()?;
                let modified = meta
                    .modified()
                    .ok()?
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()?
                    .as_nanos() as u64;
                Some(File {
                    path,
                    size: meta.len(),
                    modified,
                })
            })
            .collect()
    }

    /// The whole texts of the pages at `paths`; one not there is left out.
    pub fn texts(&self, paths: &[String]) -> Result<Vec<Text>, Refusal> {
        if paths.len() > TEXTS_LIMIT {
            return Err(Refusal::new(
                StatusCode::BAD_REQUEST,
                format!("At most {TEXTS_LIMIT} pages at a time"),
            ));
        }
        let mut texts = Vec::with_capacity(paths.len());
        for path in paths {
            let file = match self.existing(path) {
                Ok(file) => file,
                Err(r) if r.status == StatusCode::NOT_FOUND => continue,
                Err(r) => return Err(r),
            };
            if let Ok(text) = read_page(&file) {
                texts.push(Text {
                    path: path.clone(),
                    text,
                });
            }
        }
        Ok(texts)
    }

    /// Every page in the corpus, by path. Dot-folders and symlinks are left
    /// out, as Citadel leaves them out of its index.
    fn walk(&self) -> Vec<Entry> {
        self.files()
            .into_iter()
            .filter_map(|(file, path)| {
                let text = read_page(&file).ok()?;
                let parsed = page::parse(&path, &text);
                Some(Entry {
                    references: references(&path, parsed.body),
                    tags: parsed.tags,
                    page: PageRef {
                        title: parsed.title,
                        kind: parsed.kind,
                        path,
                    },
                })
            })
            .collect()
    }

    /// Every page file and its corpus-relative path, by path.
    fn files(&self) -> Vec<(PathBuf, String)> {
        let mut files = Vec::new();
        let mut folders = vec![(self.root.clone(), String::new())];
        while let Some((folder, prefix)) = folders.pop() {
            let Ok(listing) = fs::read_dir(&folder) else {
                continue;
            };
            for item in listing.flatten() {
                let name = item.file_name().to_string_lossy().into_owned();
                let Ok(kind) = item.file_type() else { continue };
                if name.starts_with('.') {
                    continue;
                }
                let path = format!("{prefix}{name}");
                if kind.is_dir() {
                    folders.push((item.path(), format!("{path}/")));
                } else if kind.is_file() && page::strip_md(&name) != name {
                    files.push((item.path(), path));
                }
            }
        }
        files.sort_by(|a, b| a.1.cmp(&b.1));
        files
    }
}

impl Corpus {
    /// Every page that links to the page at `path`, by its path: any page
    /// file in the checkout, dot-folders included (not `.git`), linking in
    /// its body or its front matter, by the page's path, slug, title or one
    /// of its aliases, in any case. Where two pages share a slug a link to
    /// it counts for both: a removal is refused rather than guessed at.
    pub fn linking(&self, path: &str) -> Result<Vec<String>, Refusal> {
        let file = self.existing(path)?;
        let text =
            read_page(&file).map_err(|e| Refusal::new(StatusCode::FORBIDDEN, e.to_string()))?;
        let parsed = page::parse(path, &text);
        let slug = page::slug_of_path(path).to_lowercase();
        let mut names = vec![slug.clone(), parsed.title.to_lowercase()];
        names.extend(parsed.aliases.iter().map(|a| a.to_lowercase()));
        let names_it = |written: &str| {
            let written = written.trim().to_lowercase();
            let last = page::strip_md(written.rsplit('/').next().unwrap_or(&written)).to_owned();
            names.contains(&written) || names.contains(&last)
        };
        let mut linking = Vec::new();
        let mut folders = vec![(self.root.clone(), String::new())];
        while let Some((folder, prefix)) = folders.pop() {
            let listing = fs::read_dir(&folder).map_err(|e| {
                Refusal::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("{}: {e}", folder.display()),
                )
            })?;
            for item in listing.flatten() {
                let name = item.file_name().to_string_lossy().into_owned();
                let Ok(kind) = item.file_type() else { continue };
                let other = format!("{prefix}{name}");
                if kind.is_dir() && name != ".git" {
                    folders.push((item.path(), format!("{other}/")));
                } else if kind.is_file() && page::strip_md(&name) != name && other != path {
                    let Ok(text) = read_page(&item.path()) else {
                        continue;
                    };
                    let links = references(&other, &text).into_iter().any(|r| match r.to {
                        super::links::Target::Wiki(written) => names_it(&written),
                        super::links::Target::File(to) => {
                            to == path || page::slug_of_path(&to).to_lowercase() == slug
                        }
                    });
                    if links {
                        linking.push(other);
                    }
                }
            }
        }
        linking.sort();
        Ok(linking)
    }
}

/// The page in `file`, at `path`, by its title and kind.
fn reference(file: &Path, path: String) -> Option<PageRef> {
    let text = read_page(file).ok()?;
    let parsed = page::parse(&path, &text);
    Some(PageRef {
        title: parsed.title,
        kind: parsed.kind,
        path,
    })
}

fn read_page(file: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(PAGE_LIMIT)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
