//! FreeCell rules. Knows nothing about drawing or input.

use serde::{Deserialize, Serialize};

/// The classic numbered deals. Every one can be won except `UNWINNABLE`.
pub const LAST_DEAL: u32 = 32_000;
pub const UNWINNABLE: u32 = 11_982;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub struct Card(pub u8);

impl Card {
    /// 0 = ace … 12 = king.
    pub fn rank(self) -> u8 {
        self.0 % 13
    }
    /// 0 = spades, 1 = hearts, 2 = clubs, 3 = diamonds.
    pub fn suit(self) -> u8 {
        self.0 / 13
    }
    pub fn is_red(self) -> bool {
        self.suit() % 2 == 1
    }
    /// Whether this card may be placed on `below` in a column.
    pub fn stacks_on(self, below: Card) -> bool {
        self.is_red() != below.is_red() && self.rank() + 1 == below.rank()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Pile {
    Cell(usize),
    Foundation(usize),
    Tableau(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move {
    pub card: Card,
    pub to: Pile,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Game {
    pub cells: [Option<Card>; 4],
    /// Indexed by suit.
    pub foundations: [Vec<Card>; 4],
    pub tableau: [Vec<Card>; 8],
}

impl Game {
    /// Deal one of the classic numbered games, using the same shuffle as the
    /// original so the numbers match those published elsewhere.
    pub fn deal(number: u32) -> Self {
        // The original orders its deck A♣ A♦ A♥ A♠ 2♣ …
        let mut deck: Vec<Card> =
            (0..52).map(|i| Card([2, 3, 1, 0][i as usize % 4] * 13 + i / 4)).collect();
        let mut state = number;
        let mut tableau: [Vec<Card>; 8] = Default::default();
        for i in 0..52 {
            state = state.wrapping_mul(214_013).wrapping_add(2_531_011) & 0x7FFF_FFFF;
            let pick = (state >> 16) as usize % deck.len();
            tableau[i % 8].push(deck.swap_remove(pick));
        }
        Game { cells: [None; 4], foundations: Default::default(), tableau }
    }

    pub fn cards(&self, pile: Pile) -> &[Card] {
        match pile {
            Pile::Cell(i) => self.cells[i].as_slice(),
            Pile::Foundation(i) => &self.foundations[i],
            Pile::Tableau(i) => &self.tableau[i],
        }
    }

    pub fn piles() -> impl Iterator<Item = Pile> {
        (0..4)
            .map(Pile::Cell)
            .chain((0..4).map(Pile::Foundation))
            .chain((0..8).map(Pile::Tableau))
    }

    pub fn locate(&self, card: Card) -> (Pile, usize) {
        Self::piles()
            .find_map(|p| Some((p, self.cards(p).iter().position(|&c| c == card)?)))
            .expect("every card is always in some pile")
    }

    /// The card plus everything on top of it, if they form a movable sequence.
    /// Cards on the foundations stay there.
    pub fn run_from(&self, card: Card) -> Option<&[Card]> {
        let (pile, index) = self.locate(card);
        let run = &self.cards(pile)[index..];
        let movable = match pile {
            Pile::Cell(_) => true,
            Pile::Foundation(_) => false,
            Pile::Tableau(_) => run.windows(2).all(|w| w[1].stacks_on(w[0])),
        };
        movable.then_some(run)
    }

    /// How many cards can be moved together, by way of the empty cells and columns.
    pub fn capacity(&self, to: Pile) -> usize {
        let cells = self.cells.iter().filter(|c| c.is_none()).count();
        let columns = (0..8)
            .filter(|&i| self.tableau[i].is_empty() && to != Pile::Tableau(i))
            .count();
        (cells + 1) << columns
    }

    /// Whether the card belongs there, ignoring how many cards can be carried.
    pub fn fits(&self, card: Card, to: Pile) -> bool {
        let Some(run) = self.run_from(card) else {
            return false;
        };
        if self.locate(card).0 == to {
            return false;
        }
        match to {
            Pile::Cell(i) => run.len() == 1 && self.cells[i].is_none(),
            Pile::Foundation(i) => {
                run.len() == 1
                    && card.suit() as usize == i
                    && card.rank() as usize == self.foundations[i].len()
            }
            Pile::Tableau(i) => self.tableau[i].last().is_none_or(|&top| card.stacks_on(top)),
        }
    }

    pub fn can_move(&self, card: Card, to: Pile) -> bool {
        self.fits(card, to)
            && self.run_from(card).is_some_and(|run| run.len() <= self.capacity(to))
    }

    fn transfer(&mut self, card: Card, to: Pile) {
        let (from, index) = self.locate(card);
        let run = match from {
            Pile::Cell(i) => self.cells[i].take().into_iter().collect(),
            Pile::Foundation(i) => self.foundations[i].split_off(index),
            Pile::Tableau(i) => self.tableau[i].split_off(index),
        };
        match to {
            Pile::Cell(i) => self.cells[i] = run.first().copied(),
            Pile::Foundation(i) => self.foundations[i].extend(run),
            Pile::Tableau(i) => self.tableau[i].extend(run),
        }
    }

    /// Make a move, then send home every card that can no longer be useful.
    /// Returns the cards sent home in order, or `None` if the move is illegal.
    pub fn play(&mut self, card: Card, to: Pile) -> Option<Vec<Card>> {
        if !self.can_move(card, to) {
            return None;
        }
        self.transfer(card, to);
        let mut sent = Vec::new();
        while let Some(card) = self.safe_card() {
            self.transfer(card, Pile::Foundation(card.suit() as usize));
            sent.push(card);
        }
        Some(sent)
    }

    /// An exposed card that fits its foundation and that nothing left in play
    /// could ever need to be placed on.
    fn safe_card(&self) -> Option<Card> {
        let home = |suit: usize| self.foundations[suit].len();
        let exposed =
            self.cells.iter().flatten().chain(self.tableau.iter().filter_map(|c| c.last()));
        exposed
            .copied()
            .filter(|&card| {
                let (suit, rank) = (card.suit() as usize, card.rank() as usize);
                let opposite = home((suit + 1) % 4).min(home((suit + 3) % 4));
                rank == home(suit) && (rank <= 1 || opposite >= rank)
            })
            .min_by_key(|c| c.rank())
    }

    /// Where a single click should send this card.
    pub fn best_target(&self, card: Card) -> Option<Pile> {
        let (from, index) = self.locate(card);
        let empty = |i: &usize| self.tableau[*i].is_empty();
        let single = self.run_from(card)?.len() == 1;
        let cells = (0..4)
            .filter(|_| single && matches!(from, Pile::Tableau(_)))
            .map(Pile::Cell);
        std::iter::once(Pile::Foundation(card.suit() as usize))
            .chain((0..8).filter(|i| !empty(i)).map(Pile::Tableau))
            // An empty column is worth more than a cell, so use it last.
            .chain(cells)
            .chain(
                (0..8)
                    // Moving a whole column to another empty one achieves nothing.
                    .filter(|i| empty(i) && !(index == 0 && matches!(from, Pile::Tableau(_))))
                    .map(Pile::Tableau),
            )
            .find(|&to| self.can_move(card, to))
    }

    pub fn has_moves(&self) -> bool {
        let exposed =
            self.cells.iter().flatten().chain(self.tableau.iter().filter_map(|c| c.last()));
        exposed.copied().any(|card| Self::piles().any(|to| self.can_move(card, to)))
    }

    pub fn is_won(&self) -> bool {
        self.foundations.iter().all(|f| f.len() == 13)
    }

    /// Guards against a damaged save file: exactly one of each card.
    pub fn is_valid(&self) -> bool {
        let mut seen = [false; 52];
        for card in Self::piles().flat_map(|p| self.cards(p)) {
            match seen.get_mut(card.0 as usize) {
                Some(s) if !*s => *s = true,
                _ => return false,
            }
        }
        seen.iter().all(|&s| s)
            && self.foundations.iter().enumerate().all(|(s, f)| {
                f.iter().enumerate().all(|(r, c)| c.0 as usize == s * 13 + r)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u8 = 0;
    const H: u8 = 1;
    const C: u8 = 2;
    const D: u8 = 3;

    fn card(suit: u8, rank: u8) -> Card {
        Card(suit * 13 + rank - 1)
    }

    fn empty() -> Game {
        Game { cells: [None; 4], foundations: Default::default(), tableau: Default::default() }
    }

    #[test]
    fn deals_match_the_published_numbers() {
        let row = |number, row: usize| Game::deal(number).tableau.map(|c| c[row]);
        assert_eq!(
            row(1, 0),
            [card(D, 11), card(D, 2), card(H, 9), card(C, 11), card(D, 5), card(H, 7), card(C, 7), card(H, 5)]
        );
        assert_eq!(
            row(617, 0),
            [card(D, 7), card(D, 1), card(C, 5), card(S, 3), card(S, 5), card(C, 8), card(D, 2), card(H, 1)]
        );
        let game = Game::deal(1);
        assert!(game.is_valid());
        assert_eq!(game.tableau.map(|c| c.len()), [7, 7, 7, 7, 6, 6, 6, 6]);
    }

    #[test]
    fn cells_hold_one_card_each() {
        let mut g = empty();
        g.tableau[0] = vec![card(S, 9), card(H, 8)];
        g.cells[0] = Some(card(C, 5));
        assert!(!g.can_move(card(H, 8), Pile::Cell(0)));
        assert!(g.can_move(card(H, 8), Pile::Cell(1)));
        assert!(!g.can_move(card(S, 9), Pile::Cell(1)), "a run does not fit in a cell");
    }

    #[test]
    fn run_length_is_limited_by_empty_cells_and_columns() {
        let mut g = empty();
        g.tableau[0] = vec![card(S, 9), card(H, 8), card(S, 7), card(H, 6)];
        g.tableau[1] = vec![card(D, 10)];
        for i in 2..8 {
            g.tableau[i] = vec![card(C, 13)];
        }
        g.cells = [Some(card(C, 1)), None, None, None];
        assert!(g.can_move(card(S, 9), Pile::Tableau(1)));
        g.cells[1] = Some(card(C, 2));
        assert!(g.fits(card(S, 9), Pile::Tableau(1)));
        assert!(!g.can_move(card(S, 9), Pile::Tableau(1)), "two cells carry three cards");
        g.tableau[7].clear();
        assert!(g.can_move(card(S, 9), Pile::Tableau(1)), "an empty column doubles it");
        assert!(!g.can_move(card(S, 9), Pile::Tableau(7)), "but not when moving into it");
    }

    #[test]
    fn broken_sequences_and_foundation_cards_stay_put() {
        let mut g = empty();
        g.tableau[0] = vec![card(S, 9), card(S, 8)];
        g.foundations[1] = vec![card(H, 1)];
        assert!(g.run_from(card(S, 9)).is_none());
        assert!(g.run_from(card(H, 1)).is_none());
    }

    #[test]
    fn only_cards_nothing_needs_are_sent_home() {
        let mut g = empty();
        g.tableau[0] = vec![card(S, 3), card(H, 2), card(H, 1)];
        g.tableau[1] = vec![card(S, 1), card(D, 9)];
        // The aces and twos go; the 3♠ stays, as the 2♦ could still need it.
        let sent = g.play(card(D, 9), Pile::Cell(0)).unwrap();
        assert_eq!(sent, [card(H, 1), card(S, 1), card(H, 2)]);
        g.foundations[0].push(card(S, 2));
        assert_eq!(g.safe_card(), None);
        g.foundations[3].extend([card(D, 1), card(D, 2)]);
        assert_eq!(g.safe_card(), Some(card(S, 3)));
    }
}
