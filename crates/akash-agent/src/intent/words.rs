//! Splits what people type into words, and tells when two words are close.

/// A word as typed, with the form used for matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    pub text: String,
    pub stem: String,
    /// "Kenji's", "today's".
    pub owner: bool,
    /// Capitalised where a sentence would not ask for it, so probably a name.
    pub proper: bool,
    /// The punctuation in front of it.
    pub gap: Gap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gap {
    Space,
    Comma,
    Stop,
}

fn fold(c: char) -> char {
    match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        '’' | '‘' | 'ʼ' | '`' => '\'',
        c => c,
    }
}

impl Word {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            stem: stem(text),
            owner: false,
            proper: false,
            gap: Gap::Space,
        }
    }
}

pub(crate) fn read(text: &str) -> Vec<Word> {
    let chars: Vec<char> = text.chars().collect();
    let shouting = !text.chars().any(char::is_lowercase);
    let mut words: Vec<Word> = vec![];
    let mut gap = Gap::Stop;
    let mut i = 0;
    while i < chars.len() {
        let c = fold(chars[i]);
        if !c.is_alphanumeric() {
            match c {
                ',' => gap = gap.max(Gap::Comma),
                '.' | '?' | '!' | ';' | ':' | '(' | ')' | '—' | '–' | '\n' => gap = Gap::Stop,
                '&' | '+' => words.push(Word::new("and")),
                _ => {}
            }
            i += 1;
            continue;
        }
        let start = i;
        let mut token = String::new();
        while i < chars.len() {
            let c = fold(chars[i]);
            let digits = i > start
                && chars[i - 1].is_ascii_digit()
                && chars.get(i + 1).is_some_and(char::is_ascii_digit);
            if c.is_alphanumeric() || c == '\'' || digits && matches!(c, '.' | ':') {
                token.extend(c.to_lowercase());
            } else if !(digits && c == ',') {
                break;
            }
            i += 1;
        }
        if token == "w" && chars.get(i) == Some(&'/') {
            token = "with".into();
        }
        if let Some((half, end)) = half_day(&token, &chars, i) {
            token.push_str(half);
            i = end;
        }
        let proper = chars[start].is_uppercase() && gap != Gap::Stop && !shouting;
        let first = words.len();
        push(&token, &mut words);
        if let Some(word) = words.get_mut(first) {
            word.gap = gap;
            word.proper = proper && word.text != "i";
        }
        gap = Gap::Space;
    }
    words
}

/// The words of a request, where an address is one word.
pub(crate) fn request(text: &str) -> Vec<Word> {
    let mut words = read(text);
    for piece in text.split_whitespace().filter(|piece| piece.contains('@')) {
        let address = piece.trim_matches(|c: char| !c.is_alphanumeric());
        let parts = read(address);
        let said = |at: &[Word]| at.iter().zip(&parts).all(|(a, b)| a.text == b.text);
        if address.contains('@')
            && let Some(at) = words.windows(parts.len().max(1)).position(said)
        {
            let whole = Word {
                text: address.to_lowercase(),
                stem: address.to_lowercase(),
                proper: true,
                ..words[at].clone()
            };
            words.splice(at..at + parts.len(), [whole]);
        }
    }
    words
}

/// The "a.m." after a clock time, and where it ends: "3 a.m." reads as "3am".
fn half_day(token: &str, chars: &[char], from: usize) -> Option<(&'static str, usize)> {
    if !token.starts_with(|c: char| c.is_ascii_digit()) || token.ends_with(char::is_alphabetic) {
        return None;
    }
    let letters: Vec<(usize, char)> = (from..chars.len().min(from + 5))
        .map(|i| (i, chars[i].to_ascii_lowercase()))
        .filter(|(_, c)| !matches!(c, ' ' | '.'))
        .take(2)
        .collect();
    let [(_, half @ ('a' | 'p')), (end, 'm')] = letters.as_slice() else {
        return None;
    };
    let whole = chars.get(end + 1).is_none_or(|c| !c.is_alphanumeric());
    whole.then_some((if *half == 'a' { "am" } else { "pm" }, end + 1))
}

impl Gap {
    fn max(self, other: Self) -> Self {
        if self == Gap::Stop { self } else { other }
    }
}

/// Undoes contractions, with or without the apostrophe, and tells "what's" from "Dad's".
fn push(token: &str, words: &mut Vec<Word>) {
    const ASKING: &[&str] = &[
        "what", "who", "where", "when", "why", "how", "that", "there", "here", "it", "he", "she",
    ];
    const NEGATED: &[&str] = &[
        "do", "does", "did", "is", "are", "was", "were", "have", "has", "had", "could", "should",
        "would", "must", "need",
    ];
    let mut add = |parts: &[&str]| words.extend(parts.iter().map(|p| Word::new(p)));
    let (head, tail) = match token.split_once('\'') {
        Some((head, tail)) => (head, tail.trim_matches('\'')),
        None => match token {
            "cant" | "cannot" => return add(&["can", "not"]),
            "wont" => return add(&["will", "not"]),
            "im" => return add(&["i", "am"]),
            "ive" => return add(&["i", "have"]),
            "lets" => return add(&["let"]),
            "gimme" => return add(&["give", "me"]),
            "lemme" => return add(&["let", "me"]),
            _ => {
                if let Some(head) = token.strip_suffix("nt")
                    && NEGATED.contains(&head)
                {
                    return add(&[head, "not"]);
                }
                match token.strip_suffix('s') {
                    // "Its" is a word of its own.
                    Some(head) if ASKING.contains(&head) && head != "it" => (head, "s"),
                    _ => return add(&[token]),
                }
            }
        },
    };
    match tail {
        "s" if head == "let" => add(&["let"]),
        "s" if ASKING.contains(&head) => add(&[head, "is"]),
        "t" => match head {
            "can" => add(&["can", "not"]),
            "won" => add(&["will", "not"]),
            _ => add(&[head.strip_suffix('n').unwrap_or(head), "not"]),
        },
        "re" => add(&[head, "are"]),
        "ve" => add(&[head, "have"]),
        "ll" => add(&[head, "will"]),
        "m" => add(&[head, "am"]),
        "d" => add(&[head, "would"]),
        _ => {
            add(&[head]);
            if let Some(word) = words.last_mut() {
                word.owner = matches!(tail, "s" | "") && ASKING.iter().all(|a| *a != head);
            }
        }
    }
}

const IRREGULAR: &[(&str, &str)] = &[
    ("sent", "send"),
    ("wrote", "write"),
    ("written", "write"),
    ("slept", "sleep"),
    ("met", "meet"),
    ("paid", "pay"),
    ("said", "say"),
    ("told", "tell"),
    ("made", "make"),
    ("got", "get"),
    ("gotten", "get"),
    ("took", "take"),
    ("taken", "take"),
    ("flew", "fly"),
    ("bought", "buy"),
    ("kept", "keep"),
    ("spent", "spend"),
    ("spoke", "speak"),
    ("came", "come"),
    ("went", "go"),
    ("goes", "go"),
    ("dos", "do"),
    ("gone", "go"),
    ("heard", "hear"),
    ("held", "hold"),
    ("fell", "fall"),
    ("rose", "rise"),
    ("risen", "rise"),
    ("grew", "grow"),
    ("grown", "grow"),
    ("broke", "break"),
    ("broken", "break"),
    ("forgot", "forget"),
    ("forgotten", "forget"),
    ("drew", "draw"),
    ("drawn", "draw"),
    ("sold", "sell"),
    ("won", "win"),
    ("led", "lead"),
    ("lost", "lose"),
    ("gave", "give"),
    ("given", "give"),
    ("brought", "bring"),
    ("chose", "choose"),
    ("chosen", "choose"),
    ("using", "use"),
    ("rating", "rating"),
    ("ratings", "rating"),
    ("people", "person"),
    // Not a plan.
    ("plane", "airplane"),
    ("planes", "airplane"),
    ("children", "child"),
];

/// A light stem: plurals, -ing, -ed and a silent e. Both sides of every comparison go
/// through it, so it only has to be consistent, not correct.
pub(crate) fn stem(word: &str) -> String {
    let base = IRREGULAR.iter().find(|(form, _)| *form == word);
    let word = base.map_or(word, |(_, base)| base);
    if word == "rating"
        || !word.is_ascii()
        || word.len() < 4
        || word.bytes().any(|b| b.is_ascii_digit())
    {
        return word.into();
    }
    let mut w = singular(word);
    // "His seventieth" is when he turns seventy.
    if let Some(tens) = w.strip_suffix("ieth") {
        return format!("{tens}y");
    }
    for suffix in ["ing", "ed"] {
        if let Some(rest) = w.strip_suffix(suffix)
            && rest.len() >= 3
            && !w.ends_with("eed")
            && groups(rest) > 0
        {
            w = mend(rest);
            break;
        }
    }
    // Dropping this e would make a theme match every mention of "them".
    if w.len() > 4 && w.ends_with('e') && !w.ends_with("ee") && w != "theme" {
        w.pop();
    }
    w
}

fn singular(word: &str) -> String {
    let cut = |n: usize| word[..word.len() - n].to_owned();
    if word.len() > 4 && (word.ends_with("ies") || word.ends_with("ied")) {
        return cut(3) + "y";
    }
    if ["sses", "shes", "ches", "xes", "zes"]
        .iter()
        .any(|end| word.ends_with(end))
    {
        return cut(2);
    }
    let kept = ["ss", "us", "is", "news", "lens", "canvas"];
    if word.ends_with('s') && !kept.iter().any(|end| word.ends_with(end)) {
        return cut(1);
    }
    word.into()
}

fn vowel(b: u8) -> bool {
    matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}

fn groups(word: &str) -> usize {
    let mut inside = false;
    word.bytes()
        .filter(|&b| {
            let starts = vowel(b) && !inside;
            inside = vowel(b);
            starts
        })
        .count()
}

/// "planning" was "plan", "writing" was "write", "visiting" was "visit".
fn mend(rest: &str) -> String {
    let b = rest.as_bytes();
    let n = b.len();
    if b[n - 1] == b[n - 2] && !matches!(b[n - 1], b'l' | b's' | b'z' | b'e' | b'o') {
        return rest[..n - 1].into();
    }
    let clipped =
        !vowel(b[n - 1]) && vowel(b[n - 2]) && !vowel(b[n - 3]) && !matches!(b[n - 1], b'w' | b'x');
    if clipped && groups(rest) == 1 {
        return format!("{rest}e");
    }
    rest.into()
}

/// How alike two stems are: 1 when equal, a little less when one grew out of the other,
/// as "reader" did from "read". Otherwise 0.
pub(crate) fn kin(a: &str, b: &str) -> f32 {
    const ENDINGS: &[&str] = &[
        "", "e", "y", "i", "er", "or", "eer", "ion", "tion", "ation", "ition", "ment", "al", "ial",
        "ity", "ness", "ful", "ist", "ian", "iv", "enc", "anc", "ent", "ant", "ic", "th", "abl",
        "ly", "ery", "ag", "ur",
    ];
    if a == b {
        return 1.0;
    }
    if matches!(
        (a, b),
        ("person", "personal") | ("personal", "person") | ("them", "theme") | ("theme", "them")
    ) {
        return 0.0;
    }
    let shared = a
        .char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map_or(a.len().min(b.len()), |((at, _), _)| at);
    if shared < 4 {
        return 0.0;
    }
    match (a.get(shared..), b.get(shared..)) {
        (Some(x), Some(y)) if ENDINGS.contains(&x) && ENDINGS.contains(&y) => 0.8,
        _ => 0.0,
    }
}

/// Whether `typed` looks like a slip of the finger for `word`: one mistake in a short
/// word, two in a long one. People rarely get the first letter wrong.
pub(crate) fn slip(typed: &str, word: &str) -> Option<usize> {
    let (first, second) = (typed.as_bytes(), word.as_bytes());
    let swapped =
        first.len() > 1 && second.len() > 1 && first[0] == second[1] && first[1] == second[0];
    if typed.len().abs_diff(word.len()) > 4 || first.first() != second.first() && !swapped {
        return None;
    }
    // "Ystrday", "clndr": in a hurry the vowels go first.
    let bones = |word: &str| -> (usize, Vec<char>) {
        let mut letters: Vec<char> = word.chars().collect();
        letters.dedup();
        let all = letters.len();
        letters.retain(|c| !"aeiou".contains(*c));
        (all - letters.len(), letters)
    };
    if typed.len() > 2 && typed.len() < word.len() {
        let ((few, a), (many, b)) = (bones(typed), bones(word));
        let brief = typed.len() > 3 || few == 0;
        if a == b && a.len() > 2 && brief && few < 2 && few < many {
            return Some(1);
        }
    }
    let (a, b): (Vec<char>, Vec<char>) = (typed.chars().collect(), word.chars().collect());
    let allowed = match a.len().min(b.len()) {
        0..=2 => return None,
        3..=7 => 1,
        _ => 2,
    };
    let swapped = a.len() > 1 && b.len() > 1 && a[0] == b[1] && a[1] == b[0];
    if a.len().abs_diff(b.len()) > allowed || a[0] != b[0] && !swapped {
        return None;
    }
    let mut rows = vec![(0..=b.len()).collect::<Vec<_>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            let mut cost = (rows[i - 1][j] + 1)
                .min(row[j - 1] + 1)
                .min(rows[i - 1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cost = cost.min(rows[i - 2][j - 2] + 1);
            }
            row.push(cost);
        }
        rows.push(row);
    }
    let distance = rows[a.len()][b.len()];
    // Changing one letter of a short word makes another word. "Taks" is a slip, "tank" is not.
    let short = a.len() == b.len() && a.len() <= 4;
    let tiny = a.len().min(b.len()) == 3 && a.len() != b.len();
    (distance <= allowed && !tiny && (!short || anagram(&a, &b))).then_some(distance)
}

/// Whether `typed` could still become `word`, with a slip or two on the way.
pub(crate) fn slipping(typed: &str, word: &str) -> bool {
    fn follows(typed: &[u8], word: &[u8], slips: usize) -> bool {
        let (Some(t), Some(w)) = (typed.first(), word.first()) else {
            return typed.is_empty();
        };
        if t == w && follows(&typed[1..], &word[1..], slips) {
            return true;
        }
        if slips == 0 {
            return false;
        }
        let swapped = typed.len() > 1 && word.len() > 1 && typed[1] == *w && word[1] == *t;
        follows(&typed[1..], &word[1..], slips - 1)
            || follows(&typed[1..], word, slips - 1)
            || follows(typed, &word[1..], slips - 1)
            || swapped && follows(&typed[2..], &word[2..], slips - 1)
    }
    let (typed, word) = (typed.as_bytes(), word.as_bytes());
    let slips = if typed.len() < 7 { 1 } else { 2 };
    word.len() > 4 && typed.first() == word.first() && follows(&typed[1..], &word[1..], slips)
}

fn anagram(a: &[char], b: &[char]) -> bool {
    let sorted = |x: &[char]| {
        let mut x = x.to_vec();
        x.sort_unstable();
        x
    };
    sorted(a) == sorted(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<String> {
        read(text).into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn contractions_open_up_and_owners_stay_owners() {
        assert_eq!(
            texts("What’s Dad's plan? I haven't, whos in"),
            [
                "what", "is", "dad", "plan", "i", "have", "not", "who", "is", "in"
            ]
        );
        let words = read("Dad's owners' what's");
        assert!(words[0].owner && words[1].owner && !words[2].owner);
        assert_eq!(texts("w/ Zoë at 14:30, 1,200 & 7.5"), {
            ["with", "zoe", "at", "14:30", "1200", "and", "7.5"]
        });
    }

    #[test]
    fn clock_times_read_the_same_however_they_are_written() {
        for text in ["worse at 3 a.m.", "worse at 3am", "worse at 3 AM"] {
            assert_eq!(texts(text), ["worse", "at", "3am"]);
        }
        assert_eq!(texts("3 amber lamps"), ["3", "amber", "lamps"]);
    }

    #[test]
    fn forms_of_a_word_meet() {
        for (a, b) in [
            ("pictures", "picture"),
            ("replied", "replies"),
            ("scheduled", "scheduling"),
            ("wrote", "writing"),
            ("planning", "plan"),
            ("shipping", "shipped"),
            ("visiting", "visits"),
            ("ideas", "idea"),
            ("rated", "rates"),
            ("invoices", "invoice"),
        ] {
            assert_eq!(stem(a), stem(b), "{a} {b}");
        }
        for (a, b) in [
            ("read", "reader"),
            ("introduce", "introduction"),
            ("confirm", "confirmation"),
            ("deliver", "delivery"),
            ("watt", "wattage"),
        ] {
            assert_eq!(kin(&stem(a), &stem(b)), 0.8, "{a} {b}");
        }
        assert_eq!(kin("note", "not"), 0.0);
    }

    #[test]
    fn slips_are_forgiven_but_other_words_are_not() {
        for (typed, word) in [
            ("unraed", "unread"),
            ("teh", "the"),
            ("tommorow", "tomorrow"),
            ("calender", "calendar"),
            ("slep", "sleep"),
            ("ystrday", "yesterday"),
            ("msgs", "messages"),
        ] {
            assert!(slip(typed, word).is_some(), "{typed} {word}");
        }
        for (typed, word) in [
            ("weather", "leather"),
            ("cat", "car"),
            ("moon", "noor"),
            ("paris", "papers"),
        ] {
            assert!(slip(typed, word).is_none(), "{typed} {word}");
        }
    }
}
