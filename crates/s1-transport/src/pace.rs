use std::collections::VecDeque;

pub const SMALLEST_PIECE: u64 = 8 * 1024;
const LARGEST_PIECE: u64 = 1024 * 1024;
const FIRST_WINDOW: u64 = 4 * SMALLEST_PIECE;
const LARGEST_WINDOW: u64 = PIECES * LARGEST_PIECE;
const PIECES: u64 = 4;
const SPREAD: f64 = 2.0;
const RECENT: usize = 3;
const CALM_MS: f64 = 30.0;
const CROWDED_MS: f64 = 120.0;
const LONGEST_PIECES_MS: f64 = 2000.0;
const SLOWEST_LINK: f64 = 125.0;
const CAREFUL: f64 = 0.25;

#[derive(Debug)]
pub struct Piece {
    pub bytes: u64,
    flying: u64,
    sent: f64,
}

impl Piece {
    pub fn echo(&self) -> Echo {
        Echo {
            sent: self.sent,
            held: self.flying - self.bytes,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Echo {
    sent: f64,
    held: u64,
}

#[derive(Debug)]
pub enum Turn {
    Send(Piece),
    At(f64),
    Full,
}

#[derive(Clone, Copy, Debug)]
struct Heard {
    took: f64,
    held: u64,
}

#[derive(Debug)]
pub struct Pace {
    window: u64,
    flying: u64,
    pieces: u64,
    growth: f64,
    next: f64,
    fastest: f64,
    calm: f64,
    asked: VecDeque<f64>,
    recent: VecDeque<Heard>,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            window: FIRST_WINDOW,
            flying: 0,
            pieces: 0,
            growth: 1.0,
            next: 0.0,
            fastest: f64::INFINITY,
            calm: f64::NEG_INFINITY,
            asked: VecDeque::new(),
            recent: VecDeque::with_capacity(RECENT),
        }
    }
}

impl Pace {
    pub fn take(&mut self, now: f64, wanted: u64) -> Turn {
        let piece = (self.window / PIECES).clamp(SMALLEST_PIECE, LARGEST_PIECE);
        let bytes = if wanted <= piece + piece / 4 {
            wanted
        } else {
            piece
        };
        if self.pieces > 0 {
            if self.pieces >= PIECES || self.flying + bytes > self.window {
                return Turn::Full;
            }
            if now < self.next {
                return Turn::At(self.next);
            }
        }
        self.pieces += 1;
        self.flying += bytes;
        self.asked.push_back(now);
        if self.fastest.is_finite() {
            self.next = now + bytes as f64 * self.fastest / self.window as f64 / SPREAD;
        }
        Turn::Send(Piece {
            bytes,
            flying: self.flying,
            sent: now,
        })
    }

    pub fn heard(&mut self, echo: Echo, now: f64) {
        let took = (now - echo.sent).max(0.1);
        self.asked.retain(|sent| *sent > echo.sent);
        self.fastest = self.fastest.min(took);
        if took <= self.calm_limit() {
            self.calm = echo.sent;
        }
        if self.recent.len() == RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(Heard {
            took,
            held: echo.held,
        });
        let least = self.recent.iter().map(|h| h.took).fold(took, f64::min);
        if self.recent.len() < RECENT || least <= self.fastest + CROWDED_MS {
            return;
        }
        let smallest = self.smallest_window();
        if self.window <= smallest {
            if self.recent.iter().all(|h| h.held <= smallest) {
                self.fastest = least;
            }
            return;
        }
        let rates = self.recent.iter().map(|h| h.held as f64 / h.took);
        let rate = rates.fold(0.0, f64::max);
        self.resize((rate * (self.fastest + CROWDED_MS)).min(self.window as f64));
        self.growth = CAREFUL;
    }

    pub fn delivered(&mut self, piece: &Piece, now: f64) {
        self.dropped(piece);
        let window = self.window as f64;
        let took = (now - piece.sent).max(0.1);
        let most = piece.flying as f64 / took * (self.fastest + LONGEST_PIECES_MS);
        let mut wanted = window;
        if self.is_calm(piece.sent, now) {
            let share = piece.bytes as f64 / window;
            wanted += self.growth * piece.bytes as f64;
            self.growth = (self.growth * (1.0 + share)).min(1.0);
        }
        self.resize(wanted.min(most.max(window / 2.0)));
    }

    pub fn lost(&mut self, piece: &Piece) {
        self.dropped(piece);
        self.growth = CAREFUL;
        self.resize(self.window as f64 / 2.0);
    }

    pub fn dropped(&mut self, piece: &Piece) {
        self.pieces -= 1;
        self.flying -= piece.bytes;
    }

    fn calm_limit(&self) -> f64 {
        self.fastest + CALM_MS.max(self.fastest / 10.0)
    }

    fn is_calm(&self, since: f64, now: f64) -> bool {
        let overdue = now - self.calm_limit();
        self.calm >= since && self.asked.front().is_none_or(|sent| *sent >= overdue)
    }

    fn smallest_window(&self) -> u64 {
        ((self.fastest * SLOWEST_LINK) as u64).clamp(SMALLEST_PIECE, LARGEST_PIECE / 8)
    }

    fn resize(&mut self, window: f64) {
        self.window = (window as u64).clamp(self.smallest_window(), LARGEST_WINDOW);
    }
}

#[cfg(test)]
mod tests;
