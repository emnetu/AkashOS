//! One CSS highlight per colour in the window. Each row owns only its own ranges.

use std::rc::Rc;

use leptos::prelude::document;
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};
use web_sys::{Element, Range};

use super::{
    super::text::units,
    lex::{Language, Tone},
};

// These bindings in web-sys still require enabling unstable APIs for the whole build.
#[wasm_bindgen]
extern "C" {
    type HighlightRegistry;
    #[wasm_bindgen(thread_local_v2, js_namespace = CSS, js_name = highlights)]
    static REGISTRY: Option<HighlightRegistry>;
    #[wasm_bindgen(method)]
    fn set(this: &HighlightRegistry, name: &str, colour: &Highlight);

    #[derive(Clone)]
    type Highlight;
    #[wasm_bindgen(constructor, catch)]
    fn new() -> Result<Highlight, JsValue>;
    #[wasm_bindgen(method)]
    fn add(this: &Highlight, range: &Range);
    #[wasm_bindgen(method)]
    fn delete(this: &Highlight, range: &Range);
}

pub(super) struct Colours {
    comment: Highlight,
    string: Highlight,
    keyword: Highlight,
}

pub(super) struct Marks(Vec<(Highlight, Range)>);

impl Drop for Marks {
    fn drop(&mut self) {
        for (colour, range) in &self.0 {
            colour.delete(range);
        }
    }
}

impl Colours {
    pub fn shared() -> Option<Rc<Self>> {
        thread_local! {
            static COLOURS: Option<Rc<Colours>> = REGISTRY.with(|registry| {
                let registry = registry.as_ref()?;
                let colours = Colours {
                    comment: Highlight::new().ok()?,
                    string: Highlight::new().ok()?,
                    keyword: Highlight::new().ok()?,
                };
                registry.set("akash-comment", &colours.comment);
                registry.set("akash-string", &colours.string);
                registry.set("akash-keyword", &colours.keyword);
                Some(Rc::new(colours))
            });
        }
        COLOURS.with(Clone::clone)
    }

    /// A changed word can split a single string across several text nodes. Walk
    /// them in order without changing the text, its markup or the selection.
    pub fn mark(&self, language: Language, row: &Element) -> Result<Marks, JsValue> {
        const TEXT: u32 = 4;
        let document = document();
        let walk = document.create_tree_walker_with_what_to_show(row, TEXT)?;
        let mut line = String::new();
        let mut nodes = Vec::new();
        while let Some(node) = walk.next_node()? {
            if let Some(text) = node.node_value().filter(|s| !s.is_empty()) {
                nodes.push((line.len(), node));
                line.push_str(&text);
            }
        }
        // The scanner counts bytes in the whole line. A DOM range counts
        // UTF-16 units from the start of the particular node.
        let (mut index, mut last, mut offset) = (0, 0, 0);
        let mut point = |byte| {
            while let Some(&(start, _)) = nodes.get(index + 1)
                && start <= byte
            {
                index += 1;
                last = start;
                offset = 0;
            }
            offset += units(&line[last..byte]) as u32;
            last = byte;
            (&nodes[index].1, offset)
        };
        let mut marks = Marks(Vec::new());
        for (tone, span) in language.colours(&line) {
            let colour = match tone {
                Tone::Comment => &self.comment,
                Tone::String => &self.string,
                Tone::Keyword => &self.keyword,
            };
            let (from, start) = point(span.start);
            let (to, end) = point(span.end);
            let range = document.create_range()?;
            range.set_start(from, start)?;
            range.set_end(to, end)?;
            colour.add(&range);
            marks.0.push((colour.clone(), range));
        }
        Ok(marks)
    }
}
