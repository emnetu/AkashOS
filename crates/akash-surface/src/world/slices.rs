//! Long work, one piece per frame, so nothing holds up a key or a hand.

use std::collections::VecDeque;

use leptos::prelude::*;

type Piece = Box<dyn FnOnce()>;

#[derive(Clone, Copy)]
pub struct Slices {
    pieces: StoredValue<VecDeque<Piece>, LocalStorage>,
    running: StoredValue<bool>,
}

impl Slices {
    pub fn new() -> Self {
        Self {
            pieces: StoredValue::new_local(VecDeque::new()),
            running: StoredValue::new(false),
        }
    }

    pub fn add(&self, piece: impl FnOnce() + 'static) {
        self.pieces
            .update_value(|pieces| pieces.push_back(Box::new(piece)));
        if !self.running.get_value() {
            self.running.set_value(true);
            self.next();
        }
    }

    fn next(self) {
        request_animation_frame(move || {
            match self.pieces.try_update_value(VecDeque::pop_front).flatten() {
                Some(piece) => {
                    piece();
                    self.next();
                }
                None => self.running.set_value(false),
            }
        });
    }
}
