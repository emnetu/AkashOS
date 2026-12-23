//! Draws what was typed, and nothing else.
//!
//! A letter changes the text of one row. Lines that come or go change their own block, and
//! the blocks below only learn what number they start with now.

use std::rc::Rc;

use leptos::prelude::*;
use web_sys::{Element, HtmlElement, Node};

use super::{
    lines::{BLOCK, Block, Sheet, letter_at, new, write_marked},
    syntax::Painter,
    text::{Line, Moved, units},
};

/// How much of the view stays free between the caret and the edge, in pixels.
const EDGE: f64 = 8.0;
/// From here on it is quicker to draw everything anew, and only what is in sight at once.
const MANY: usize = 1_000;

impl Sheet {
    /// Brings the rows up to date with the text.
    pub(super) fn follow(self: &Rc<Self>) {
        let moves = self.file.take_moves();
        // Otherwise all of it is about to be drawn anew.
        let is_drawn = self.drawn.get() == self.file.turn.get_untracked();
        let Some(moved) = moves.into_iter().reduce(Moved::then).filter(|_| is_drawn) else {
            return;
        };
        if moved.old.min(moved.new) == 0 || moved.old.max(moved.new) > MANY {
            self.file.top.set_value(None);
            self.file.turn.update(|turn| *turn += 1);
            return;
        }
        if moved.old == moved.new {
            self.rewrite(moved);
        } else {
            self.replace(moved);
        }
        self.mark();
        if self.has_focus() {
            self.show_selection();
            self.reveal();
        }
        self.scrolled();
    }

    fn rewrite(&self, moved: Moved) {
        let blocks = self.blocks.borrow();
        self.file.text.with_value(|text| {
            for line in moved.line..moved.line + moved.new {
                let at = blocks.partition_point(|block| block.first + block.count <= line);
                let Some(block) = blocks.get(at).filter(|block| block.filled.get()) else {
                    continue;
                };
                let row = block.element.children().item((line - block.first) as u32);
                if let Some(row) = row {
                    write(&row, &text.lines()[line]);
                    self.painter.row(&row);
                }
            }
            self.widen(&text.lines()[moved.line..moved.line + moved.new]);
        });
    }

    /// The first block that was touched takes in every new line. The others only lose some.
    fn replace(&self, moved: Moved) {
        let end = moved.line + moved.old;
        let mut blocks = self.blocks.borrow_mut();
        let from = blocks.partition_point(|block| block.first + block.count <= moved.line);
        self.file.text.with_value(|text| {
            let lines = &text.lines()[moved.line..moved.line + moved.new];
            let mut coming = lines;
            for block in &mut blocks[from..] {
                if block.first >= end {
                    break;
                }
                let start = moved.line.max(block.first) - block.first;
                let going = end.min(block.first + block.count) - block.first - start;
                let coming = std::mem::take(&mut coming);
                if block.filled.get() {
                    exchange(&self.painter, &block.element, start, going, coming);
                }
                block.count = block.count + coming.len() - going;
            }
            self.widen(lines);
        });
        for block in &blocks[from..] {
            if block.count == 0 {
                block.element.remove();
            }
        }
        blocks.retain(|block| block.count > 0);
        let more = split(&self.painter, &mut blocks, from);
        let mut first = blocks[from].first;
        for block in &mut blocks[from..] {
            if block.first != first {
                block.first = first;
                block.number();
            }
            first += block.count;
        }
        self.count(first);
        self.expect(&blocks[from..=from + more]);
    }

    /// Lines that don't wrap give the view its width.
    fn widen(&self, lines: &[Line]) {
        let widest = lines.iter().map(|line| units(&line.text)).max();
        if let Some(widest) = widest.filter(|widest| *widest > self.widest.get()) {
            self.widest.set(widest);
            let style = self.scroller.style();
            let _ = style.set_property("--widest", &widest.to_string());
        }
    }

    /// Moves the view by the least that brings the caret into sight.
    pub(super) fn reveal(&self) {
        let head = self.file.span.get_untracked().head;
        let Some(row) = self.row(head.line) else {
            return;
        };
        let Some((view, scale)) = self.seen() else {
            return;
        };
        let letter = letter_at(&row, head.at);
        let (high, wide) = (
            f64::from(self.scroller.client_height()) * scale,
            f64::from(self.scroller.client_width()) * scale,
        );
        let down = past(
            letter.top(),
            letter.bottom(),
            view.top(),
            view.top() + high,
            EDGE * scale,
        );
        let across = match self.scroller.has_attribute("data-wrap") {
            true => 0.0,
            false => {
                // The line numbers stand at the left, so that edge is further in.
                let numbers = self.numbers() * scale;
                let long = self
                    .file
                    .text
                    .with_value(|text| units(text.line(head.line)));
                let caret = match head.at {
                    _ if long == 0 => row.get_bounding_client_rect().left() + numbers,
                    at if at < long => letter.left(),
                    _ => letter.right(),
                };
                let edge = 3.0 * EDGE * scale;
                let past = past(
                    caret,
                    caret,
                    view.left() + numbers,
                    view.left() + wide,
                    edge,
                );
                let start = row.get_bounding_client_rect().left();
                match past < 0.0 && caret - start < wide - edge {
                    // All of it from the first letter on, if there is room for that.
                    true => -self.left() * scale,
                    false => past,
                }
            }
        };
        if down != 0.0 || across != 0.0 {
            self.holding.set(false);
            self.scroller
                .scroll_by_with_x_and_y(across / scale, down / scale);
        }
    }
}

/// How far something reaches past one of two edges.
fn past(start: f64, end: f64, from: f64, to: f64, edge: f64) -> f64 {
    if start < from + edge {
        start - from - edge
    } else if end > to - edge {
        end - to + edge
    } else {
        0.0
    }
}

/// Keep a single text node for ordinary lines and a break for an empty one.
pub(super) fn write(row: &Element, line: &Line) {
    if line.text.is_empty() {
        row.set_text_content(None);
        let _ = row.append_child(&new("br", ""));
        return;
    }
    if write_marked(row, &line.text) {
        return;
    }
    let only = row
        .first_child()
        .filter(|text| text.node_type() == Node::TEXT_NODE && text.next_sibling().is_none());
    match only {
        Some(text) => text.set_node_value(Some(&line.text)),
        None => row.set_text_content(Some(&line.text)),
    }
}

/// Puts new rows in place of others, and keeps as many as it can.
fn exchange(painter: &Painter, block: &HtmlElement, start: usize, going: usize, coming: &[Line]) {
    let rows = block.children();
    let stays = going.min(coming.len());
    for (at, line) in coming.iter().enumerate().take(stays) {
        if let Some(row) = rows.item((start + at) as u32) {
            write(&row, line);
            painter.row(&row);
        }
    }
    let next = rows.item((start + stays) as u32);
    if going > stays {
        let mut row = next;
        for _ in stays..going {
            let Some(old) = row else { break };
            row = old.next_element_sibling();
            painter.forget(&old);
            old.remove();
        }
        return;
    }
    let before: Option<&Node> = next.as_deref();
    for line in &coming[stays..] {
        let row = new("div", "w-work-line");
        write(&row, line);
        let _ = block.insert_before(&row, before);
        painter.row(&row);
    }
}

/// A block that grew too long becomes several. Says how many came.
fn split(painter: &Painter, blocks: &mut Vec<Block>, at: usize) -> usize {
    let mut more = 0;
    while let Some(block) = blocks.get_mut(at).filter(|block| block.count > 2 * BLOCK) {
        // From the end, so that what was there keeps its place.
        let count = BLOCK;
        block.count -= count;
        let next = Block::new(block.first + block.count, count);
        let _ = block.element.after_with_node_1(&next.element);
        if block.filled.get() {
            let rows = block.element.children();
            if let Some(mut row) = rows.item(block.count as u32) {
                loop {
                    let after = row.next_element_sibling();
                    let _ = next.element.append_child(&row);
                    // Its colours were lost on the way.
                    painter.row(&row);
                    match after {
                        Some(after) => row = after,
                        None => break,
                    }
                }
            }
            next.filled.set(true);
            painter.block(&next.element);
        }
        blocks.insert(at + 1, next);
        more += 1;
    }
    more
}
