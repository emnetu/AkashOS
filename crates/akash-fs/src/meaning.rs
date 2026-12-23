//! Meaning as a direction: texts that mean similar things point roughly the same way.
//! The model ships inside the binary and never touches the network.

use std::sync::OnceLock;

use model2vec_rs::model::{StaticModel, StaticTokenizer};

use crate::{FsError, Result};

const WIDTH: usize = 256;

/// Of length [`ONE`], or all zeros for what says nothing. Whole numbers, because
/// comparing thousands of these mostly means waiting for memory.
pub(crate) type Direction = [i16; WIDTH];

pub(crate) const NOWHERE: Direction = [0; WIDTH];
const ONE: f32 = 16_384.0;

pub(crate) struct Meaning {
    model: &'static StaticModel,
    tokenizer: StaticTokenizer,
}

impl Meaning {
    pub fn load() -> Result<Self> {
        static MODEL: OnceLock<std::result::Result<StaticModel, String>> = OnceLock::new();
        let model = MODEL.get_or_init(|| {
            let model = StaticModel::from_bytes(
                include_bytes!("../model/tokenizer.json"),
                include_bytes!("../model/model.safetensors"),
                include_bytes!("../model/config.json"),
                Some(true),
            )
            .map_err(|e| format!("{e:#}"))?;
            match model.dim() {
                WIDTH => Ok(model),
                other => Err(format!("expected {WIDTH} dimensions, found {other}")),
            }
        });
        match model {
            Ok(model) => Ok(Self {
                model,
                tokenizer: model.tokenizer(),
            }),
            Err(e) => Err(FsError::Store(format!("embedding model: {e}"))),
        }
    }

    pub fn of(&self, text: &str) -> Direction {
        let direction = self.model.encode_single(text);
        direction.as_array().map_or(NOWHERE, toward)
    }

    /// What one word means. Nothing for noise, which the model can only read in crumbs.
    pub fn of_word(&self, word: &str) -> Option<Direction> {
        let parts = self.tokenizer.tokenize(word, None).len();
        let makes_sense = parts == 1 || (parts > 1 && word.chars().count() >= 4 * parts);
        makes_sense.then(|| self.of(word))
    }

    /// Whether this is an ordinary word rather than a name, a slip or noise.
    pub fn is_ordinary(&self, word: &str) -> bool {
        self.tokenizer.tokenize(word, None).len() == 1
    }

    /// One direction per text, computed on all cores.
    pub fn of_all(&self, texts: &[String]) -> Vec<Direction> {
        let directions = self.model.encode_flat(texts);
        directions.as_chunks().0.iter().map(toward).collect()
    }
}

/// The direction in which something points, however long it is.
pub(crate) fn toward(point: &[f32; WIDTH]) -> Direction {
    let length = point.iter().map(|part| part * part).sum::<f32>().sqrt();
    if length < 1e-3 {
        return NOWHERE;
    }
    point.map(|part| (part / length * ONE).round() as i16)
}

/// From -1 to 1. In lanes, so that the processor multiplies eight numbers at a time.
pub(crate) fn closeness(a: &Direction, b: &Direction) -> f32 {
    let mut sums = [0i32; 16];
    for (a, b) in a.as_chunks::<16>().0.iter().zip(b.as_chunks::<16>().0) {
        for lane in 0..16 {
            sums[lane] += i32::from(a[lane]) * i32::from(b[lane]);
        }
    }
    sums.iter().sum::<i32>() as f32 / (ONE * ONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn related_words_point_the_same_way() {
        let meaning = Meaning::load().unwrap();
        let about = |text: &str| meaning.of(text);
        let request = about("how many guests are coming");
        let near = closeness(&request, &about("Final headcount for the evening"));
        let far = closeness(&request, &about("Brass hinges held up in customs"));
        assert!(near > far + 0.1, "near {near}, far {far}");
        assert!((closeness(&request, &request) - 1.0).abs() < 1e-3);
        assert_eq!(closeness(&request, &about("")), 0.0);
    }
}
