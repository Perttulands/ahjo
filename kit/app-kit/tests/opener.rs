//! A popup a key opens against a thing: it opens once the thing is drawn,
//! and one whose thing is not drawn is missed, never opened later.

use ahjo_app_kit::popup::Opener;
use gpui::{Context, IntoElement, Render, TestAppContext, Window, div, prelude::*, px};
use std::cell::RefCell;
use std::rc::Rc;

struct Thing {
    opener: Opener,
    drawn: bool,
}

impl Render for Thing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let thing = div().relative().w(px(40.)).h(px(20.));
        div()
            .size_full()
            .when(self.drawn, |d| d.child(thing.child(self.opener.track())))
    }
}

#[derive(Debug, PartialEq)]
enum Heard {
    Opened,
    Missed,
}

fn ask(
    cx: &mut gpui::VisualTestContext,
    thing: &gpui::Entity<Thing>,
    heard: &Rc<RefCell<Vec<Heard>>>,
) {
    let opener = thing.read_with(cx, |t, _| t.opener.clone());
    let (opened, missed) = (heard.clone(), heard.clone());
    cx.update(|window, cx| {
        opener.when_drawn(
            window,
            cx,
            move |_, _, _| opened.borrow_mut().push(Heard::Opened),
            move |_, _| missed.borrow_mut().push(Heard::Missed),
        )
    });
    cx.run_until_parked();
}

#[gpui::test]
fn it_opens_against_a_drawn_thing_and_is_missed_without_one(cx: &mut TestAppContext) {
    let (thing, cx) = cx.add_window_view(|_, _| Thing {
        opener: Opener::default(),
        drawn: true,
    });
    let heard = Rc::new(RefCell::new(vec![]));
    ask(cx, &thing, &heard);
    assert_eq!(*heard.borrow(), [Heard::Opened]);

    // Not drawn: missed, and drawing it later opens nothing.
    heard.borrow_mut().clear();
    thing.update(cx, |t, cx| {
        t.drawn = false;
        cx.notify();
    });
    ask(cx, &thing, &heard);
    assert!(heard.borrow().is_empty(), "it waits a moment");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(*heard.borrow(), [Heard::Missed]);
    thing.update(cx, |t, cx| {
        t.drawn = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(*heard.borrow(), [Heard::Missed], "nothing opened later");

    // Cancelled before the draw: missed, once.
    heard.borrow_mut().clear();
    let opener = thing.read_with(cx, |t, _| t.opener.clone());
    let (opened, missed) = (heard.clone(), heard.clone());
    cx.update(|window, cx| {
        opener.when_drawn(
            window,
            cx,
            move |_, _, _| opened.borrow_mut().push(Heard::Opened),
            move |_, _| missed.borrow_mut().push(Heard::Missed),
        );
        opener.cancel(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(*heard.borrow(), [Heard::Missed]);
}
