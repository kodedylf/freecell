//! Finds a winning line from any position, so hints are always real progress.
//!
//! A best-first search over compact positions: it always explores the position
//! that looks closest to won, and never visits the same position twice.

use crate::game::{Card, Game, Move, Pile};
use std::collections::{BinaryHeap, HashSet};

#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    /// The moves to play, in order.
    Solved(Vec<Move>),
    /// Every reachable position was tried.
    Impossible,
    /// Gave up after `LIMIT` positions.
    Unknown,
}

/// Positions to look at before giving up.
pub const LIMIT: usize = 400_000;

const NONE: u8 = 255;
/// Seven cards dealt, and at most twelve more in sequence on the last of them.
const TALLEST: usize = 19;

#[derive(Clone, Copy)]
struct Position {
    columns: [[u8; TALLEST]; 8],
    heights: [u8; 8],
    cells: [u8; 4],
    home: [u8; 4],
}

struct Node {
    position: Position,
    parent: u32,
    step: Option<Move>,
    depth: u32,
}

impl Position {
    fn new(game: &Game) -> Self {
        let mut p = Position {
            columns: [[NONE; TALLEST]; 8],
            heights: [0; 8],
            cells: game.cells.map(|c| c.map_or(NONE, |c| c.0)),
            home: std::array::from_fn(|s| game.foundations[s].len() as u8),
        };
        for (i, column) in game.tableau.iter().enumerate() {
            for card in column {
                p.push(i, card.0);
            }
        }
        p
    }

    fn column(&self, i: usize) -> &[u8] {
        &self.columns[i][..self.heights[i] as usize]
    }

    fn push(&mut self, i: usize, card: u8) {
        self.columns[i][self.heights[i] as usize] = card;
        self.heights[i] += 1;
    }

    fn pop(&mut self, i: usize) {
        self.heights[i] -= 1;
        self.columns[i][self.heights[i] as usize] = NONE;
    }

    /// The same whichever order the columns and cells are in.
    fn key(&self) -> u64 {
        let mix = |h: u64, v: u64| {
            let h = (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            h ^ (h >> 29)
        };
        let columns = (0..8)
            .map(|i| mix(self.column(i).iter().fold(1, |h, &c| mix(h, c as u64 + 1)), 77))
            .fold(0u64, u64::wrapping_add);
        let cells = self
            .cells
            .iter()
            .filter(|&&c| c != NONE)
            .fold(0u64, |set, &c| set | 1 << c);
        mix(mix(columns, cells), 5)
    }

    fn fits_home(&self, card: u8) -> bool {
        self.home[card as usize / 13] == card % 13
    }

    /// Mirrors `Game::play`: send home cards that nothing can need.
    fn settle(&mut self) {
        loop {
            let safe = |card: u8| {
                let (suit, rank) = (card as usize / 13, card % 13);
                self.fits_home(card)
                    && (rank <= 1
                        || self.home[(suit + 1) % 4].min(self.home[(suit + 3) % 4]) >= rank)
            };
            if let Some(i) = (0..4).find(|&i| self.cells[i] != NONE && safe(self.cells[i])) {
                self.home[self.cells[i] as usize / 13] += 1;
                self.cells[i] = NONE;
            } else if let Some((i, card)) = (0..8)
                .find_map(|i| self.column(i).last().filter(|&&c| safe(c)).map(|&c| (i, c)))
            {
                self.home[card as usize / 13] += 1;
                self.pop(i);
            } else {
                return;
            }
        }
    }

    fn won(&self) -> bool {
        self.home == [13; 4]
    }

    /// Lower looks closer to won.
    fn distance(&self) -> u32 {
        let mut score = 4 * (52 - self.home.iter().map(|&h| h as u32).sum::<u32>());
        for i in 0..8 {
            let column = self.column(i);
            let mut lowest = NONE;
            for (at, &card) in column.iter().enumerate() {
                let rank = card % 13;
                // A card resting on a lower one must be moved out of its way.
                if rank > lowest {
                    score += 3;
                }
                lowest = lowest.min(rank);
                if self.fits_home(card) {
                    score += 2 * (column.len() - 1 - at) as u32;
                }
            }
            if column.is_empty() {
                score = score.saturating_sub(3);
            }
        }
        score + 2 * self.cells.iter().filter(|&&c| c != NONE).count() as u32
    }

    fn successors(&self, mut visit: impl FnMut(Position, Move)) {
        let free = self.cells.iter().position(|&c| c == NONE);
        let free_count = self.cells.iter().filter(|&&c| c == NONE).count();
        let empty = (0..8).find(|&i| self.heights[i] == 0);
        let empty_count = self.heights.iter().filter(|&&h| h == 0).count();
        let mut emit = |mut next: Position, card: u8, to: Pile| {
            next.settle();
            visit(next, Move { card: Card(card), to });
        };

        for i in 0..4 {
            let card = self.cells[i];
            if card == NONE {
                continue;
            }
            let mut without = *self;
            without.cells[i] = NONE;
            if self.fits_home(card) {
                let mut next = without;
                next.home[card as usize / 13] += 1;
                emit(next, card, Pile::Foundation(card as usize / 13));
            }
            for to in 0..8 {
                let fits = match self.column(to).last() {
                    Some(&top) => Card(card).stacks_on(Card(top)),
                    None => empty == Some(to),
                };
                if fits {
                    let mut next = without;
                    next.push(to, card);
                    emit(next, card, Pile::Tableau(to));
                }
            }
        }

        for from in 0..8 {
            let column = self.column(from);
            let Some(&top) = column.last() else { continue };
            let mut without = *self;
            without.pop(from);
            if self.fits_home(top) {
                let mut next = without;
                next.home[top as usize / 13] += 1;
                emit(next, top, Pile::Foundation(top as usize / 13));
            }
            if let Some(cell) = free {
                let mut next = without;
                next.cells[cell] = top;
                emit(next, top, Pile::Cell(cell));
            }
            // Every movable sequence at the end of the column, shortest first.
            for start in (0..column.len()).rev() {
                if start + 1 < column.len()
                    && !Card(column[start + 1]).stacks_on(Card(column[start]))
                {
                    break;
                }
                let run = &column[start..];
                for to in (0..8).filter(|&to| to != from) {
                    let (fits, spare) = match self.column(to).last() {
                        Some(&onto) => (Card(run[0]).stacks_on(Card(onto)), empty_count),
                        None => (empty == Some(to) && start > 0, empty_count - 1),
                    };
                    if fits && run.len() <= (free_count + 1) << spare {
                        let mut next = *self;
                        for _ in run {
                            next.pop(from);
                        }
                        for &card in run {
                            next.push(to, card);
                        }
                        emit(next, run[0], Pile::Tableau(to));
                    }
                }
            }
        }
    }
}

pub fn solve(game: &Game) -> Outcome {
    let start = Position::new(game);
    if start.won() {
        return Outcome::Solved(Vec::new());
    }
    let mut seen = HashSet::from([start.key()]);
    let mut nodes = vec![Node { position: start, parent: 0, step: None, depth: 0 }];
    // Highest first: lowest score, then the most recently found.
    let mut queue = BinaryHeap::from([(0i64, 0u32)]);
    let mut winner = None;

    while let Some((_, at)) = queue.pop() {
        let (position, depth) = (nodes[at as usize].position, nodes[at as usize].depth + 1);
        position.successors(|next, step| {
            if winner.is_some() || !seen.insert(next.key()) {
                return;
            }
            let id = nodes.len() as u32;
            nodes.push(Node { position: next, parent: at, step: Some(step), depth });
            queue.push((-(next.distance() as i64 * 2 + depth as i64), id));
            if next.won() {
                winner = Some(id);
            }
        });
        if let Some(mut at) = winner {
            let mut moves = Vec::new();
            while let Some(step) = nodes[at as usize].step {
                moves.push(step);
                at = nodes[at as usize].parent;
            }
            moves.reverse();
            return Outcome::Solved(moves);
        }
        if nodes.len() > LIMIT {
            return Outcome::Unknown;
        }
    }
    Outcome::Impossible
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Solve many deals across the range and replay each solution through the
    /// real rules, which must accept every move and end in a win.
    #[test]
    fn solutions_win_under_the_real_rules() {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let numbers: Vec<u32> = (0..320).map(|i| 1 + i * 100).collect();
        let (mut unsolved, mut slowest, mut longest) = (Vec::new(), 0.0f64, 0);
        std::thread::scope(|scope| {
            let workers: Vec<_> = numbers
                .chunks(numbers.len().div_ceil(threads))
                .map(|chunk| {
                    scope.spawn(move || {
                        let solve_one = |&number: &u32| {
                            let mut game = Game::deal(number);
                            let clock = std::time::Instant::now();
                            let outcome = solve(&game);
                            let seconds = clock.elapsed().as_secs_f64();
                            assert_ne!(outcome, Outcome::Impossible, "deal {number}");
                            let Outcome::Solved(moves) = outcome else {
                                return (number, seconds, None);
                            };
                            for step in &moves {
                                assert!(
                                    game.play(step.card, step.to).is_some(),
                                    "illegal {step:?} in deal {number}"
                                );
                            }
                            assert!(game.is_won(), "deal {number} not won");
                            (number, seconds, Some(moves.len()))
                        };
                        chunk.iter().map(solve_one).collect::<Vec<_>>()
                    })
                })
                .collect();
            for (number, seconds, moves) in workers.into_iter().flat_map(|w| w.join().unwrap()) {
                slowest = slowest.max(seconds);
                match moves {
                    Some(moves) => longest = longest.max(moves),
                    None => unsolved.push(number),
                }
            }
        });
        println!("unsolved {unsolved:?}, slowest {slowest:.2}s, longest {longest} moves");
        assert!(unsolved.len() <= numbers.len() / 100, "unsolved: {unsolved:?}");
    }

    #[test]
    fn dead_positions_are_recognised() {
        // Only black cards are exposed, none of them aces, and the cells are full.
        let mut game = Game::deal(1);
        let blockers: Vec<Card> =
            (0..52).map(Card).filter(|c| !c.is_red() && c.rank() > 0).take(12).collect();
        game.tableau = Default::default();
        game.cells = std::array::from_fn(|i| Some(blockers[i]));
        let buried = (0..52).map(Card).filter(|c| !blockers.contains(c));
        for (i, card) in buried.chain(blockers[4..].iter().copied()).enumerate() {
            game.tableau[i % 8].push(card);
        }
        assert!(!game.has_moves());
        assert!(game.is_valid());
        assert_eq!(solve(&game), Outcome::Impossible);
    }
}
