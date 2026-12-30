//! The calendar of the clock with the lists: a week that opens into the month, and with it what waits and what is to be done.
use super::home::{calendar, list_body, nothing, row_height, rows, EVENT, EVENTS, PAD, SHORT, WEEKS};
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

/// As wide as the calendar is on its own, with a list below it.
const NARROW: f32 = 384.0;
/// And with two of them next to each other.
const WIDE: f32 = 600.0;
const GAP: f32 = 12.0;
/// The name of a list, and the space below it.
const HEAD: f32 = 34.0;
/// How tall a list is where there is room.
const LIST: f32 = 200.0;

/// Those that are not switched off in the settings of the panel.
fn lists(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.notifications, Tab::Notes), (h.todo, Tab::Todo)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
struct Plan {
    /// The whole month needs all of the height, so the lists stand beside it.
    beside: bool,
    events: usize,
    size: (f32, f32),
}
fn calendar_height(weeks: usize, events: usize) -> f32 {
    34.0 + 22.0 + weeks as f32 * 40.0 + 8.0 + events as f32 * EVENT + 8.0 + 40.0
}
fn plan(st: &State, ctx: Ctx) -> Plan {
    let (on, frame) = (lists(st).len(), PAD * 2.0 - 4.0);
    let (weeks, room) = (if st.month { WEEKS } else { 1 }, crate::layout::room(st, ctx) - frame);
    let least = if on > 0 { GAP + HEAD + SHORT } else { 0.0 };
    let beside = on > 0 && calendar_height(weeks, 1) + least > room;
    let below = if beside { 0.0 } else { least };
    let more = ((room - below - calendar_height(weeks, 1)) / EVENT).max(0.0) as usize;
    let events = st.agenda(st.day).len().clamp(1, EVENTS).min(1 + more);
    let all = calendar_height(weeks, events);
    let size = if beside {
        (NARROW + GAP + NARROW - 2.0 * PAD, all + frame)
    } else {
        let list = if on > 0 { GAP + HEAD + (room - all - GAP - HEAD).clamp(SHORT, LIST) } else { 0.0 };
        (if on > 1 { WIDE } else { NARROW }, all + list + frame)
    };
    Plan { beside, events, size }
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let (w, h) = plan(st, ctx).size;
    (w, h.min(ctx.h - 24.0))
}
pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let (plan, on) = (plan(st, ui.ctx), lists(st));
    let mut a = ui.p.area().inset(PAD, PAD);
    a.h += 4.0;
    let weeks = st.month.then_some(WEEKS);
    let places: Vec<Rect> = if plan.beside {
        let month = a.cut_left(NARROW - 2.0 * PAD);
        calendar(ui, month, plan.events, weeks, true);
        a.cut_left(GAP);
        let h = (a.h - GAP * (on.len() - 1) as f32) / on.len() as f32;
        (0..on.len()).map(|i| rect(a.x, a.y + i as f32 * (h + GAP), a.w, h)).collect()
    } else {
        let month = a.cut_top(calendar_height(weeks.unwrap_or(1), plan.events));
        calendar(ui, month, plan.events, weeks, true);
        a.cut_top(GAP);
        a.columns(on.len(), 2.0 * GAP)
    };
    for (i, (t, r)) in on.into_iter().zip(places).enumerate() {
        let body = list(ui, t, r);
        *(if i == 0 { &mut ui.out.body } else { &mut ui.out.side }) = body;
    }
}
/// One of the lists with what stays where it is: its name, and the field to add something. Returns the part that scrolls.
fn list(ui: &mut Ui, t: Tab, mut a: Rect) -> Option<(Rect, f32)> {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(HEAD);
    head.h -= 6.0;
    let (name, n) = match t {
        Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
        _ => (tr("Notifications"), st.unread()),
    };
    let n_rows = rows(st, t);
    if t == Tab::Notes && n_rows > 0 {
        let label = tr("Clear everything");
        let w = ui.p.measure(label, 13.0, 600) + 24.0;
        let name_w = ui.p.measure(name, 13.0, 600) + 30.0;
        if w + name_w <= head.w {
            ui.button(head.cut_right(w), None, label, Kind::Normal, Act::NotesClear);
        } else {
            ui.icon_button(head.cut_right(28.0), g::DELETE, label, Act::NotesClear);
        }
    }
    ui.text(&if n > 0 { format!("{name}  {n}") } else { name.to_string() }, head, 13.0, 600, c.text);
    if t == Tab::Todo {
        ui.field(a.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
        a.cut_bottom(6.0);
    }
    if n_rows == 0 {
        nothing(ui, a, t);
        return None;
    }
    Some((a, n_rows as f32 * row_height(t)))
}
/// The rows of the first list.
pub fn body(ui: &mut Ui) {
    if let Some(t) = lists(ui.st).first() {
        list_body(ui, *t);
    }
}
/// And of the second one.
pub fn side(ui: &mut Ui) {
    if let Some(t) = lists(ui.st).get(1) {
        list_body(ui, *t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_core::config::Edge;
    use smooth_core::date::Date;

    fn full() -> State {
        let mut st = state();
        st.cfg.home.clock_lists = true;
        st.day = Date::new(2026, 8, 14);
        st.own = (8..14).map(|h| smooth_core::store::OwnEvent { id: 0, title: "Lunch".into(), start: st.day.at(h * 60) }).collect();
        st.todos = (0..20).map(|i| smooth_core::store::Todo { id: i, text: format!("{i}"), done: false, day: st.day }).collect();
        st.notes = (1..=9)
            .map(|id| smooth_platform::notify::Note {
                id,
                app: format!("Mail {id}"),
                aumid: String::new(),
                title: "Hi".into(),
                body: String::new(),
                at: 0,
                face: None,
                click: None,
                source: None,
                tray: None,
                asks: false,
            })
            .collect();
        st
    }
    #[test]
    fn both_lists_are_of_use_on_every_screen() {
        let easel = Easel::new();
        let mut st = full();
        for h in [1080.0, 864.0, 768.0, 720.0, 617.0, 540.0] {
            for (month, floating, edge) in [false, true].into_iter().flat_map(|m| [(m, false, Edge::Bottom), (m, true, Edge::Bottom), (m, false, Edge::Left)]) {
                (st.month, st.cfg.bar.floating_panels, st.cfg.bar.edge) = (month, floating, edge);
                let ctx = screen(h);
                let (w, tall) = size(&st, ctx);
                let what = format!("{h}, month {month}, floating {floating}, {edge:?}: {w}×{tall}");
                assert!(tall <= crate::layout::room(&st, ctx) && w <= ctx.w - 24.0, "{what}");
                let out = easel.draw(&st, ctx, (w, tall), draw);
                assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Day(_)) && matches!(s.role, Role::Radio(_))).count(), if month { 42 } else { 7 }, "{what}");
                let (notes, todos) = (out.body.unwrap(), out.side.unwrap());
                for (r, all) in [notes, todos] {
                    assert!(r.h >= 78.0 && all > r.h && r.right() <= w && r.bottom() <= tall - PAD / 2.0, "{what}: {r:?}");
                }
                for f in [Field::Todo, Field::Agenda] {
                    let r = out.spots.iter().find(|s| matches!(s.act, Act::Field(x) if x == f)).unwrap().r;
                    assert!(r.h >= 36.0 && r.bottom() <= tall - PAD / 2.0, "{what}: {f:?} {r:?}");
                    let over = |b: Rect| r.x < b.right() && r.right() > b.x && r.y < b.bottom() && r.bottom() > b.y;
                    assert!(!over(notes.0) && !over(todos.0), "it stays while they scroll");
                }
            }
        }
    }
    #[test]
    fn the_leaves_are_as_long_as_what_is_seen() {
        let mut st = full();
        assert!(!st.whole_month(&What::Calendar) && !st.whole_month(&What::Home));
        st.month = true;
        assert!(st.whole_month(&What::Calendar));
        (st.month, st.cfg.home.clock_lists) = (false, false);
        assert!(st.whole_month(&What::Calendar), "without the lists there is always all of it");
    }
    #[test]
    fn a_list_that_is_switched_off_leaves_its_place_to_the_other() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(1080.0), full());
        st.cfg.home.notifications = false;
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        assert!(out.body.is_some() && out.side.is_none());
        let rows = easel.draw(&st, ctx, (300.0, 720.0), body).spots;
        assert_eq!(rows.iter().filter(|s| matches!(s.act, Act::TodoDone(_))).count(), 20);
        st.cfg.home.todo = false;
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        assert!(out.body.is_none() && out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda))));
    }
}
