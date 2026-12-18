//! The table: layout, animation, input and drawing.

use crate::art::{self, ASPECT, THEMES, Theme};
use crate::game::{Card, Game, LAST_DEAL, Move, Pile, UNWINNABLE};
use crate::solver::{self, Outcome};
use crate::store::{Save, Session};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Key, Painter, Pos2, Rect,
    Sense, Shadow, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

/// Texture indices after the 52 faces.
const BACK: usize = 52;
const MARKERS: usize = 53;
const HEADER: f32 = 64.0;
const MOVE_TIME: f64 = 0.24;
const FLIP_TIME: f32 = 0.22;
const DRAG_THRESHOLD: f32 = 5.0;
const FULL_UV: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    for (name, family, bytes) in [
        (
            "text",
            FontFamily::Proportional,
            &include_bytes!("../assets/fonts/FiraSans-Medium.ttf")[..],
        ),
        (
            "display",
            FontFamily::Name("display".into()),
            &include_bytes!("../assets/fonts/FiraSansCondensed-SemiBold.ttf")[..],
        ),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
        fonts.families.insert(family, vec![name.into()]);
    }
    fonts.families.insert(FontFamily::Monospace, vec!["text".into()]);
    ctx.set_fonts(fonts);
}

fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Layout {
    origin: Pos2,
    card: Vec2,
    step: f32,
    bottom: f32,
}

impl Layout {
    fn new(area: Rect, pixels_per_point: f32) -> Self {
        let space = vec2(area.width() - 48.0, area.height() - HEADER - 24.0);
        // Eight columns across with gaps; about four card heights down.
        let width = (space.x / (8.0 + 7.0 * 0.16)).min(space.y / (ASPECT * 4.1)).clamp(48.0, 220.0);
        let snap = |v: f32| (v * pixels_per_point).round() / pixels_per_point;
        let card = vec2(snap(width), snap(width * ASPECT));
        let step = snap(width * 1.16);
        let total = step * 7.0 + card.x;
        Layout {
            origin: pos2(snap(area.center().x - total / 2.0), snap(area.top() + HEADER + 4.0)),
            card,
            step,
            bottom: area.bottom() - 20.0,
        }
    }

    fn pile(&self, pile: Pile) -> Pos2 {
        let (col, row) = match pile {
            Pile::Cell(i) => (i, 0),
            Pile::Foundation(i) => (4 + i, 0),
            Pile::Tableau(i) => (i, 1),
        };
        self.origin + vec2(col as f32 * self.step, row as f32 * self.card.y * 1.14)
    }

    /// Vertical gap between the cards of a column, squeezed to fit.
    fn fan(&self, cards: usize) -> f32 {
        let room = self.bottom - self.pile(Pile::Tableau(0)).y - self.card.y;
        (self.card.y * 0.265).min(room / cards.saturating_sub(1).max(1) as f32).max(4.0)
    }

    fn card_pos(&self, game: &Game, pile: Pile, index: usize) -> Pos2 {
        let drop = match pile {
            Pile::Tableau(i) => index as f32 * self.fan(game.tableau[i].len()),
            _ => 0.0,
        };
        self.pile(pile) + vec2(0.0, drop)
    }

    fn rect(&self, pos: Pos2) -> Rect {
        Rect::from_min_size(pos, self.card)
    }

    /// Where the deck waits before the deal: just below the window.
    fn deck(&self) -> Pos2 {
        pos2(self.origin.x + self.step * 3.5, self.bottom + self.card.y)
    }
}

/// Where a card is on screen right now, and where it is heading.
#[derive(Clone, Copy)]
struct View {
    pos: Pos2,
    from: Pos2,
    to: Pos2,
    start: f64,
    /// 0 = back showing, 1 = face showing.
    flip: f32,
    lift: f32,
    shake: f64,
}

impl View {
    fn at(pos: Pos2) -> Self {
        View { pos, from: pos, to: pos, start: 0.0, flip: 0.0, lift: 0.0, shake: -1.0 }
    }
    fn moving(&self, now: f64) -> bool {
        self.pos != self.to || now < self.start
    }
}

struct Drag {
    cards: Vec<Card>,
    grab: Vec2,
    pressed_at: Pos2,
    active: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Panel {
    NewGame,
    Won { seconds: f64, moves: usize, best: bool },
}

struct Cascade {
    start: f64,
    /// Each card's path across the table, in launch order.
    paths: Vec<(Card, Vec<Pos2>)>,
}

impl Cascade {
    const LAUNCH_EVERY: f64 = 0.11;
    const STEP: f64 = 1.0 / 60.0;
    /// Fading copies trailing behind each card, and the steps between them.
    const GHOSTS: usize = 9;
    const GHOST_GAP: usize = 3;

    fn new(layout: &Layout, area: Rect, start: f64, mut seed: u64) -> Self {
        let mut random = |low: f32, high: f32| {
            low + (high - low) * (random_step(&mut seed) % 10_000) as f32 / 10_000.0
        };
        let floor = area.bottom() - layout.card.y;
        let size = layout.card.x;
        let mut paths = Vec::new();
        for rank in (0..13).rev() {
            for suit in 0..4u8 {
                let mut pos = layout.pile(Pile::Foundation(suit as usize));
                let direction = if random(0.0, 1.0) < 0.7 { -1.0 } else { 1.0 };
                let mut speed = vec2(direction * size * random(0.03, 0.08), -size * random(0.0, 0.03));
                let mut path = Vec::new();
                while pos.x > area.left() - size && pos.x < area.right() && path.len() < 400 {
                    path.push(pos);
                    speed.y += size * 0.0045;
                    pos += speed;
                    if pos.y > floor {
                        pos.y = floor;
                        speed.y *= -0.78;
                    }
                }
                paths.push((Card(suit * 13 + rank), path));
            }
        }
        Cascade { start, paths }
    }

    fn steps(&self, index: usize, now: f64) -> usize {
        let age = now - self.start - index as f64 * Self::LAUNCH_EVERY;
        if age < 0.0 { 0 } else { (age / Self::STEP) as usize + 1 }
    }

    fn finished(&self, now: f64) -> bool {
        self.paths.iter().enumerate().all(|(i, (_, path))| self.steps(i, now) > path.len() + Self::GHOSTS * Self::GHOST_GAP)
    }
}

pub struct App {
    path: Option<PathBuf>,
    save: Save,
    session: Session,
    layout: Layout,
    views: Vec<View>,
    textures: Vec<TextureHandle>,
    texture_key: (u32, u32, usize),
    layout_changed: f64,
    drag: Option<Drag>,
    last_click: (f64, Pos2),
    panel: Option<Panel>,
    /// A deal number being typed into the new game panel.
    typed: String,
    hint: Option<(Move, f64)>,
    /// A winning line from the current position, while it is still being followed.
    plan: Vec<Move>,
    /// The search for such a line, when it started and the position it is for.
    search: Option<(Receiver<Outcome>, f64)>,
    toast: Option<(&'static str, f64)>,
    cascade: Option<Cascade>,
    needs_deal: bool,
}

fn random_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish()
}

/// SplitMix64.
fn random_step(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn random_deal() -> u32 {
    let number = (random_seed() % LAST_DEAL as u64) as u32 + 1;
    if number == UNWINNABLE { 1 } else { number }
}

fn fresh(number: u32) -> Session {
    Session {
        number,
        game: Game::deal(number),
        history: Vec::new(),
        seconds: 0.0,
        counted: false,
    }
}

impl App {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut save = path.as_deref().map(Save::load).unwrap_or_default();
        save.theme %= THEMES.len();
        let resumed = save.session.take().filter(|s| !s.game.is_won());
        App {
            path,
            save,
            needs_deal: resumed.is_none(),
            session: resumed.unwrap_or_else(|| fresh(random_deal())),
            layout: Layout::default(),
            views: Vec::new(),
            textures: Vec::new(),
            texture_key: (0, 0, 0),
            layout_changed: 0.0,
            drag: None,
            last_click: (-1.0, Pos2::ZERO),
            panel: None,
            typed: String::new(),
            hint: None,
            plan: Vec::new(),
            search: None,
            toast: None,
            cascade: None,
        }
    }

    fn theme(&self) -> &'static Theme {
        &THEMES[self.save.theme]
    }

    fn store(&mut self) {
        let Some(path) = &self.path else { return };
        self.save.session = Some(self.session.clone());
        if let Err(error) = self.save.write(path) {
            eprintln!("freecell: could not save to {}: {error}", path.display());
        }
    }

    // ---- Actions -------------------------------------------------------

    fn clear_messages(&mut self) {
        self.hint = None;
        self.toast = None;
        self.search = None;
    }

    fn play(&mut self, now: f64, card: Card, to: Pile) -> bool {
        let before = self.session.game.clone();
        let Some(sent_home) = self.session.game.play(card, to) else {
            return false;
        };
        self.session.history.push(before);
        self.clear_messages();
        if self.plan.first() == Some(&Move { card, to }) {
            self.plan.remove(0);
        } else {
            self.plan.clear();
        }
        if !self.session.counted {
            self.session.counted = true;
            self.save.stats.played += 1;
        }
        self.retarget(now);
        // Cards sent home follow the move one after another.
        for (i, card) in sent_home.iter().enumerate() {
            self.views[card.0 as usize].start = now + MOVE_TIME * 0.6 + i as f64 * 0.07;
        }
        if self.session.game.is_won() {
            let seconds = self.session.seconds;
            let stats = &mut self.save.stats;
            stats.won += 1;
            stats.streak += 1;
            let best = stats.best_seconds.is_none_or(|b| (seconds as u32) < b);
            if best {
                stats.best_seconds = Some(seconds as u32);
            }
            self.panel = Some(Panel::Won { seconds, moves: self.session.history.len(), best });
            self.typed.clear();
            self.cascade = None;
        } else if !self.session.game.has_moves() {
            self.toast = Some(("No moves left. Undo a few, or start a new game.", now));
        }
        self.store();
        true
    }

    fn undo(&mut self, now: f64) {
        if self.session.game.is_won() {
            return;
        }
        if let Some(previous) = self.session.history.pop() {
            self.session.game = previous;
            self.plan.clear();
            self.clear_messages();
            self.retarget(now);
            self.store();
        }
    }

    fn start(&mut self, now: f64, session: Session) {
        self.session = session;
        self.panel = None;
        self.typed.clear();
        self.cascade = None;
        self.drag = None;
        self.plan.clear();
        self.clear_messages();
        self.deal(now);
        self.store();
    }

    /// Start the typed deal, or a random one.
    fn new_game(&mut self, now: f64) {
        if self.session.counted && !self.session.game.is_won() {
            self.save.stats.streak = 0;
        }
        let number = self.typed_deal().unwrap_or_else(random_deal);
        self.start(now, fresh(number));
    }

    /// Back to the beginning of the same deal. It stays one game in the statistics.
    fn restart(&mut self, now: f64) {
        let mut session = fresh(self.session.number);
        session.counted = self.session.counted && !self.session.game.is_won();
        self.start(now, session);
    }

    fn typed_deal(&self) -> Option<u32> {
        self.typed.parse().ok().filter(|n| (1..=LAST_DEAL).contains(n))
    }

    fn ask_hint(&mut self, ctx: &egui::Context, now: f64) {
        if self.session.game.is_won() || self.search.is_some() {
            return;
        }
        if let Some(&step) = self.plan.first() {
            self.hint = Some((step, now));
            return;
        }
        self.clear_messages();
        // Usually instant, but hard positions take a moment: keep the table live.
        let (sender, receiver) = channel();
        let (game, ctx) = (self.session.game.clone(), ctx.clone());
        std::thread::spawn(move || {
            // Nobody is listening any more if the player has moved on.
            let _ = sender.send(solver::solve(&game));
            ctx.request_repaint();
        });
        self.search = Some((receiver, now));
    }

    fn poll_hint(&mut self, now: f64) -> bool {
        let Some((receiver, since)) = &self.search else { return false };
        let outcome = match receiver.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => {
                if now - since > 0.3 {
                    let started = self.toast.map_or(now, |t| t.1.max(now - 1.0));
                    self.toast = Some(("Looking for a winning line…", started));
                }
                return true;
            }
            Err(TryRecvError::Disconnected) => Outcome::Unknown,
        };
        self.clear_messages();
        match outcome {
            Outcome::Solved(plan) => {
                self.hint = plan.first().map(|&step| (step, now));
                self.plan = plan;
            }
            Outcome::Impossible => {
                self.toast = Some(("This can no longer be won. Undo a few moves and try again.", now));
            }
            Outcome::Unknown => {
                self.toast = Some(("No winning line found. Undoing a few moves may help.", now));
            }
        }
        true
    }

    // ---- Animation -----------------------------------------------------

    fn deal(&mut self, now: f64) {
        self.views = vec![View::at(self.layout.deck()); 52];
        self.retarget(now);
        let columns = &self.session.game.tableau;
        let mut order = 0;
        for row in 0..7 {
            for column in columns.iter().filter(|c| row < c.len()) {
                self.views[column[row].0 as usize].start = now + 0.1 + order as f64 * 0.018;
                order += 1;
            }
        }
    }

    fn snap(&mut self) {
        let game = &self.session.game;
        self.views.resize(52, View::at(Pos2::ZERO));
        for pile in Game::piles() {
            for (i, card) in game.cards(pile).iter().enumerate() {
                let mut view = View::at(self.layout.card_pos(game, pile, i));
                view.flip = 1.0;
                self.views[card.0 as usize] = view;
            }
        }
    }

    /// Send every card that is out of place towards where it belongs.
    fn retarget(&mut self, now: f64) {
        let game = &self.session.game;
        for pile in Game::piles() {
            for (i, card) in game.cards(pile).iter().enumerate() {
                let to = self.layout.card_pos(game, pile, i);
                let view = &mut self.views[card.0 as usize];
                if view.to != to || (view.pos != to && now >= view.start + MOVE_TIME) {
                    *view = View { from: view.pos, to, start: now, ..*view };
                }
            }
        }
    }

    fn animate(&mut self, now: f64, dt: f32) -> bool {
        let mut busy = false;
        let dragged: &[Card] = match &self.drag {
            Some(d) if d.active => &d.cards,
            _ => &[],
        };
        for (i, view) in self.views.iter_mut().enumerate() {
            let held = dragged.contains(&Card(i as u8));
            if !held && view.pos != view.to {
                let t = ((now - view.start) / MOVE_TIME).clamp(0.0, 1.0) as f32;
                let eased = 1.0 - (1.0 - t).powi(3);
                view.pos = if t >= 1.0 { view.to } else { view.from.lerp(view.to, eased) };
                busy = true;
            }
            if view.flip < 1.0 && now >= view.start {
                view.flip = (view.flip + dt / FLIP_TIME).min(1.0);
                busy = true;
            }
            let lift = if held { 1.0 } else { 0.0 };
            if view.lift != lift {
                view.lift += (lift - view.lift).clamp(-dt / 0.12, dt / 0.12);
                busy = true;
            }
            busy |= now < view.shake + 0.35 || now < view.start;
        }
        busy
    }

    // ---- Input ---------------------------------------------------------

    fn card_at(&self, pos: Pos2) -> Option<Card> {
        let game = &self.session.game;
        Game::piles().find_map(|pile| {
            let cards = game.cards(pile);
            (0..cards.len())
                .rev()
                .find(|&i| self.layout.rect(self.layout.card_pos(game, pile, i)).contains(pos))
                .map(|i| cards[i])
        })
    }

    /// The accepting pile that the dragged cards overlap most.
    fn drop_target(&self, accepts: impl Fn(&Game, Card, Pile) -> bool) -> Option<Pile> {
        let first = *self.drag.as_ref().filter(|d| d.active)?.cards.first()?;
        let held = self.layout.rect(self.views[first.0 as usize].pos);
        Game::piles()
            .filter(|&pile| accepts(&self.session.game, first, pile))
            .map(|pile| {
                let mut area = self.layout.rect(self.layout.pile(pile));
                if matches!(pile, Pile::Tableau(_)) {
                    area.max.y = self.layout.bottom + 20.0;
                }
                let overlap = area.intersect(held);
                (pile, overlap.width().max(0.0) * overlap.height().max(0.0))
            })
            .filter(|(_, overlap)| *overlap > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(pile, _)| pile)
    }

    fn refuse_long_run(&mut self, now: f64) {
        self.toast = Some(("Not enough empty cells to move that many cards.", now));
    }

    fn click(&mut self, now: f64, card: Card) {
        if let Some(to) = self.session.game.best_target(card) {
            self.play(now, card, to);
            return;
        }
        self.views[card.0 as usize].shake = now;
        let game = &self.session.game;
        let blocked = |i: usize| !game.tableau[i].is_empty() && game.fits(card, Pile::Tableau(i));
        if (0..8).any(blocked) {
            self.refuse_long_run(now);
        }
    }

    fn pointer_input(&mut self, ui: &Ui, now: f64) {
        let (pos, pressed, released, down) = ui.input(|i| {
            let p = &i.pointer;
            (p.interact_pos(), p.primary_pressed(), p.primary_released(), p.primary_down())
        });
        let Some(pos) = pos else { return };
        let on_table = pos.y > ui.max_rect().top() + HEADER;
        let movable = self.card_at(pos).filter(|&c| self.session.game.run_from(c).is_some());

        if pressed && on_table {
            // A double click should not also move the card underneath.
            let repeat =
                now - self.last_click.0 < 0.3 && self.last_click.1.distance(pos) < DRAG_THRESHOLD;
            if let Some(card) = movable.filter(|_| !repeat) {
                let game = &self.session.game;
                let (pile, index) = game.locate(card);
                let cards = game.run_from(card).expect("checked above").to_vec();
                let grab = pos - self.layout.card_pos(game, pile, index);
                self.drag = Some(Drag { cards, grab, pressed_at: pos, active: false });
            }
        }

        if let Some(drag) = &mut self.drag {
            drag.active |= drag.pressed_at.distance(pos) > DRAG_THRESHOLD;
            if drag.active {
                let gap = self.layout.fan(1);
                for (i, card) in drag.cards.iter().enumerate() {
                    self.views[card.0 as usize].pos = pos - drag.grab + vec2(0.0, i as f32 * gap);
                }
            }
            if released || !down {
                let target = self.drop_target(Game::can_move);
                let too_long = target.is_none() && self.drop_target(Game::fits).is_some();
                let drag = self.drag.take().expect("checked above");
                let first = drag.cards[0];
                if !drag.active {
                    self.last_click = (now, pos);
                    self.click(now, first);
                } else {
                    // Glide from wherever the cards were let go.
                    for card in &drag.cards {
                        let view = &mut self.views[card.0 as usize];
                        (view.from, view.start) = (view.pos, now);
                    }
                    if let Some(to) = target {
                        self.play(now, first, to);
                    } else if too_long {
                        self.refuse_long_run(now);
                    }
                }
            }
        }

        if self.drag.as_ref().is_some_and(|d| d.active) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if on_table && movable.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    fn keyboard(&mut self, ui: &Ui, now: f64) {
        let key = |k| ui.input(|i| i.key_pressed(k));
        if key(Key::T) {
            self.cycle_theme();
        }
        if key(Key::N) {
            self.toggle_panel();
        } else if key(Key::Escape) && self.panel == Some(Panel::NewGame) {
            self.panel = None;
        }
        if self.panel.is_some() {
            let digits = ui.input(|i| {
                let typed = i.events.iter().filter_map(|e| match e {
                    egui::Event::Text(text) => Some(text.as_str()),
                    _ => None,
                });
                typed.flat_map(|t| t.chars()).filter(char::is_ascii_digit).collect::<String>()
            });
            for digit in digits.chars() {
                self.typed.push(digit);
                if self.typed_deal().is_none() {
                    self.typed.pop(); // Out of range.
                }
            }
            if key(Key::Backspace) {
                self.typed.pop();
            }
            if key(Key::Enter) {
                self.new_game(now);
            } else if key(Key::R) {
                self.restart(now);
            }
        } else if self.drag.is_none() {
            if key(Key::Z) || key(Key::U) {
                self.undo(now);
            } else if key(Key::H) {
                self.ask_hint(ui.ctx(), now);
            }
        }
    }

    fn toggle_panel(&mut self) {
        self.panel = match self.panel {
            None => Some(Panel::NewGame),
            Some(Panel::NewGame) => None,
            won => won,
        };
        self.typed.clear();
        self.drag = None;
        self.hint = None;
    }

    fn cycle_theme(&mut self) {
        self.save.theme = (self.save.theme + 1) % THEMES.len();
        self.store();
    }

    // ---- Frame ---------------------------------------------------------

    pub fn frame(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let ppp = ui.ctx().pixels_per_point();
        let (now, dt, focused) =
            ui.input(|i| (i.time, i.stable_dt.min(0.05), i.viewport().focused.unwrap_or(true)));

        let layout = Layout::new(area, ppp);
        if layout != self.layout {
            self.layout = layout;
            self.layout_changed = now;
            self.drag = None;
            self.snap();
            if std::mem::take(&mut self.needs_deal) {
                self.deal(now);
            }
        }
        self.update_textures(ui.ctx(), now, ppp);

        self.keyboard(ui, now);
        if self.panel.is_none() {
            self.pointer_input(ui, now);
        }
        if self.session.counted && self.panel.is_none() && focused {
            self.session.seconds += dt_for_clock(ui);
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }

        let mut busy = self.poll_hint(now) | self.animate(now, dt) | self.drag.is_some();
        if matches!(self.panel, Some(Panel::Won { .. })) && self.cascade.is_none() {
            if !busy {
                self.cascade = Some(Cascade::new(&self.layout, area, now, random_seed()));
            }
            busy = true;
        }

        let painter = ui.painter().clone();
        painter.rect_filled(area, 0.0, self.theme().table);
        self.draw_slots(&painter);
        let cascading = self.draw_cascade(ui, &painter, now);
        if self.cascade.is_none() {
            self.draw_cards(&painter, now, ppp);
        }
        busy |= cascading | self.draw_highlights(&painter, now);
        self.draw_header(ui, &painter, now);
        busy |= self.draw_toast(&painter, area, now);
        if self.panel == Some(Panel::NewGame) || (self.cascade.is_some() && !cascading) {
            self.draw_panel(ui, &painter, area, now);
        }
        if busy {
            ui.ctx().request_repaint();
        }
    }

    fn update_textures(&mut self, ctx: &egui::Context, now: f64, ppp: f32) {
        let pixels = |v: f32| (v * ppp).round() as u32;
        let key = (pixels(self.layout.card.x), pixels(self.layout.card.y), self.save.theme);
        if key == self.texture_key {
            return;
        }
        // While the window is being resized, stretch the old images instead.
        let same_theme = key.2 == self.texture_key.2;
        if !self.textures.is_empty() && same_theme && now - self.layout_changed < 0.12 {
            ctx.request_repaint_after(Duration::from_millis(130));
            return;
        }
        self.textures = art::render_deck(self.theme(), key.0, key.1)
            .into_iter()
            .enumerate()
            .map(|(i, image)| ctx.load_texture(format!("card-{i}"), image, TextureOptions::LINEAR))
            .collect();
        self.texture_key = key;
    }

    // ---- Drawing -------------------------------------------------------

    fn radius(&self) -> CornerRadius {
        CornerRadius::same((self.layout.card.x * 0.08).round() as u8)
    }

    fn draw_slots(&self, painter: &Painter) {
        let theme = self.theme();
        for pile in Game::piles() {
            let rect = self.layout.rect(self.layout.pile(pile));
            match pile {
                // Cells are outlined so they read as places to park a card.
                Pile::Cell(_) => {
                    let stroke = Stroke::new(self.layout.card.x * 0.022, theme.raised);
                    painter.rect_stroke(rect, self.radius(), stroke, StrokeKind::Inside);
                }
                Pile::Foundation(i) => {
                    painter.rect_filled(rect, self.radius(), theme.raised);
                    let id = self.textures[MARKERS + i].id();
                    painter.image(id, rect, FULL_UV, theme.muted.gamma_multiply(0.45));
                }
                Pile::Tableau(_) => {
                    painter.rect_filled(rect, self.radius(), theme.raised);
                }
            }
        }
    }

    fn draw_card(&self, painter: &Painter, card: Card, view: &View, now: f64, shadow: bool) {
        let mut rect = self.layout.rect(view.pos);
        let age = (now - view.shake) as f32;
        if age < 0.35 {
            let wobble = (age * 45.0).sin() * (1.0 - age / 0.35) * self.layout.card.x * 0.04;
            rect = rect.translate(vec2(wobble, 0.0));
        }
        let turn = (view.flip * std::f32::consts::PI).cos();
        rect = Rect::from_center_size(
            rect.center(),
            vec2(rect.width() * turn.abs().max(0.01), rect.height()),
        );
        if shadow {
            let k = self.layout.card.x / 160.0;
            let soft = Shadow {
                offset: [0, ((2.0 + 14.0 * view.lift) * k).round() as i8],
                blur: ((7.0 + 25.0 * view.lift) * k).round() as u8,
                spread: 0,
                color: Color32::from_black_alpha((46.0 + 24.0 * view.lift) as u8),
            };
            painter.add(soft.as_shape(rect, self.radius()));
        }
        let texture = if view.flip < 0.5 { BACK } else { card.0 as usize };
        painter.image(self.textures[texture].id(), rect, FULL_UV, Color32::WHITE);
    }

    fn draw_cards(&self, painter: &Painter, now: f64, ppp: f32) {
        let game = &self.session.game;
        let held: &[Card] = self.drag.as_ref().map_or(&[], |d| &d.cards);
        // Resting cards go down the screen, so columns overlap correctly. Above
        // them come cards in flight, latest departure on top, then held cards.
        let mut order: Vec<(u8, f64, Card)> = Vec::with_capacity(52);
        for pile in Game::piles() {
            let cards = game.cards(pile);
            let resting = |c: &Card| !self.views[c.0 as usize].moving(now);
            // Only the top resting card of a foundation can be seen.
            let top = match pile {
                Pile::Foundation(_) => cards.iter().rposition(resting).unwrap_or(0),
                _ => 0,
            };
            for (i, card) in cards.iter().enumerate() {
                let view = &self.views[card.0 as usize];
                if i < top && resting(card) {
                    continue;
                }
                order.push(if held.contains(card) {
                    (2, 0.0, *card)
                } else if view.pos != view.to && now >= view.start {
                    (1, view.start, *card)
                } else {
                    (0, view.pos.y as f64, *card)
                });
            }
        }
        order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for (layer, _, card) in order {
            let mut view = self.views[card.0 as usize];
            if layer == 0 {
                view.pos = (view.pos.to_vec2() * ppp).round().to_pos2() / ppp;
            }
            self.draw_card(painter, card, &view, now, true);
        }
    }

    fn draw_highlights(&self, painter: &Painter, now: f64) -> bool {
        let accent = self.theme().accent;
        let outline = |rect: Rect, alpha: f32| {
            let stroke = Stroke::new(self.layout.card.x * 0.035, accent.gamma_multiply(alpha));
            painter.rect_stroke(rect, self.radius(), stroke, StrokeKind::Outside);
        };
        let game = &self.session.game;
        let top_of = |pile: Pile| {
            let last = game.cards(pile).len().saturating_sub(1);
            self.layout.rect(self.layout.card_pos(game, pile, last))
        };
        if let Some(pile) = self.drop_target(Game::can_move) {
            // Keep the outline underneath the cards being carried.
            outline(top_of(pile), 1.0);
            for &card in self.drag.iter().flat_map(|d| &d.cards) {
                self.draw_card(painter, card, &self.views[card.0 as usize], now, false);
            }
        }
        let Some((Move { card, to }, since)) = self.hint else { return false };
        let age = (now - since) as f32;
        if age > 1.8 || self.drag.is_some() {
            return false;
        }
        let alpha = (age / 0.12).min(1.0) * ((1.8 - age) / 0.4).clamp(0.0, 1.0);
        let (pile, index) = game.locate(card);
        let first = self.layout.rect(self.layout.card_pos(game, pile, index));
        outline(first.union(top_of(pile)), alpha);
        outline(top_of(to), alpha);
        true
    }

    fn draw_cascade(&mut self, ui: &Ui, painter: &Painter, now: f64) -> bool {
        let Some(cascade) = &mut self.cascade else { return false };
        // Any click or key skips ahead.
        if ui.input(|i| i.pointer.any_pressed() || i.key_pressed(Key::Space) || i.key_pressed(Key::Escape)) {
            cascade.start = cascade.start.min(now - 60.0);
        }
        let size = self.layout.card;
        for suit in 0..4u8 {
            let waiting = cascade
                .paths
                .iter()
                .enumerate()
                .find(|(i, (card, _))| card.suit() == suit && cascade.steps(*i, now) == 0);
            if let Some((_, (card, path))) = waiting {
                let rect = Rect::from_min_size(path[0], size);
                let id = self.textures[card.0 as usize].id();
                painter.image(id, rect, FULL_UV, Color32::WHITE);
            }
        }
        for (i, (card, path)) in cascade.paths.iter().enumerate() {
            let id = self.textures[card.0 as usize].id();
            let steps = cascade.steps(i, now);
            // Oldest ghost first, so the card itself ends up on top.
            for ghost in (0..Cascade::GHOSTS).rev() {
                let Some(step) = steps.checked_sub(1 + ghost * Cascade::GHOST_GAP) else { continue };
                if let Some(&pos) = path.get(step) {
                    let fade = 1.0 - ghost as f32 / Cascade::GHOSTS as f32;
                    let tint = Color32::WHITE.gamma_multiply(fade * fade);
                    painter.image(id, Rect::from_min_size(pos, size), FULL_UV, tint);
                }
            }
        }
        !cascade.finished(now)
    }

    fn draw_header(&mut self, ui: &Ui, painter: &Painter, now: f64) {
        let theme = self.theme();
        let area = ui.max_rect();
        let middle = area.top() + HEADER / 2.0;
        let left = self.layout.origin.x;
        let right = left + self.layout.step * 7.0 + self.layout.card.x;

        let time = clock(self.session.seconds);
        let time =
            painter.text(pos2(left, middle), Align2::LEFT_CENTER, time, display(26.0), theme.text);
        let moves = self.session.history.len();
        let label = format!("{moves} {}", if moves == 1 { "move" } else { "moves" });
        let at = pos2((time.right() + 16.0).max(left + 72.0), middle);
        let moves = painter.text(at, Align2::LEFT_CENTER, label, text(15.0), theme.muted);
        let at = pos2((moves.right() + 20.0).max(at.x + 92.0), middle);
        let label = format!("Game {}", self.session.number);
        painter.text(at, Align2::LEFT_CENTER, label, text(15.0), theme.muted);

        let playing = self.panel.is_none();
        let mut x = right + 14.0;
        for (label, enabled) in [
            ("New game", true),
            ("Theme", true),
            ("Hint", playing),
            ("Undo", playing && !self.session.history.is_empty()),
        ] {
            let color = if enabled { theme.text } else { theme.muted.gamma_multiply(0.55) };
            let galley = painter.layout_no_wrap(label.into(), text(15.0), color);
            let size = vec2(galley.size().x + 28.0, 36.0);
            let rect = Rect::from_min_size(pos2(x - size.x, middle - 18.0), size);
            x = rect.left() - 2.0;
            let sense = if enabled { Sense::click() } else { Sense::hover() };
            let mut response = ui.interact(rect, ui.scope_id().with(label), sense);
            if enabled {
                if response.hovered() {
                    painter.rect_filled(rect, 18, theme.raised);
                }
                response = response.on_hover_cursor(CursorIcon::PointingHand);
            }
            painter.galley(rect.center() - galley.size() / 2.0, galley, color);
            if response.clicked() {
                match label {
                    "New game" => self.toggle_panel(),
                    "Theme" => self.cycle_theme(),
                    "Hint" => self.ask_hint(ui.ctx(), now),
                    _ => self.undo(now),
                }
                ui.ctx().request_repaint();
            }
        }
    }

    fn draw_toast(&self, painter: &Painter, area: Rect, now: f64) -> bool {
        let Some((message, since)) = self.toast else { return false };
        let age = (now - since) as f32;
        if age > 4.0 {
            return false;
        }
        let alpha = (age / 0.15).min(1.0) * ((4.0 - age) / 0.3).clamp(0.0, 1.0);
        let theme = self.theme();
        let color = theme.table.gamma_multiply(alpha);
        let galley = painter.layout_no_wrap(message.into(), text(16.0), color);
        let center = pos2(area.center().x, area.bottom() - 48.0);
        let rect = Rect::from_center_size(center, galley.size() + vec2(40.0, 24.0));
        painter.rect_filled(rect, 22, theme.text.gamma_multiply(alpha));
        painter.galley(rect.center() - galley.size() / 2.0, galley, color);
        true
    }

    fn draw_panel(&mut self, ui: &Ui, painter: &Painter, area: Rect, now: f64) {
        const INK: Color32 = Color32::from_rgb(0x1B, 0x2B, 0x33);
        const GREY: Color32 = Color32::from_rgb(0x5C, 0x6C, 0x74);
        const PAPER: Color32 = Color32::from_rgb(0xFB, 0xFB, 0xF7);
        const TILE: Color32 = Color32::from_rgb(0xEB, 0xEE, 0xEA);
        let Some(panel) = self.panel else { return };
        let theme = self.theme();

        painter.rect_filled(area, 0.0, Color32::from_black_alpha(110));
        let rect = Rect::from_center_size(area.center(), vec2(480.0, 336.0));
        let shadow =
            Shadow { offset: [0, 16], blur: 48, spread: 0, color: Color32::from_black_alpha(90) };
        painter.add(shadow.as_shape(rect, 16));
        painter.rect_filled(rect, 16, PAPER);

        let (title, detail) = match panel {
            Panel::NewGame if self.session.counted => {
                ("New game", "Leaving the current game counts as a loss.".to_owned())
            }
            Panel::NewGame => ("New game", "Every random game can be won.".to_owned()),
            Panel::Won { seconds, moves, best } => {
                let best = if best { ". Your fastest yet!" } else { "." };
                ("You won!", format!("Finished in {} with {moves} moves{best}", clock(seconds)))
            }
        };
        let corner = rect.min + vec2(28.0, 24.0);
        painter.text(corner, Align2::LEFT_TOP, title, display(38.0), INK);
        painter.text(corner + vec2(1.0, 52.0), Align2::LEFT_TOP, detail, text(16.0), GREY);

        let (random, random_detail) = match self.typed_deal() {
            Some(number) if number == UNWINNABLE => {
                (format!("Game {number}"), "The one nobody can win")
            }
            Some(number) => (format!("Game {number}"), "Press Enter to play"),
            None => ("Random game".to_owned(), "Or type 1 to 32000"),
        };
        let restart_detail = format!("Game {} from the start", self.session.number);
        let mut chosen = None;
        for (i, (name, line)) in
            [(random.as_str(), random_detail), ("Restart", restart_detail.as_str())]
                .into_iter()
                .enumerate()
        {
            let size = vec2(206.0, 112.0);
            let tile = Rect::from_min_size(rect.min + vec2(28.0 + i as f32 * 218.0, 116.0), size);
            let response = ui
                .interact(tile, ui.scope_id().with(("tile", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let (fill, ink, grey) = if response.hovered() {
                (theme.accent, theme.on_accent, theme.on_accent)
            } else {
                (TILE, INK, GREY)
            };
            painter.rect_filled(tile, 10, fill);
            let at = tile.min + vec2(18.0, 16.0);
            painter.text(at, Align2::LEFT_TOP, name, display(26.0), ink);
            let line = painter.layout(line.to_owned(), text(15.0), grey, size.x - 36.0);
            painter.galley(at + vec2(0.0, 38.0), line, grey);
            if response.clicked() {
                chosen = Some(i);
            }
        }

        let stats = &self.save.stats;
        let best = stats.best_seconds.map_or("–".to_owned(), |s| clock(s as f64));
        for (i, (value, label)) in [
            (format!("{} of {}", stats.won, stats.played), "won"),
            (best, "best time"),
            (stats.streak.to_string(), "win streak"),
        ]
        .into_iter()
        .enumerate()
        {
            let at = rect.min + vec2(29.0 + i as f32 * 145.0, 250.0);
            painter.text(at, Align2::LEFT_TOP, value, display(24.0), INK);
            painter.text(at + vec2(0.0, 30.0), Align2::LEFT_TOP, label, text(14.0), GREY);
        }

        let outside = panel == Panel::NewGame
            && ui.input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !rect.contains(p) && p.y > area.top() + HEADER)
            });
        match chosen {
            Some(0) => self.new_game(now),
            Some(_) => self.restart(now),
            None if outside => self.panel = None,
            None => return,
        }
        ui.ctx().request_repaint();
    }
}

/// Real time since the last frame, ignoring long gaps such as a suspended PC.
fn dt_for_clock(ui: &Ui) -> f64 {
    ui.input(|i| i.unstable_dt.min(1.0) as f64)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.store();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};

    /// Drives the real interface with synthetic input, without a window.
    struct Player {
        ctx: egui::Context,
        app: App,
        time: f64,
    }

    impl Player {
        fn new(game: Game) -> Self {
            let mut app = App::new(None);
            app.session = Session { game, ..fresh(1) };
            app.needs_deal = false;
            let ctx = egui::Context::default();
            install_fonts(&ctx);
            let mut player = Player { ctx, app, time: 0.0 };
            player.wait(1.0);
            player
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 900.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut output = self.ctx.run_ui(input, |ui| app.frame(ui));
            output.textures_delta.clear();
        }

        fn wait(&mut self, seconds: f64) {
            for _ in 0..(seconds * 60.0) as usize {
                self.frame(vec![]);
            }
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            let button = PointerButton::Primary;
            let modifiers = Modifiers::NONE;
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button, pressed, modifiers },
            ]);
        }

        fn click(&mut self, pos: Pos2) {
            self.button(pos, true);
            self.button(pos, false);
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.button(from, true);
            for i in 1..=10 {
                self.frame(vec![Event::PointerMoved(from.lerp(to, i as f32 / 10.0))]);
            }
            self.button(to, false);
        }

        fn key(&mut self, key: Key) {
            for pressed in [true, false] {
                self.frame(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }

        fn text(&mut self, text: &str) {
            for c in text.chars() {
                self.frame(vec![Event::Text(c.to_string())]);
            }
        }

        /// A point on the visible top strip of a card.
        fn on(&self, card: Card) -> Pos2 {
            let (pile, index) = self.app.session.game.locate(card);
            self.app.layout.card_pos(&self.app.session.game, pile, index) + vec2(20.0, 12.0)
        }

        fn game(&self) -> &Game {
            &self.app.session.game
        }
    }

    fn card(suit: u8, rank: u8) -> Card {
        Card(suit * 13 + rank - 1)
    }

    /// Column 0 ends 9♠ 8♥ 7♠, column 1 is 10♦, and 10♠ has nowhere to go but a cell.
    fn position() -> Game {
        let mut game = Game::deal(1);
        let run = [card(0, 9), card(1, 8), card(0, 7)];
        let placed = [run[0], run[1], run[2], card(3, 10), card(0, 10)];
        // Aces at the bottom, so nothing goes home by itself.
        let mut rest: Vec<Card> = (0..52).map(Card).filter(|c| !placed.contains(c)).collect();
        rest.sort_by_key(|c| c.rank());
        game.tableau = Default::default();
        game.tableau[0] = run.to_vec();
        game.tableau[1] = vec![card(3, 10)];
        for (i, card) in rest.into_iter().enumerate() {
            game.tableau[3 + i % 5].push(card);
        }
        game.tableau[2] = vec![card(0, 10)];
        assert!(game.is_valid());
        game
    }

    #[test]
    fn dragging_a_run_moves_it_and_undo_restores_it() {
        let start = position();
        let mut p = Player::new(start.clone());
        p.drag(p.on(card(0, 9)), p.on(card(3, 10)) + vec2(10.0, 40.0));
        let moved = [card(3, 10), card(0, 9), card(1, 8), card(0, 7)];
        assert_eq!(p.game().tableau[1], moved);
        p.key(Key::Z);
        assert_eq!(*p.game(), start);
    }

    #[test]
    fn a_run_that_is_too_long_returns_with_an_explanation() {
        let mut start = position();
        for cell in 0..3 {
            start.cells[cell] = start.tableau[3 + cell].pop();
        }
        let mut p = Player::new(start.clone());
        p.drag(p.on(card(0, 9)), p.on(card(3, 10)));
        assert_eq!(*p.game(), start);
        assert!(p.app.toast.is_some_and(|t| t.0.contains("Not enough")));
        p.wait(1.0);
        let home = p.app.layout.card_pos(&start, Pile::Tableau(0), 0);
        assert_eq!(p.app.views[card(0, 9).0 as usize].pos, home);
    }

    #[test]
    fn click_parks_a_card_and_double_click_does_nothing_extra() {
        let mut p = Player::new(position());
        let last = *p.game().tableau[3].last().unwrap();
        let at = p.on(last);
        p.click(at);
        p.click(at);
        assert_eq!(p.game().cells[0], Some(last));
        assert_eq!(p.app.session.history.len(), 1);
    }

    #[test]
    fn typed_number_starts_that_deal_and_abandoning_ends_the_streak() {
        let mut p = Player::new(position());
        p.app.save.stats.streak = 4;
        p.click(p.on(card(0, 7)));
        p.key(Key::N);
        p.text("6179999x");
        assert_eq!(p.app.typed, "6179", "digits beyond the last deal are ignored");
        p.key(Key::Backspace);
        p.key(Key::Enter);
        assert_eq!(*p.game(), Game::deal(617));
        assert!(p.app.panel.is_none());
        assert_eq!((p.app.save.stats.played, p.app.save.stats.streak), (1, 0));
    }

    #[test]
    fn restart_keeps_the_deal_and_the_statistics() {
        let mut p = Player::new(Game::deal(1));
        for _ in 0..2 {
            let card = *p.game().tableau[0].last().unwrap();
            p.click(p.on(card));
            p.wait(1.0);
        }
        p.key(Key::N);
        p.key(Key::R);
        assert_eq!(*p.game(), Game::deal(1));
        assert!(p.app.session.history.is_empty());
        p.wait(2.0);
        let card = *p.game().tableau[0].last().unwrap();
        p.click(p.on(card));
        assert_eq!(p.app.save.stats.played, 1);
    }

    /// Press H and make the suggested move, over and over, until the game is won.
    #[test]
    fn following_hints_wins_the_game() {
        let mut p = Player::new(Game::deal(617));
        for _ in 0..200 {
            if p.game().is_won() {
                break;
            }
            p.key(Key::H);
            while p.app.search.is_some() {
                std::thread::sleep(Duration::from_millis(1));
                p.frame(vec![]);
            }
            let (Move { card, to }, _) = p.app.hint.expect("deal 617 can be won");
            let time = p.time;
            assert!(p.app.play(time, card, to));
            p.wait(0.5);
        }
        assert!(p.game().is_won());
        p.wait(25.0);
        assert!(p.app.cascade.is_some());
        assert_eq!(p.app.save.stats.won, 1);
        assert_eq!(p.app.save.stats.streak, 1);
        p.key(Key::Enter);
        assert!(!p.game().is_won());
        assert_eq!(p.app.save.stats.streak, 1);
    }

    #[test]
    fn save_survives_a_restart_and_damage_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("freecell-test-{}", std::process::id()));
        let path = dir.join("save.json");
        let mut app = App::new(Some(path.clone()));
        app.views = vec![View::at(Pos2::ZERO); 52];
        let card = *app.session.game.tableau[0].last().unwrap();
        assert!(app.play(0.0, card, Pile::Cell(0)));
        let again = App::new(Some(path.clone()));
        assert_eq!(again.session.game, app.session.game);
        assert_eq!(again.session.number, app.session.number);
        assert_eq!(again.session.history.len(), 1);
        std::fs::write(&path, "nonsense").unwrap();
        assert_eq!(App::new(Some(path.clone())).session.history.len(), 0);
        assert!(path.with_extension("json.broken").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
