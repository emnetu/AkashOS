use super::Gpu;
use crate::{
    motion::{Cell, Cue, Rect, score::*},
    shell::Shell,
};

#[derive(Default)]
pub(super) struct Performance {
    flight: Option<Flight>,
    echo: Option<Echo>,
    alarm: Option<f64>,
    settled: bool,
}

struct Flight {
    start: f64,
    origin: [f32; 3],
    landing: Option<Landing>,
}

struct Landing {
    at: f64,
    cells: Vec<Cell>,
    last_due: f32,
}

struct Echo {
    at: f64,
    cells: Vec<Cell>,
    strength: f32,
    inward: bool,
}

impl Flight {
    fn new(now: f64, from: Option<Rect>, home: [f32; 3]) -> Self {
        let origin = from.map_or(home, |rect| {
            let (x, y) = rect.centre();
            [x, y, (rect.h * 0.45).clamp(18.0, 78.0)]
        });
        Self {
            start: now,
            origin,
            landing: None,
        }
    }

    fn spread(&self, now: f64) -> f32 {
        let t = ((now - self.start) as f32 + 12.0) / 490.0;
        1.0 - (1.0 - t.min(1.0)).powi(3)
    }
}

impl Performance {
    pub fn cue(&mut self, cue: Cue, now: f64, home: [f32; 3], shell: Shell, gpu: &Gpu) {
        match cue {
            Cue::Cancel => *self = Self::default(),
            Cue::Stir { from } => {
                self.alarm = None;
                self.settled = false;
                self.echo = None;
                self.flight = Some(Flight::new(now, from, home));
                gpu.avoid(&shell.canvas.stones());
            }
            Cue::Gather { cells, from, .. } => {
                let flight = self
                    .flight
                    .get_or_insert_with(|| Flight::new(now, from, home));
                let last_due = cells.last().map_or(GATHER_MS, |cell| cell.due_ms);
                flight.landing = Some(Landing {
                    at: now,
                    cells,
                    last_due,
                });
            }
            Cue::Scatter { .. } => {
                self.alarm = Some(now);
                self.echo = None;
            }
            Cue::Release { cells } => {
                if self.flight.as_ref().is_some_and(|f| f.landing.is_some()) {
                    self.flight = None;
                }
                self.echo = Some(Echo {
                    at: now,
                    cells,
                    strength: 0.84,
                    inward: false,
                });
            }
            Cue::Set { rect } | Cue::Lift { rect } => {
                let cell = Cell {
                    rect,
                    radius: 14.0,
                    weight: 1.0,
                    due_ms: 0.0,
                };
                self.echo = Some(Echo {
                    at: now,
                    cells: vec![cell],
                    strength: 0.32,
                    inward: matches!(cue, Cue::Set { .. }),
                });
            }
        }
    }

    pub fn draw(&mut self, gpu: &Gpu, home: [f32; 3], now: f64) -> (&'static str, &'static str) {
        if let Some(at) = self.alarm {
            let t = (now - at) as f32;
            let fade = (t / RELEASE_MS).min(1.0);
            if let Some(flight) = &self.flight {
                gpu.air(flight.origin, flight.spread(now), 1.0 - fade, fade);
            }
            gpu.air(home, 0.0, fade, 1.0 - (t / 1500.0).min(1.0));
            if fade < 1.0 {
                return ("dispersing", "error");
            }
            self.flight = None;
            self.settled = true;
            if t < 1500.0 {
                return ("settled", "error");
            }
            self.alarm = None;
        }
        if let Some(flight) = &self.flight {
            let spread = flight.spread(now);
            // Even a synchronous answer gets an outward stroke before gathering.
            let Some(landing) = &flight.landing else {
                gpu.air(flight.origin, spread, 1.0, 0.0);
                return ("dispersing", "thinking");
            };
            let begin = landing.at.max(flight.start + 65.0);
            if now <= begin {
                gpu.air(flight.origin, spread, 1.0, 0.0);
                return ("dispersing", "thinking");
            }
            let elapsed = (now - landing.at) as f32;
            if elapsed < landing.last_due + BLOOM_MS {
                gpu.paper(flight.origin, spread, &landing.cells, |cell| {
                    // Leave one beat to see the shape before the words come through.
                    let travel_ms = cell.due_ms - (begin - landing.at) as f32 - STAGGER_MS;
                    let travel = ((now - begin) as f32 / travel_ms.max(1.0)).min(1.0);
                    let bloom = ((elapsed - cell.due_ms) / BLOOM_MS).clamp(0.0, 1.0);
                    (0.79 * travel + 0.21 * bloom, 1.0 - bloom)
                });
                let reappear = ((elapsed - landing.last_due) / BLOOM_MS).clamp(0.0, 1.0);
                if reappear > 0.0 {
                    gpu.air(home, 0.0, reappear, 0.0);
                }
                return ("forming", "delivering");
            }
            self.flight = None;
            self.settled = true;
        }
        if let Some(echo) = &self.echo {
            let t = (now - echo.at) as f32 / RELEASE_MS;
            if t < 1.0 {
                let grain = if echo.inward { t } else { 1.0 - t };
                gpu.paper(home, 1.0, &echo.cells, |_| {
                    (0.42 + 0.37 * grain, echo.strength * (1.0 - t))
                });
            } else {
                self.echo = None;
            }
        }
        gpu.air(home, 0.0, 1.0, 0.0);
        (if self.settled { "settled" } else { "idle" }, "idle")
    }
}
