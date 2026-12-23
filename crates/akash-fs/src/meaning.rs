//! Meaning as a direction: texts that mean similar things point roughly the same way.
//! The model ships inside the binary and never touches the network.

use std::sync::OnceLock;

use model2vec_rs::model::{StaticModel, StaticTokenizer};

use crate::{FsError, Result};

const WIDTH: usize = 256;

/// Of length one, or all zeros for what says nothing.
pub(crate) type Direction = [f32; WIDTH];

pub(crate) const NOWHERE: Direction = [0.0; WIDTH];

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
        direction.try_into().unwrap_or(NOWHERE)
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
        self.model.encode_flat(texts).as_chunks().0.to_vec()
    }
}

/// From -1 to 1. In lanes, so that the processor compares eight numbers at a time.
pub(crate) fn closeness(a: &Direction, b: &Direction) -> f32 {
    let mut sums = [0.0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for lane in 0..8 {
            sums[lane] += a[lane] * b[lane];
        }
    }
    sums.iter().sum()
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
