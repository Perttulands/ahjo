//! A project's world: what the Desk wears around that project's asks, so
//! the user knows whose an ask is without reading a tag (`DESIGN.md`, Each
//! project is a world). Each desk declares its own at `/api/world`: a
//! painting, its grounds, line and inks, and its display type. The colours
//! that mean something (what acts, what waits, done, failed, running) stay
//! the theme's in every world, and the surface where a picture is judged
//! stays the theme's too.

use crate::desk::WorldGiven;
use ahjo_app_kit::theme::{Theme, luminance, mix, rgb};
use gpui::{Hsla, RenderImage, SharedString};
use std::sync::Arc;

/// How far a world's second ink stands from its first towards its dim.
const TEXT2: f32 = 0.35;

#[derive(Clone)]
pub struct World {
    pub name: String,
    pub ground: Hsla,
    pub raised: Hsla,
    pub line: Hsla,
    pub ink: Hsla,
    text2: Hsla,
    pub dim: Hsla,
    /// The first of the world's type families installed here; none
    /// installed leaves the theme's reading type.
    pub display: Option<SharedString>,
    /// Its painting once it has come; a world without one is its colours
    /// alone.
    pub painting: Option<Arc<RenderImage>>,
}

impl World {
    /// The world a desk gave, its type found among `installed`. A desk
    /// that gives no colours, or one that does not read, has no world: its
    /// asks wear the theme.
    pub fn of(given: &WorldGiven, installed: &[String]) -> Option<World> {
        let [ground, raised, line, ink, dim] = [
            &given.ground,
            &given.raised,
            &given.line,
            &given.ink,
            &given.dim,
        ]
        .map(|c| hex(c));
        let (ground, raised, line, ink, dim) = (ground?, raised?, line?, ink?, dim?);
        Some(World {
            name: given.name.clone(),
            ground: rgb(ground),
            raised: rgb(raised),
            line: rgb(line),
            ink: rgb(ink),
            text2: rgb(mix(ink, dim, TEXT2)),
            dim: rgb(dim),
            display: given
                .display
                .iter()
                .find(|f| installed.iter().any(|i| i == *f))
                .map(|f| SharedString::from(f.clone())),
            painting: None,
        })
    }

    /// `t` in this world: its grounds, line and inks, and `t`'s meanings.
    pub fn theme(&self, t: &Theme) -> Theme {
        let mut w = t.clone();
        w.light = luminance(self.ground) > 0.5;
        w.bg = self.ground;
        w.surface = self.ground;
        w.raised = self.raised;
        w.divider = self.line;
        w.text = self.ink;
        w.text2 = self.text2;
        w.dim = self.dim;
        w
    }
}

/// `#rrggbb` as a colour.
fn hex(c: &str) -> Option<u32> {
    let digits = c.strip_prefix('#').filter(|d| d.len() == 6)?;
    u32::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given() -> WorldGiven {
        WorldGiven {
            name: "Korpi".into(),
            ground: "#0e1712".into(),
            raised: "#15211a".into(),
            line: "#25362a".into(),
            ink: "#ede6d4".into(),
            dim: "#9eaa92".into(),
            display: vec!["Palatino Linotype".into(), "Georgia".into()],
            painting: true,
        }
    }

    #[test]
    fn a_world_takes_the_first_installed_type_and_keeps_the_meanings() {
        let w = World::of(&given(), &["Arial".into(), "Georgia".into()]).unwrap();
        assert_eq!(w.display.as_deref(), Some("Georgia"));
        let t = Theme::default();
        let in_world = w.theme(&t);
        assert_eq!((in_world.surface, in_world.text), (w.ground, w.ink));
        assert_eq!(
            (
                in_world.accent,
                in_world.needs,
                in_world.done,
                in_world.error
            ),
            (t.accent, t.needs, t.done, t.error)
        );
        assert!(!in_world.light);
    }

    #[test]
    fn a_desk_without_colours_or_with_one_unread_has_no_world() {
        assert!(World::of(&WorldGiven::default(), &[]).is_none());
        let bad = WorldGiven {
            ink: "white".into(),
            ..given()
        };
        assert!(World::of(&bad, &[]).is_none());
        let none = World::of(&given(), &[]).unwrap();
        assert!(none.display.is_none());
    }
}
