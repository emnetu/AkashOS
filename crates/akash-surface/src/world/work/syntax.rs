//! Colour just what is in view. The editor keeps whole blocks for search and
//! selection; only blocks in sight need to have their individual rows watched.

mod highlight;
mod lex;

use std::{cell::RefCell, rc::Rc};

use js_sys::Array;
use leptos::logging::warn;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{Element, IntersectionObserver, IntersectionObserverEntry};

use highlight::{Colours, Marks};
use lex::Language;

/// The editor and comparisons name the same controls without changing the file.
pub(super) fn invisible(c: char) -> Option<String> {
    let hidden = matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}');
    (hidden || c.is_control() && !matches!(c, '\t' | '\n')).then(|| format!("U+{:04X}", c as u32))
}

pub(super) struct Painter(Option<Watch>);

struct Watch {
    observer: IntersectionObserver,
    _notify: Closure<dyn FnMut(Array, IntersectionObserver)>,
    visible: Rc<RefCell<Visible>>,
}

struct Visible {
    language: Language,
    colours: Rc<Colours>,
    blocks: Vec<Element>,
    rows: Vec<(Element, Marks)>,
}

pub(super) fn paint(path: &str) -> Painter {
    Painter(Language::of(path).and_then(Watch::new))
}

impl Watch {
    fn new(language: Language) -> Option<Self> {
        let Some(colours) = Colours::shared() else {
            warn!("This browser can't highlight code. Showing plain text.");
            return None;
        };
        let visible = Rc::new(RefCell::new(Visible {
            language,
            colours,
            blocks: Vec::new(),
            rows: Vec::new(),
        }));
        let view = visible.clone();
        let notify = Closure::new(move |entries: Array, observer: IntersectionObserver| {
            let mut view = view.borrow_mut();
            for entry in entries {
                let entry = entry.unchecked_into::<IntersectionObserverEntry>();
                let element = entry.target();
                let connected = element.is_connected();
                let here = entry.is_intersecting() && connected;
                if element.class_list().contains("w-work-block") {
                    view.block(&observer, &element, here);
                } else {
                    view.remove(&element);
                    if here {
                        view.draw(&element);
                    }
                }
                if !connected {
                    observer.unobserve(&element);
                }
            }
        });
        let Ok(observer) = IntersectionObserver::new(notify.as_ref().unchecked_ref()) else {
            warn!("This browser can't tell which lines are visible. Showing plain text.");
            return None;
        };
        Some(Self {
            observer,
            _notify: notify,
            visible,
        })
    }
}

impl Visible {
    fn block(&mut self, observer: &IntersectionObserver, block: &Element, here: bool) {
        if here {
            self.blocks.push(block.clone());
        } else {
            let Some(at) = self.blocks.iter().position(|b| b == block) else {
                return;
            };
            self.blocks.swap_remove(at);
            self.rows.retain(|(row, _)| !block.contains(Some(row)));
        }
        let lines = block.children();
        for i in 0..lines.length() {
            if let Some(row) = lines.item(i) {
                if here {
                    observer.observe(&row);
                } else {
                    observer.unobserve(&row);
                }
            }
        }
    }

    fn remove(&mut self, row: &Element) -> bool {
        if let Some(at) = self.rows.iter().position(|(line, _)| line == row) {
            self.rows.swap_remove(at);
            true
        } else {
            false
        }
    }

    fn draw(&mut self, row: &Element) {
        match self.colours.mark(self.language, row) {
            Ok(marks) => self.rows.push((row.clone(), marks)),
            Err(_) => warn!("The browser couldn't highlight this line."),
        }
    }
}

impl Painter {
    /// Just filled a block in the editor.
    pub fn block(&self, block: &Element) {
        if let Some(watch) = &self.0 {
            watch.observer.observe(block);
        }
    }

    /// A comparison line, or an editor row whose text has just changed.
    pub fn row(&self, row: &Element) {
        if let Some(watch) = &self.0 {
            let mut view = watch.visible.borrow_mut();
            if view.remove(row) {
                view.draw(row);
            } else {
                watch.observer.observe(row);
            }
        }
    }

    pub fn forget(&self, row: &Element) {
        if let Some(watch) = &self.0 {
            watch.observer.unobserve(row);
            watch.visible.borrow_mut().remove(row);
        }
    }

    pub fn reset(&self) {
        if let Some(watch) = &self.0 {
            watch.observer.disconnect();
            watch.observer.take_records();
            let mut view = watch.visible.borrow_mut();
            view.rows.clear();
            view.blocks.clear();
        }
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        self.reset();
    }
}
