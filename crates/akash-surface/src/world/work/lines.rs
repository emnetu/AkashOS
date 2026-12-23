//! The lines of a file.
//!
//! They stand in blocks, and the browser leaves out every block that is out of sight, so
//! 20,000 lines are as quick as 200. The text, the selection and the line at the top belong
//! to the file. What is drawn here follows them, and can go and come back at any time.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use leptos::{html, prelude::*};
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use web_sys::{DomRect, Element, Event, HtmlElement, KeyboardEvent, Node};

use super::{
    super::measure,
    patch::write,
    state::{File, State, Top, Work},
    syntax::{self, Painter},
    text::{Span, Spot, Text, units},
};

/// Lines in one block.
pub(super) const BLOCK: usize = 50;
/// How far `Alt PgDn` goes.
const STRIDE: isize = 50;
/// The longest that drawing may take within one frame.
const SLICE_MS: f64 = 6.0;
/// Heights are guessed until a block comes into sight, so a place is only exact after a
/// few frames.
const SETTLING: u8 = 3;

pub(super) struct Block {
    pub element: HtmlElement,
    pub first: usize,
    pub count: usize,
    pub filled: Cell<bool>,
}

pub(super) struct Sheet {
    pub file: File,
    pub scroller: HtmlElement,
    pub blocks: RefCell<Vec<Block>>,
    /// Which text of the file was drawn.
    pub drawn: Cell<u32>,
    /// The row with the caret.
    here: RefCell<Option<Element>>,
    /// The rows with what someone changed before they went away.
    last: RefCell<Vec<Element>>,
    /// Goes up with every drawing, so that an older one stops.
    drawing: Cell<u32>,
    putting: Cell<u32>,
    /// The view is on its way to a line, so what passes by doesn't count.
    pub holding: Cell<bool>,
    /// Several keys are making one letter, and the browser writes it into its row.
    pub composing: Cell<bool>,
    /// Another text came meanwhile and isn't drawn yet.
    pub late: Cell<bool>,
    waiting: Cell<bool>,
    /// How wide a letter is, how high a line and how wide the view, in the view's own pixels.
    size: Cell<(f64, f64, f64)>,
    /// How high the view is.
    high: Cell<f64>,
    /// How far below its upper edge the caret stands, while it is in sight.
    stood: Cell<Option<f64>>,
    digits: Cell<usize>,
    pub widest: Cell<usize>,
    pub painter: Painter,
}

impl Block {
    pub fn new(first: usize, count: usize) -> Self {
        let block = Self {
            element: new("div", "w-work-block"),
            first,
            count,
            filled: Cell::new(false),
        };
        block.number();
        block
    }

    /// Tells the rows where to count from.
    pub fn number(&self) {
        let style = self.element.style();
        let _ = style.set_property("--from", &self.first.to_string());
    }
}

#[component]
pub fn Lines(work: Work, file: File) -> impl IntoView {
    let node = NodeRef::<html::Div>::new();
    let sheet = StoredValue::new_local(None::<Rc<Sheet>>);
    let with = move |act: &dyn Fn(&Rc<Sheet>)| {
        // Not inside the store, because what is done here can lead back to it.
        if let Some(sheet) = sheet.get_value() {
            act(&sheet);
        }
    };
    let settings = work.area.world.shell.settings;
    let wraps = Memo::new(move |_| settings.with(|settings| settings.wrap_lines));
    let look = Memo::new(move |_| settings.with(|now| (now.wrap_lines, now.code_size)));

    Effect::new(move |before: Option<Option<(u32, (bool, u8))>>| {
        let now = (file.turn.get(), look.get());
        file.go.track();
        let node = node.get()?;
        if sheet.with_value(Option::is_none) {
            sheet.set_value(Some(Rc::new(Sheet::new(file, node.into()))));
        }
        with(&|sheet| {
            // A letter that isn't complete yet lives only in its row.
            if sheet.composing.get() {
                sheet.late.set(true);
                return;
            }
            match before.flatten() {
                Some((turn, _)) if turn == now.0 => sheet.break_anew(),
                _ => sheet.draw(),
            }
            sheet.put();
            if sheet.has_focus() {
                sheet.show_selection();
            }
        });
        Some(now)
    });
    Effect::new(move |_| {
        file.draft.edits.track();
        file.span.track();
        with(&|sheet| {
            sheet.follow();
            sheet.mark();
            sheet.scrolled();
        });
    });
    Effect::new(move |_| {
        file.draft.marked.track();
        with(&|sheet| sheet.mark_last());
    });
    measure::size(node, move |_| with(&|sheet| sheet.resized()));

    let selected = Closure::<dyn Fn(Event)>::new(move |_| with(&|sheet| sheet.read_selection()));
    let listen = selected.as_ref().unchecked_ref();
    let _ = document().add_event_listener_with_callback("selectionchange", listen);
    let selected = StoredValue::new_local(selected);
    on_cleanup(move || {
        selected.with_value(|selected| {
            let listen = selected.as_ref().unchecked_ref();
            let _ = document().remove_event_listener_with_callback("selectionchange", listen);
        });
        with(&|sheet| sheet.drawing.set(sheet.drawing.get().wrapping_add(1)));
        sheet.set_value(None);
    });

    view! {
        <div
            node_ref=node
            class="source w-work-lines"
            role="textbox"
            tabindex="0"
            contenteditable="true"
            spellcheck="false"
            autocapitalize="off"
            translate="no"
            aria-multiline="true"
            aria-label=file.path.get_value()
            aria-busy=move || (file.state.get() == State::Loading).then_some("true")
            data-first
            data-field=file.field()
            data-wrap=move || wraps.get().then_some("")
            on:scroll=move |_| with(&|sheet| sheet.scrolled())
            on:wheel=move |_| with(&|sheet| sheet.holding.set(false))
            on:pointerdown=move |_| with(&|sheet| sheet.touched())
            on:focus=move |_| with(&|sheet| sheet.show_selection())
            on:keydown=move |event| with(&|sheet| sheet.press(&event))
            on:beforeinput=move |event| with(&|sheet| sheet.before_input(&event))
            on:compositionstart=move |_| with(&|sheet| sheet.compose())
            on:compositionend=move |event| with(&|sheet| sheet.composed(&event))
            on:copy=move |event| with(&|sheet| {
                sheet.copy(&event);
            })
            on:cut=move |event| with(&|sheet| sheet.cut(&event))
            on:paste=move |event| with(&|sheet| sheet.paste(&event))

        ></div>
    }
}

impl Sheet {
    fn new(file: File, scroller: HtmlElement) -> Self {
        Self {
            file,
            painter: syntax::paint(&file.path.get_value()),
            scroller,
            blocks: RefCell::new(Vec::new()),
            here: RefCell::new(None),
            last: RefCell::new(Vec::new()),
            drawing: Cell::new(0),
            putting: Cell::new(0),
            drawn: Cell::new(0),
            holding: Cell::new(false),
            composing: Cell::new(false),
            late: Cell::new(false),
            waiting: Cell::new(false),
            size: Cell::new((1.0, 1.0, 0.0)),
            high: Cell::new(0.0),
            stood: Cell::new(None),
            digits: Cell::new(0),
            widest: Cell::new(0),
        }
    }

    // Drawing.

    fn draw(self: &Rc<Self>) {
        let drawing = self.drawing.get().wrapping_add(1);
        self.drawing.set(drawing);
        self.drawn.set(self.file.turn.get_untracked());
        self.file.take_moves();
        self.painter.reset();
        self.scroller.set_text_content(None);
        *self.here.borrow_mut() = None;
        if self.file.state.get_untracked() != State::Ready {
            self.blocks.borrow_mut().clear();
            return;
        }
        let count = self.file.text.with_value(|text| text.lines().len());
        let blocks: Vec<Block> = (0..count)
            .step_by(BLOCK)
            .map(|first| Block::new(first, BLOCK.min(count - first)))
            .collect();
        let all = document().create_document_fragment();
        for block in &blocks {
            let _ = all.append_child(&block.element);
        }
        *self.blocks.borrow_mut() = blocks;
        self.guess();
        let _ = self.scroller.append_child(&all);
        self.mark();
        self.mark_last();
        self.clone().fill_rest(drawing, 0);
    }

    /// Says how high each block will be, for as long as the browser hasn't laid it out.
    fn guess(&self) {
        let blocks = self.blocks.borrow();
        let Some(last) = blocks.last() else { return };
        self.measure();
        self.count(last.first + last.count);
        self.file.text.with_value(|text| {
            let widest = text.lines().iter().map(|line| units(&line.text)).max();
            self.widest.set(widest.unwrap_or_default());
        });
        let widest = self.widest.get().to_string();
        let _ = self.scroller.style().set_property("--widest", &widest);
        self.expect(&blocks);
    }

    /// The numbers take as much room as the last one needs.
    pub(super) fn count(&self, lines: usize) {
        let digits = lines.to_string().len().max(2);
        if self.digits.replace(digits) != digits {
            let style = self.scroller.style();
            let _ = style.set_property("--digits", &digits.to_string());
        }
    }

    /// How much room the line numbers take.
    pub(super) fn numbers(&self) -> f64 {
        (self.digits.get() + 2) as f64 * self.size.get().0
    }

    pub(super) fn expect(&self, blocks: &[Block]) {
        let (letter, height, width) = self.size.get();
        let room = width / letter - self.digits.get() as f64 - 3.0;
        let room = room.max(10.0) as usize;
        let wraps = self.scroller.has_attribute("data-wrap");
        self.file.text.with_value(|text| {
            for block in blocks {
                let lines = &text.lines()[block.first..block.first + block.count];
                let rows: usize = if wraps {
                    let rows = |line: &super::text::Line| units(&line.text).div_ceil(room).max(1);
                    lines.iter().map(rows).sum()
                } else {
                    lines.len()
                };
                let high = format!("auto {:.1}px", rows as f64 * height);
                let style = block.element.style();
                let _ = style.set_property("contain-intrinsic-block-size", &high);
            }
        });
    }

    /// All at once, because each look after a change costs a layout.
    fn measure(&self) {
        const MANY: usize = 100;
        let probe = new("div", "w-work-probe");
        probe.set_text_content(Some(&"0".repeat(MANY)));
        let _ = self.scroller.append_child(&probe);
        let letter = f64::from(probe.offset_width()) / MANY as f64;
        let height = f64::from(probe.offset_height());
        let width = f64::from(self.scroller.client_width());
        self.size.set((letter.max(1.0), height.max(1.0), width));
        probe.remove();
    }

    fn fill(&self, block: &Block) {
        if block.filled.replace(true) {
            return;
        }
        let row = new("div", "w-work-line");
        let rows = document().create_document_fragment();
        self.file.text.with_value(|text| {
            for line in &text.lines()[block.first..block.first + block.count] {
                let Ok(row) = row.clone_node() else { continue };
                write(row.unchecked_ref(), line);
                let _ = rows.append_child(&row);
            }
        });
        let _ = block.element.append_child(&rows);
        self.painter.block(&block.element);
    }

    /// Blocks out of sight are filled too, so that the browser's own search and screen
    /// readers know every line. That can wait for a quiet moment in each frame.
    fn fill_rest(self: Rc<Self>, drawing: u32, from: usize) {
        request_animation_frame(move || {
            if self.drawing.get() != drawing {
                return;
            }
            let start = now();
            let mut at = from;
            {
                let blocks = self.blocks.borrow();
                while at < blocks.len() && now() - start < SLICE_MS {
                    self.fill(&blocks[at]);
                    at += 1;
                }
                if at == blocks.len() {
                    return;
                }
            }
            self.fill_rest(drawing, at);
        });
    }

    /// The row of a line, filled by now.
    pub(super) fn row(&self, line: usize) -> Option<Element> {
        let blocks = self.blocks.borrow();
        let at = blocks.partition_point(|block| block.first + block.count <= line);
        let block = blocks.get(at)?;
        self.fill(block);
        block
            .element
            .children()
            .item(u32::try_from(line - block.first).ok()?)
    }

    pub(super) fn mark(&self) {
        let span = self.file.span.get_untracked();
        if self.is_all() && span != self.everything() {
            let _ = self.scroller.remove_attribute("data-all");
        }
        let row = self.row(span.head.line);
        let mut here = self.here.borrow_mut();
        if *here != row {
            if let Some(row) = here.take() {
                let _ = row.remove_attribute("data-here");
            }
            if let Some(row) = &row {
                let _ = row.set_attribute("data-here", "");
            }
            *here = row;
        }
    }

    fn mark_last(&self) {
        for row in self.last.take() {
            let _ = row.remove_attribute("data-last");
        }
        let marked = self.file.draft.marked.get_untracked();
        let lines = marked.map(|found| found.lines).unwrap_or_default();
        let rows: Vec<_> = lines.iter().filter_map(|line| self.row(*line)).collect();
        for row in &rows {
            let _ = row.set_attribute("data-last", "");
        }
        self.last.replace(rows);
    }

    // Where the view stands.

    /// The view's rectangle, and by how much the world is zoomed.
    pub(super) fn seen(&self) -> Option<(DomRect, f64)> {
        let rect = self.scroller.get_bounding_client_rect();
        let width = f64::from(self.scroller.offset_width());
        (width > 0.0 && rect.width() > 0.0).then(|| {
            let scale = rect.width() / width;
            (rect, scale)
        })
    }

    /// Goes to the line that was at the top, or brings the caret to the middle.
    pub(super) fn put(self: &Rc<Self>) {
        let putting = self.putting.get().wrapping_add(1);
        self.putting.set(putting);
        self.holding.set(true);
        self.place();
        self.clone().put_again(putting, SETTLING);
    }

    fn put_again(self: Rc<Self>, putting: u32, left: u8) {
        request_animation_frame(move || {
            // The person's own hand has taken over, or another line is wanted.
            if self.putting.get() != putting || !self.holding.get() {
                return;
            }
            self.place();
            if left > 1 {
                self.put_again(putting, left - 1);
            } else {
                self.holding.set(false);
                self.keep();
            }
        });
    }

    fn place(&self) {
        let top = self.file.top.get_value();
        let head = self.file.span.get_untracked().head;
        let line = top.map_or(head.line, |top| top.line);
        self.lay_out_around(line);
        let Some(row) = self.row(line) else { return };
        let Some((view, scale)) = self.seen() else {
            return;
        };
        let (mut left, down) = (self.left(), self.down());
        let down = match top {
            Some(top) => {
                left = top.left;
                down + (row.get_bounding_client_rect().top() - view.top()) / scale + top.hidden
            }
            None => {
                let letter = letter_at(&row, head.at);
                let middle = |rect: &DomRect| rect.top() + rect.height() / 2.0;
                if !self.scroller.has_attribute("data-wrap") {
                    let from = (letter.left() - view.left()) / scale;
                    let width = view.width() / scale;
                    // The first eighth holds the line numbers.
                    if from < width / 8.0 || from > width * 0.9 {
                        left = (left + from - width / 3.0).max(0.0);
                    }
                }
                down + (middle(&letter) - middle(&view)) / scale
            }
        };
        self.scroller.scroll_to_with_x_and_y(left, down);
    }

    /// Lays out the blocks around a line at once, so that their real height counts.
    fn lay_out_around(&self, line: usize) {
        let blocks = self.blocks.borrow();
        let at = blocks.partition_point(|block| block.first + block.count <= line);
        for (index, block) in blocks.iter().enumerate() {
            let is_near = index.abs_diff(at) <= 1;
            if is_near {
                self.fill(block);
            }
            if is_near != block.element.has_attribute("data-near") {
                let _ = block.element.toggle_attribute("data-near");
            }
        }
    }

    /// Remembers the line at the top.
    fn keep(&self) {
        let Some((view, scale)) = self.seen() else {
            return;
        };
        let edge = view.top() + 0.5;
        let blocks = self.blocks.borrow();
        let above = |element: &Element| element.get_bounding_client_rect().top() <= edge;
        let at = blocks.partition_point(|block| above(&block.element));
        let Some(block) = blocks.get(at.saturating_sub(1)) else {
            return;
        };
        self.fill(block);
        let rows = block.element.children();
        let row = |at: usize| rows.item(at as u32);
        let (mut from, mut to) = (0, block.count);
        while from < to {
            let middle = (from + to) / 2;
            if row(middle).is_some_and(|row| above(&row)) {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        let at = from.saturating_sub(1);
        let Some(row) = row(at) else { return };
        let hidden = (view.top() - row.get_bounding_client_rect().top()) / scale;
        self.file.top.set_value(Some(Top {
            line: block.first + at,
            hidden: hidden.max(0.0),
            left: self.left(),
        }));
        self.stood.set(self.caret_below());
    }

    fn caret_below(&self) -> Option<f64> {
        let head = self.file.span.get_untracked().head;
        let (view, scale) = self.seen()?;
        let in_sight = |rect: &DomRect| rect.bottom() > view.top() && rect.top() < view.bottom();
        let row = self.row(head.line)?;
        // Most of the time the caret is far away, and its letter would cost a layout there.
        row.parent_element()
            .filter(|block| in_sight(&block.get_bounding_client_rect()))?;
        let letter = Some(letter_at(&row, head.at)).filter(in_sight)?;
        Some((letter.top() - view.top()) / scale)
    }

    /// The lines break elsewhere now. The one with the caret stays where it is, or else the
    /// one at the top.
    fn break_anew(&self) {
        self.guess();
        let head = self.file.span.get_untracked().head;
        let Some(((stood, row), (_, scale))) =
            self.stood.get().zip(self.row(head.line)).zip(self.seen())
        else {
            return;
        };
        let letter = letter_at(&row, head.at);
        let within = (letter.top() - row.get_bounding_client_rect().top()) / scale;
        let most = self.high.get() - letter.height() / scale;
        self.file.top.set_value(Some(Top {
            line: head.line,
            hidden: within - stood.min(most),
            left: self.left(),
        }));
    }

    pub(super) fn scrolled(self: &Rc<Self>) {
        if self.holding.get() || self.waiting.replace(true) {
            return;
        }
        let sheet = self.clone();
        request_animation_frame(move || {
            sheet.waiting.set(false);
            sheet.fill_in_sight();
            if !sheet.holding.get() {
                sheet.keep();
            }
        });
    }

    /// Someone can scroll faster than the blocks are filled.
    fn fill_in_sight(&self) {
        let Some((view, _)) = self.seen() else { return };
        let blocks = self.blocks.borrow();
        let rect = |block: &Block| block.element.get_bounding_client_rect();
        let from = blocks.partition_point(|block| rect(block).bottom() < view.top());
        for block in &blocks[from..] {
            if rect(block).top() > view.bottom() {
                break;
            }
            self.fill(block);
        }
    }

    /// A sentence below the lines takes some of their height, and the caret stays in sight.
    fn resized(self: &Rc<Self>) {
        let width = f64::from(self.scroller.client_width());
        let was = self.high.replace(f64::from(self.scroller.client_height()));
        if self.size.get().2 != width {
            self.break_anew();
            self.put();
        } else if self.has_focus() && self.high.get() < was && self.had_caret(was) {
            self.reveal();
        }
    }

    /// Whether the caret was in sight when the view was so high.
    fn had_caret(&self, high: f64) -> bool {
        let head = self.file.span.get_untracked().head;
        let letter = self.row(head.line).map(|row| letter_at(&row, head.at));
        letter
            .zip(self.seen())
            .is_some_and(|(letter, (view, scale))| {
                letter.bottom() > view.top() && letter.top() < view.top() + high * scale
            })
    }

    /// Fractions of a pixel count too, or a line would creep with every way back.
    fn down(&self) -> f64 {
        number(&self.scroller, "scrollTop")
    }

    pub(super) fn left(&self) -> f64 {
        number(&self.scroller, "scrollLeft")
    }

    // The selection.

    pub(super) fn has_focus(&self) -> bool {
        document()
            .active_element()
            .is_some_and(|active| active == *self.scroller)
    }

    pub(super) fn spot(&self, node: &Node, offset: u32) -> Option<Spot> {
        let blocks = self.blocks.borrow();
        let last = |block: &Block| block.first + block.count - 1;
        let end = |line| {
            let at = self.file.text.with_value(|text| units(text.line(line)));
            Spot::new(line, at)
        };
        let offset = offset as usize;
        if *node == **self.scroller {
            return match blocks.get(offset) {
                Some(block) => Some(Spot::new(block.first, 0)),
                None => blocks.last().map(|block| end(last(block))),
            };
        }
        let mut row = node.clone();
        loop {
            let parent = row.parent_node()?;
            if parent == **self.scroller {
                // A block itself.
                let block = blocks.iter().find(|block| **block.element == row)?;
                return Some(if offset < block.count {
                    Spot::new(block.first + offset, 0)
                } else {
                    end(last(block))
                });
            }
            if let Some(block) = blocks.iter().find(|block| **block.element == parent) {
                let mut line = block.first;
                let mut before = row.previous_sibling();
                while let Some(sibling) = before {
                    line += 1;
                    before = sibling.previous_sibling();
                }
                let at = if node.node_type() == Node::TEXT_NODE
                    && row.first_child().as_ref() == Some(node)
                {
                    offset
                } else {
                    // An element offset counts children, not letters. Only the
                    // original text (not a marker's label) belongs to the range.
                    let prefix = document().create_range().ok()?;
                    prefix.set_start(&row, 0).ok()?;
                    prefix.set_end(node, offset as u32).ok()?;
                    prefix.to_string().length() as usize
                };
                return Some(Spot::new(line, at));
            }
            row = parent;
        }
    }

    pub(super) fn read_selection(&self) {
        if self.composing.get() {
            return;
        }
        let Ok(Some(selection)) = document().get_selection() else {
            return;
        };
        let (Some(anchor), Some(head)) = (selection.anchor_node(), selection.focus_node()) else {
            return;
        };
        if !(self.scroller.contains(Some(&anchor)) && self.scroller.contains(Some(&head))) {
            return;
        }
        let anchor = self.spot(&anchor, selection.anchor_offset());
        let head = self.spot(&head, selection.focus_offset());
        if let (Some(anchor), Some(head)) = (anchor, head) {
            let span = Span { anchor, head };
            if self.file.span.get_untracked() != span && !self.is_all() {
                self.file.span.set(span);
            }
        }
    }

    pub(super) fn everything(&self) -> Span {
        Span {
            anchor: Spot::default(),
            head: self.file.text.with_value(Text::end),
        }
    }

    /// Everything is selected. That shows by itself, because a selection makes the browser
    /// lay out every block, which takes seconds for a long file.
    pub(super) fn is_all(&self) -> bool {
        self.scroller.has_attribute("data-all")
    }

    pub(super) fn select_all(&self) {
        let _ = self.scroller.set_attribute("data-all", "");
        self.show_selection();
        self.file.span.set(self.everything());
    }

    fn touched(&self) {
        self.holding.set(false);
        if self.is_all() {
            self.file.span.set(Span::default());
            self.mark();
        }
    }

    pub(super) fn show_selection(&self) {
        let Ok(Some(selection)) = document().get_selection() else {
            return;
        };
        if self.is_all() {
            let _ = selection.collapse(Some(&self.scroller));
            return;
        }
        let span = self.file.span.get_untracked();
        let point = |spot: Spot| {
            let row = self.row(spot.line)?;
            let (piece, index, at) = piece_at(&row, spot.at)?;
            Some(if piece.node_type() == Node::TEXT_NODE {
                (piece, at)
            } else {
                // The caret goes beside a marker, never inside it.
                (row.into(), index + u32::from(at != 0))
            })
        };
        if let (Some(anchor), Some(head)) = (point(span.anchor), point(span.head)) {
            let _ = selection.set_base_and_extent(&anchor.0, anchor.1, &head.0, head.1);
        }
    }

    // Keys.

    fn press(self: &Rc<Self>, event: &KeyboardEvent) {
        self.holding.set(false);
        // The browser tells about a new selection only later, and a key can come before that.
        self.read_selection();
        if self.takes(event) {
            event.prevent_default();
            return;
        }
        let ctrl = event.ctrl_key() || event.meta_key();
        let text = self.file.text;
        let (first, last) = (Spot::default(), text.with_value(Text::end));
        let span = self.file.span.get_untracked();
        let to = match (event.key().as_str(), ctrl, event.alt_key()) {
            ("a" | "A", true, false) => {
                event.prevent_default();
                return self.select_all();
            }
            ("Home", true, false) => first,
            ("End", true, false) => last,
            ("PageDown", false, true) => stride(span.head, STRIDE, last),
            ("PageUp", false, true) => stride(span.head, -STRIDE, last),
            ("ArrowLeft" | "ArrowUp" | "Home" | "PageUp", ..) if self.is_all() => first,
            ("ArrowRight" | "ArrowDown" | "End" | "PageDown", ..) if self.is_all() => last,
            // The browser would stop where a long line wraps.
            ("Home", false, false) => Spot::new(span.head.line, 0),
            ("End", false, false) => {
                let long = text.with_value(|text| units(text.line(span.head.line)));
                Spot::new(span.head.line, long)
            }
            _ => return,
        };
        event.prevent_default();
        let is_here = to.line == span.head.line && !self.is_all();
        let anchor = if event.shift_key() { span.anchor } else { to };
        self.file.span.set(Span { anchor, head: to });
        self.mark();
        if is_here {
            self.show_selection();
            self.reveal();
            self.scrolled();
        } else {
            self.file.top.set_value(None);
            self.put();
            self.show_selection();
        }
    }
}

fn stride(from: Spot, by: isize, last: Spot) -> Spot {
    Spot::new(from.line.saturating_add_signed(by).min(last.line), 0)
}

pub(super) fn new(tag: &str, class: &str) -> HtmlElement {
    let element = document()
        .create_element(tag)
        .expect("The browser knows this element");
    if !class.is_empty() {
        element.set_class_name(class);
    }
    element.unchecked_into()
}

/// Only marked rows need more than one node. Keep the character itself in
/// the text and let CSS draw its name. The browser steps over it as one unit.
pub(super) fn write_marked(row: &Element, text: &str) -> bool {
    let mut pieces = None;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        let Some(name) = syntax::invisible(c) else {
            continue;
        };
        let pieces = pieces.get_or_insert_with(|| document().create_document_fragment());
        if start < at {
            pieces
                .append_with_str_1(&text[start..at])
                .expect("Text belongs in the line");
        }
        let mark = new("bdi", "");
        mark.set_dir("ltr");
        mark.set_content_editable("false");
        mark.set_attribute("data-codepoint", &name)
            .expect("A codepoint name is a valid attribute");
        start = at + c.len_utf8();
        mark.set_text_content(Some(&text[at..start]));
        pieces
            .append_child(&mark)
            .expect("A mark belongs in the line");
    }
    let Some(pieces) = pieces else { return false };
    if start < text.len() {
        pieces
            .append_with_str_1(&text[start..])
            .expect("Text belongs in the line");
    }
    row.replace_children_with_node_1(&pieces);
    true
}

/// The child containing the next letter, its index and the UTF-16 offset in it.
/// At the end of the line, stay on the last child.
fn piece_at(row: &Element, at: usize) -> Option<(Node, u32, u32)> {
    let mut piece = row.first_child()?;
    let mut index = 0;
    let mut at = at as u32;
    while let Some(next) = piece.next_sibling() {
        let length = match piece.dyn_ref::<web_sys::Text>() {
            Some(text) => text.length(),
            None => units(&piece.text_content()?) as u32,
        };
        if at < length {
            break;
        }
        at -= length;
        piece = next;
        index += 1;
    }
    Some((piece, index, at))
}

/// Where a letter stands. The row itself, if it has none.
pub(super) fn letter_at(row: &Element, at: usize) -> DomRect {
    let letter = || {
        let (piece, _, at) = piece_at(row, at)?;
        if let Some(mark) = piece.dyn_ref::<Element>() {
            return mark
                .has_attribute("data-codepoint")
                .then(|| mark.get_bounding_client_rect());
        }
        let long = piece.dyn_ref::<web_sys::Text>()?.length();
        let range = document().create_range().ok()?;
        range
            .set_start(&piece, at.min(long.saturating_sub(1)))
            .ok()?;
        range.set_end(&piece, (at + 1).min(long)).ok()?;
        Some(range.get_bounding_client_rect()).filter(|rect| rect.height() > 0.0)
    };
    letter().unwrap_or_else(|| row.get_bounding_client_rect())
}

fn number(element: &HtmlElement, name: &str) -> f64 {
    js_sys::Reflect::get(element, &JsValue::from_str(name))
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or_default()
}

fn now() -> f64 {
    window().performance().map_or(0.0, |clock| clock.now())
}
