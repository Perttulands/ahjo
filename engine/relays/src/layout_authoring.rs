//! Revision-associated canvas positions and wire lanes.
use crate::{Error, Store};
use ahjo_relay_model::{Layout, LayoutEdit, LayoutPatch};
use toml_edit::{DocumentMut, value};

impl Store {
    pub fn layout_edit(&self, selector: &str) -> Result<LayoutEdit, Error> {
        let scope = crate::write::locks(self.root(), "scope");
        let _reference_guard = scope.references.read().unwrap_or_else(|e| e.into_inner());
        let slug = self.resolve(selector)?;
        let locks = crate::write::locks(self.root(), &format!("relay:{slug}"));
        let _document_guard = locks.document.lock().unwrap_or_else(|e| e.into_inner());
        if self.resolve(selector)? != slug {
            return Err(Error::new("conflict", "relay selector changed"));
        }
        self.layout_edit_locked(&slug)
    }
    fn layout_edit_locked(&self, slug: &str) -> Result<LayoutEdit, Error> {
        let relay = self.read_relay(slug)?;
        let path = self
            .root()
            .join("layout")
            .join(format!("{slug}.layout.toml"));
        match crate::links::read_definition(&path) {
            Ok(raw) => {
                let layout = Layout::parse(&raw)?;
                if layout.relay_id != relay.id {
                    return Err(Error::new("conflict", "layout belongs to another relay"));
                }
                Ok(LayoutEdit {
                    layout,
                    etag: crate::authoring::etag(&raw),
                })
            }
            Err(error) if error.code == "not_found" => Ok(LayoutEdit {
                layout: Layout {
                    schema: ahjo_relay_model::LAYOUT_SCHEMA,
                    relay_id: relay.id,
                    relay_rev: relay.rev,
                    ..Layout::default()
                },
                etag: "*".into(),
            }),
            Err(e) => Err(e),
        }
    }
    pub fn patch_layout(
        &self,
        selector: &str,
        expected_etag: &str,
        patch: LayoutPatch,
    ) -> Result<LayoutEdit, Error> {
        let scope = crate::write::locks(self.root(), "scope");
        let _reference_guard = scope.references.read().unwrap_or_else(|e| e.into_inner());
        let slug = self.resolve(selector)?;
        let locks = crate::write::locks(self.root(), &format!("relay:{slug}"));
        let _document_guard = locks.document.lock().unwrap_or_else(|e| e.into_inner());
        if self.resolve(selector)? != slug {
            return Err(Error::new("conflict", "relay selector changed"));
        }
        let relay = self.read_relay(&slug)?;
        let current = self.layout_edit_locked(&slug)?;
        if expected_etag.is_empty() {
            return Err(Error::new(
                "precondition_required",
                "layout ETag is required",
            ));
        }
        if current.etag == "*" && (expected_etag != "*" || matches!(patch, LayoutPatch::Wires(_))) {
            return Err(Error::new("not_found", "layout"));
        }
        if current.etag != expected_etag {
            return Err(Error::new("conflict", "layout changed"));
        }
        let path = self
            .root()
            .join("layout")
            .join(format!("{slug}.layout.toml"));
        let mut doc: DocumentMut =
            if expected_etag == "*" {
                let mut doc = DocumentMut::new();
                doc["schema"] = value(ahjo_relay_model::LAYOUT_SCHEMA);
                doc
            } else {
                crate::links::read_definition(&path)?.parse().map_err(
                    |e: toml_edit::TomlError| Error::new("invalid_definition", e.to_string()),
                )?
            };
        crate::write::table_arrays(
            &mut doc,
            match &patch {
                LayoutPatch::Cards(_) | LayoutPatch::Arranged(_) => &["card"],
                LayoutPatch::Wires(_) => &["wire"],
            },
        );
        match &patch {
            LayoutPatch::Cards(_) => crate::write::set(doc.as_table_mut(), "by_hand", value(true)),
            LayoutPatch::Arranged(_) => {
                doc.remove("by_hand");
            }
            LayoutPatch::Wires(_) => {}
        }
        match patch {
            LayoutPatch::Cards(cards) | LayoutPatch::Arranged(cards) => {
                for node in cards {
                    if node.id.is_empty() {
                        continue;
                    }
                    if let Some(table) = entry(&mut doc, "card", &node.id) {
                        crate::write::set(table, "x", value(node.x));
                        crate::write::set(table, "y", value(node.y));
                    } else {
                        crate::authoring_create::append(&mut doc, "card", &node)?;
                    }
                }
            }
            LayoutPatch::Wires(wires) => {
                for wire in wires {
                    if wire.id.is_empty() {
                        continue;
                    }
                    if let Some(table) = entry(&mut doc, "wire", &wire.id) {
                        crate::write::set(table, "lane", value(wire.lane));
                    } else {
                        crate::authoring_create::append(&mut doc, "wire", &wire)?;
                    }
                }
            }
        }
        crate::write::set(doc.as_table_mut(), "relay_id", toml_edit::value(relay.id));
        crate::write::set(doc.as_table_mut(), "relay_rev", toml_edit::value(relay.rev));
        crate::write::set(
            doc.as_table_mut(),
            "updated_at",
            toml_edit::value(crate::authoring::now()?),
        );
        let raw = doc.to_string();
        let layout = Layout::parse(&raw)?;
        crate::write::atomic(&path, raw.as_bytes()).map_err(crate::error::io)?;
        Ok(LayoutEdit {
            layout,
            etag: crate::authoring::etag(&raw),
        })
    }
}

fn entry<'a>(doc: &'a mut DocumentMut, key: &str, id: &str) -> Option<&'a mut toml_edit::Table> {
    doc.get_mut(key)?
        .as_array_of_tables_mut()?
        .iter_mut()
        .find(|table| table.get("id").and_then(toml_edit::Item::as_str) == Some(id))
}
