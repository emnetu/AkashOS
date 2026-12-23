use crate::{CardDef, library};

/// Compare lowercase words, including typed prefixes and a single typing error.
pub fn word_score(input: &str, word: &str) -> f32 {
    if input == word {
        return 1.0;
    }
    if input.len() >= 3 && word.starts_with(input) {
        return 0.85;
    }
    if input.len() >= 4 && input.strip_suffix('s') == Some(word) {
        return 0.95;
    }
    if input.len() < 4 || word.len() < 4 || !input.is_ascii() || !word.is_ascii() {
        return 0.0;
    }
    let (a, b) = if input.len() < word.len() {
        (input.as_bytes(), word.as_bytes())
    } else {
        (word.as_bytes(), input.as_bytes())
    };
    if b.len() - a.len() > 1 {
        return 0.0;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let close = if a.len() != b.len() {
        a[i..] == b[i + 1..]
    } else {
        a[i + 1..] == b[i + 1..]
            || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
    };
    if close { 0.72 } else { 0.0 }
}

/// Fuzzy search over tags, names and purposes, best first.
pub fn search(request: &str) -> Vec<(&'static CardDef, f32)> {
    let request = request.to_lowercase();
    let words: Vec<_> = request
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| {
            s.len() >= 3
                && !matches!(
                    *s,
                    "the" | "and" | "for" | "show" | "what" | "that" | "with"
                )
        })
        .take(32)
        .collect();
    let mut results = vec![];
    for card in library() {
        let name = card.name.to_lowercase();
        let purpose = card.purpose.to_lowercase();
        let mut score = 0.0;
        for input in &words {
            let tags = card
                .tags
                .iter()
                .map(|w| word_score(input, w))
                .fold(0.0, f32::max);
            let prose = purpose
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() >= 4)
                .map(|w| word_score(input, w))
                .fold(0.0, f32::max);
            score += word_score(input, &name).max(0.95 * tags).max(0.5 * prose);
        }
        if score > 0.0 {
            results.push((card, score / words.len() as f32));
        }
    }
    results.sort_by(|a, b| b.1.total_cmp(&a.1));
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::CardKind;

    #[test]
    fn names_tags_and_purposes_match_while_typing() {
        for (query, kind) in [
            ("emial", CardKind::Email),
            ("SCHedu", CardKind::Agenda),
            ("my preorders graph", CardKind::Chart),
            ("presentatons", CardKind::File),
            ("deadlines", CardKind::Todo),
        ] {
            assert_eq!(search(query)[0].0.kind, kind, "{query}");
        }
        assert!(search("the zvxqx").is_empty());
    }
}
