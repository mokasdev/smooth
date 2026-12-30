//! Windows on their way: into their icon and out of it, to the size of the screen and back. What is seen moving is a
//! picture (`compose/stage.rs`), and `core/warp.rs` says how. The window itself goes and comes at once.
//!
//! A window that is put away is gone before its picture has arrived. One that comes back is only told to when its picture
//! has arrived, since we have no way to hide what belongs to others. And one that changes its size already has the new
//! one, so the picture moves in front of a copy of everything that is behind the window.
//!
//! Windows moves a window itself unless we hold it (`platform/effects.rs`). Held are those the bar knows, for as long as they are
//! to be seen. One that is minimised is let go, so whoever else brings it back gets the animation of Windows.
use crate::app::{App, Tick};
use crate::guard;
use crate::overlay::Side;
use crate::win;
use smooth_compose::stage::{Piece, Scenery, Still};
use smooth_compose::Stage;
use smooth_core::config::Edge;
use smooth_core::warp::{self, Strip};
use smooth_core::{rect, Rect};
use smooth_platform::{effects, util, wins};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// At most this many at a time. Showing the desktop puts all of them away at once, and nobody can follow more.
const MOST: usize = 4;
/// A window that is told to come back is given this long to do so.
const PATIENCE: Duration = Duration::from_millis(600);
/// How long the picture stays in front of the window that is back, which has to paint itself first.
const PAINT: Duration = Duration::from_millis(50);
/// How often to look for the guard, which starts together with us, and how long to wait in between.
const TRIES: u32 = 20;
const TRY_AGAIN: u64 = 500;
/// The corners of windows, in units of the interface.
const RADIUS: f32 = 8.0;

/// What a window looked like when we last saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    at: Rect,
    maximized: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Away,
    /// To be shown when the picture is there.
    Back,
    /// It has been told to come, and until when to wait for it.
    Coming(Instant),
    /// It is there, behind its picture.
    There,
    Size,
}
struct Move {
    window: isize,
    way: Way,
    /// When it would have set out if all of it were shown, and how long all of it takes.
    since: Instant,
    time: Duration,
    /// When there is something to do.
    due: Instant,
}
impl Move {
    fn share(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.since).as_secs_f32() / self.time.as_secs_f32().max(0.001)).min(1.0)
    }
}

#[derive(Default)]
pub struct Moves {
    /// Whether the settings and the moment ask for it.
    wanted: bool,
    tries: u32,
    /// We are the ones who move windows.
    on: bool,
    /// Only the pointer waits for a picture. Who comes with the keys may go on typing, so the window has to be there at once.
    pub by_pointer: bool,
    /// Made when it is first needed.
    stage: Option<(isize, Stage)>,
    seen: HashMap<isize, Seen>,
    /// Windows does not move these.
    held: HashSet<isize>,
    all: Vec<Move>,
}
impl Moves {
    pub fn on(&self) -> bool {
        self.on
    }
    fn find(&self, h: isize) -> Option<&Move> {
        self.all.iter().find(|m| m.window == h)
    }
    fn hold(&mut self, h: isize) -> bool {
        let held = self.held.contains(&h) || effects::hold(h);
        if held {
            self.held.insert(h);
        }
        held
    }
    fn let_go(&mut self, h: isize) {
        if self.held.remove(&h) {
            effects::let_go(h);
        }
    }
}

impl App {
    /// Follow the settings, energy saving and games.
    pub fn settle_effects(&mut self) {
        let wanted = self.st.cfg.look.window_effects && !self.run.trial && !self.run.hands_off && !self.motion.reduced && !self.st.saving() && !self.game;
        if wanted != self.moves.wanted {
            (self.moves.wanted, self.moves.tries) = (wanted, 0);
            self.drop_effects();
            self.take_effects();
        }
    }
    /// Move windows ourselves, once there is a guard who can put them back.
    pub fn take_effects(&mut self) {
        if !self.moves.wanted || self.moves.on {
            return;
        }
        if guard::watching() && effects::take() {
            self.moves.on = true;
            self.remember_places();
            self.follow();
        } else if self.moves.tries < TRIES {
            self.moves.tries += 1;
            self.after(Tick::Effects, TRY_AGAIN);
        }
    }
    /// Leave all windows to Windows.
    pub fn drop_effects(&mut self) {
        self.cancel(Tick::Effects);
        self.end_moves();
        if std::mem::take(&mut self.moves.on) {
            effects::leave();
        }
        self.moves.held.clear();
        self.moves.seen.clear();
        self.follow();
    }
    /// Nobody tells where a window was before it changed, so that is written down whenever we look at them.
    pub fn remember_places(&mut self) {
        if !self.moves.on {
            return;
        }
        // Somebody has put the windows back, such as `--restore`, or nobody could any more.
        if !guard::watching() || self.moves.held.iter().any(|h| wins::exists(*h) && !effects::held(*h)) {
            return self.drop_effects();
        }
        let there: Vec<isize> = self.st.wins.iter().filter(|w| !wins::iconic(w.hwnd)).map(|w| w.hwnd).collect();
        self.moves.seen.retain(|h, _| self.st.wins.iter().any(|w| w.hwnd == *h));
        for h in self.moves.held.clone() {
            if !there.contains(&h) && self.moves.find(h).is_none() {
                self.moves.let_go(h);
            }
        }
        for h in there {
            self.moves.hold(h);
            if let Some(at) = wins::bounds(h) {
                self.moves.seen.insert(h, Seen { at, maximized: wins::maximized(h) });
            }
        }
    }
    /// Windows may do what it does with a window that is closed.
    pub fn let_close(&mut self, h: isize) {
        self.moves.let_go(h);
    }

    /// Put a window away.
    pub fn stow(&mut self, h: isize) {
        // The picture first: this way there is no moment without either.
        if let (Some(at), Some(s)) = (wins::bounds(h), self.moves.seen.get_mut(&h)) {
            *s = Seen { at, maximized: wins::maximized(h) };
        }
        self.stowed(h);
        wins::minimize(h);
    }
    /// A window has been put away, by us or by somebody else.
    pub fn stowed(&mut self, h: isize) {
        if !self.moves.held.contains(&h) || self.moves.all.len() >= MOST || self.moves.find(h).is_some_and(|m| m.way == Way::Away) {
            return;
        }
        let Some(seen) = self.moves.seen.get(&h).copied() else { return };
        let Some(icon) = self.icon_for(h, seen.at) else { return };
        self.play(h, Way::Away, seen, self.motion.stow(), 0.0, None, warp::minimize(self.st.cfg.look.minimize, seen.at, icon));
    }
    /// Bring a window to the front, wherever it is.
    pub fn come(&mut self, h: isize) {
        if !self.come_back(h) {
            wins::activate(h);
        }
    }
    fn come_back(&mut self, h: isize) -> bool {
        let going = self.moves.find(h).map(|m| (m.way, m.share(Instant::now())));
        // It is on its way already.
        if matches!(going, Some((Way::Back | Way::Coming(_), _))) {
            return true;
        }
        if !self.moves.on || !self.moves.by_pointer || !wins::iconic(h) || going.is_none() && self.moves.all.len() >= MOST {
            return false;
        }
        let known = self.moves.seen.get(&h).copied().filter(|s| self.on_a_screen(s.at));
        let Some(seen) = known.or_else(|| wins::restored(h).map(|at| Seen { at, maximized: false })) else { return false };
        let Some(icon) = self.icon_for(h, seen.at) else { return false };
        // One that is still going away turns around where it is.
        let skip = going.filter(|g| g.0 == Way::Away).map_or(0.0, |(_, share)| 1.0 - share);
        let strips = warp::after(warp::backwards(warp::minimize(self.st.cfg.look.minimize, seen.at, icon)), skip);
        self.moves.hold(h) && self.play(h, Way::Back, seen, self.motion.stow(), skip, None, strips)
    }

    /// The window in front has moved, or has another size. Only filling the screen, and the way back from it, is shown.
    pub fn resized(&mut self) {
        if !self.moves.on {
            return;
        }
        let h = wins::foreground();
        let (Some(was), Some(at)) = (self.moves.seen.get(&h).copied(), wins::bounds(h)) else { return };
        let now = Seen { at, maximized: wins::maximized(h) };
        self.moves.seen.insert(h, now);
        if was.maximized == now.maximized || !self.moves.held.contains(&h) || self.moves.all.len() >= MOST || self.moves.find(h).is_some() {
            return;
        }
        // Not while it hangs on the pointer, and not for a video that takes all of the screen.
        if was.at == now.at || wins::dragged(h) || wins::fullscreen(h).is_some() {
            return;
        }
        let Some(behind) = self.scenery(h, at) else { return };
        self.play(h, Way::Size, Seen { maximized: true, ..now }, self.motion.resize(), 0.0, Some(behind), warp::maximize(self.st.cfg.look.maximize, was.at, now.at));
    }

    /// All that is behind a window on its screen, or `None` if that cannot be shown.
    fn scenery(&self, h: isize, at: Rect) -> Option<Scenery> {
        let id = util::monitor_at(at.cx() as i32, at.cy() as i32);
        let m = util::monitors().into_iter().find(|m| m.id == id)?;
        let area = rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32);
        let mut stills = vec![];
        // It has the keyboard, so all others are behind it. From the front to the back, until one covers the rest.
        for w in self.st.wins.iter().filter(|w| w.hwnd != h && !w.minimized && w.monitor == id) {
            let Some(r) = wins::bounds(w.hwnd) else { continue };
            let covered = wins::maximized(w.hwnd) || r == area;
            stills.push(Still { window: w.hwnd, at: r, radius: if covered { 0.0 } else { RADIUS * m.scale } });
            if covered {
                break;
            }
        }
        // A maximised window leaves the place of the bar free, and the wallpaper is seen through its glass.
        let (window, r) = wins::desktop()?;
        stills.push(Still { window, at: r, radius: 0.0 });
        stills.reverse();
        Some(Scenery { stills, area })
    }

    /// Where the picture of a window goes when it is put away.
    fn icon_for(&self, h: isize, at: Rect) -> Option<Rect> {
        let id = util::monitor_at(at.cx() as i32, at.cy() as i32);
        let screen = self.screens.iter().find(|s| s.m.id == id);
        if let Some(icon) = screen.and_then(|s| s.icon(self.st.owner.get(&h)?)) {
            let [l, t, r, b] = icon.map(f32::from);
            return Some(rect(l, t, r - l, b - t));
        }
        // Not on the bar, or there is no bar on this screen: the middle of the edge where it is, or would be.
        let m = util::monitors().into_iter().find(|m| m.id == id)?;
        Some(middle_of_the_edge(rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), self.st.cfg.bar.edge, m.scale))
    }
    fn on_a_screen(&self, r: Rect) -> bool {
        util::monitors().iter().any(|m| rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32).contains(r.cx(), r.cy()))
    }

    #[allow(clippy::too_many_arguments)]
    fn play(&mut self, h: isize, way: Way, seen: Seen, time: Duration, skip: f32, behind: Option<Scenery>, strips: Vec<Strip>) -> bool {
        if strips.is_empty() || time.is_zero() {
            return false;
        }
        if self.moves.stage.is_none() {
            self.moves.stage = win::stage().ok().map(|(w, origin)| (w, Stage::new(w, origin)));
        }
        let scale = self.screens.iter().find(|s| s.m.id == util::monitor_at(seen.at.cx() as i32, seen.at.cy() as i32)).map_or(1.0, |s| s.m.scale);
        let front = self.screens.iter().find(|s| s.side != Side::Gone).map(|s| s.show);
        let Some((w, stage)) = &mut self.moves.stage else { return false };
        let left = time.mul_f32(1.0 - skip);
        let radius = if seen.maximized { 0.0 } else { RADIUS * scale };
        // The bar stays in front, so a picture goes in behind its glass.
        win::show_behind(*w, front);
        let ok = stage.play(h, radius, left, behind.as_ref(), |w, h| cut(&strips, w, h));
        if !ok {
            stage.end(h);
        }
        if stage.empty() {
            win::visible(*w, false);
        }
        self.moves.all.retain(|m| m.window != h);
        if ok {
            let now = Instant::now();
            self.moves.all.push(Move { window: h, way, since: now.checked_sub(time.mul_f32(skip)).unwrap_or(now), time, due: now + left });
            self.next_move();
        }
        ok
    }
    fn next_move(&mut self) {
        self.cancel(Tick::Moves);
        if let Some(t) = self.moves.all.iter().map(|m| m.due).min() {
            self.at(Tick::Moves, t);
        }
    }

    /// The time of some of them is up.
    pub fn arrive(&mut self) {
        let now = Instant::now();
        let mut over = vec![];
        for m in self.moves.all.iter_mut().filter(|m| m.due <= now) {
            match m.way {
                Way::Away | Way::Size | Way::There => over.push(m.window),
                Way::Back => {
                    wins::activate(m.window);
                    m.way = Way::Coming(now + PATIENCE);
                    m.due = now + Duration::from_millis(15);
                }
                Way::Coming(until) => {
                    let there = !wins::minimized(m.window);
                    if there {
                        m.way = Way::There;
                    } else if now >= until {
                        over.push(m.window);
                    }
                    m.due = now + if there { PAINT } else { Duration::from_millis(15) };
                }
            }
        }
        for h in over {
            self.moves.all.retain(|m| m.window != h);
            if let Some((w, stage)) = &mut self.moves.stage {
                stage.end(h);
                if stage.empty() {
                    win::visible(*w, false);
                }
            }
            if wins::iconic(h) {
                self.moves.let_go(h);
            }
        }
        self.next_move();
    }
    /// Everything is where it belongs at once: the screens change, or we leave.
    pub fn end_moves(&mut self) {
        self.cancel(Tick::Moves);
        for m in std::mem::take(&mut self.moves.all) {
            if m.way == Way::Back {
                wins::activate(m.window);
            }
        }
        // The next one is made for the screens there are then.
        if let Some((w, stage)) = self.moves.stage.take() {
            drop(stage);
            win::destroy(w);
        }
    }
}

fn middle_of_the_edge(m: Rect, edge: Edge, scale: f32) -> Rect {
    let size = 26.0 * scale;
    let (x, y) = (m.cx() - size / 2.0, m.cy() - size / 2.0);
    match edge {
        Edge::Bottom => rect(x, m.bottom() - 1.0, size, 1.0),
        Edge::Top => rect(x, m.y, size, 1.0),
        Edge::Left => rect(m.x, y, 1.0, size),
        Edge::Right => rect(m.right() - 1.0, y, 1.0, size),
    }
}

/// The strips in pixels of a picture of this size.
fn cut(strips: &[Strip], w: i32, h: i32) -> Vec<Piece> {
    let row = |share: f32| (share * h as f32).round() as i32;
    strips
        .iter()
        .map(|s| (row(s.from), row(s.to), s))
        .filter(|(top, end, _)| end > top)
        .map(|(top, end, s)| {
            let frame = |p: &warp::Pose| {
                let [a, b, c, d, e, f, g] = p.matrix(w as f32, (end - top) as f32);
                [a, b, c, d, e, f, g, p.fade]
            };
            Piece { top, height: end - top, frames: s.poses.iter().map(frame).collect() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Minimize;

    #[test]
    fn every_row_of_the_picture_is_in_one_strip() {
        let strips = warp::minimize(Minimize::Genie, rect(0.0, 0.0, 800.0, 600.0), rect(400.0, 700.0, 26.0, 26.0));
        for h in [40, 601, 1439] {
            let all = cut(&strips, 800, h);
            assert_eq!((all[0].top, all.iter().map(|p| p.height).sum::<i32>()), (0, h));
            assert!(all.windows(2).all(|p| p[0].top + p[0].height == p[1].top));
        }
    }
    #[test]
    fn without_an_icon_it_goes_to_the_edge_of_its_own_screen() {
        let m = rect(1920.0, 100.0, 1920.0, 1080.0);
        assert_eq!(middle_of_the_edge(m, Edge::Bottom, 1.0), rect(2867.0, 1179.0, 26.0, 1.0));
        assert_eq!(middle_of_the_edge(m, Edge::Top, 2.0).y, 100.0);
        assert_eq!(middle_of_the_edge(m, Edge::Right, 1.0), rect(3839.0, 627.0, 1.0, 26.0));
    }
    #[test]
    fn a_move_knows_how_far_it_is() {
        let t = Instant::now();
        let m = Move { window: 1, way: Way::Away, since: t, time: Duration::from_millis(400), due: t };
        assert_eq!((m.share(t), m.share(t + Duration::from_millis(100)), m.share(t + Duration::from_secs(9))), (0.0, 0.25, 1.0));
    }
}
