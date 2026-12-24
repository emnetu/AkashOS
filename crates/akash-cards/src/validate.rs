use std::collections::BTreeSet;

use akash_proto::{
    CardKind, DrillTarget, Item, ItemBody, ItemId, MAX_SENTENCE, Person, Provenance, Sentence,
    Unit, VIEW_VERSION, ViewPlan, ViewSpec, Words,
};

use crate::{Fault, evidence, library, variant};

pub const MAX_CARDS: usize = 8;
pub const MAX_TITLE: usize = 80;
pub const MAX_REQUEST: usize = 512;
pub const MAX_WINDOW_DAYS: u16 = 366;

/// Characters that show nothing. They can hide a word from a check that a reader still sees.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

// Joiners, direction marks and emoji styles are allowed: family emoji, Persian and Arabic
// need them.
pub(crate) fn control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}')
        || invisible(c)
            && !matches!(c, '\u{61c}' | '\u{200c}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}')
}

/// Text as a reader takes it in: without what shows nothing or next to nothing, and with
/// every dot and wide letter as the plain one it stands for.
fn seen(text: &str) -> Vec<char> {
    let thin = |c: char| matches!(c, '\u{2006}' | '\u{2008}'..='\u{200a}' | '\u{202f}');
    let shows = |c: &char| !invisible(*c) && !thin(*c);
    let chars: Vec<char> = text.chars().filter(shows).collect();
    let latin = |at: Option<usize>| {
        let c = at.and_then(|at| chars.get(at));
        c.is_some_and(char::is_ascii_alphabetic)
    };
    let ends_like_a_site = |from: usize| {
        let word = chars[from..].iter().take_while(|c| c.is_alphanumeric());
        let word: Vec<&char> = word.collect();
        (2..=24).contains(&word.len()) && word.iter().all(|c| c.is_ascii_alphabetic())
    };
    let plain = |(at, c): (usize, &char)| match *c {
        '\u{ff0e}' | '\u{2024}' | '\u{fe52}' | '\u{a4f8}' | '\u{6d4}' | '\u{701}' | '\u{702}'
        | '\u{a60e}' | '\u{10a50}' => '.',
        // The Arabic zero is a dot. Between Latin letters it is not a number.
        '\u{660}' | '\u{6f0}' if latin(at.checked_sub(1)) || latin(Some(at + 1)) => '.',
        // The full stop of Chinese and Japanese has no space after it.
        '\u{3002}' | '\u{ff61}' if !ends_like_a_site(at + 1) => ' ',
        '\u{3002}' | '\u{ff61}' => '.',
        wide @ '\u{ff01}'..='\u{ff5e}' => char::from_u32(wide as u32 - 0xfee0).unwrap_or(wide),
        c => c,
    };
    let plain = chars.iter().enumerate().map(plain);
    plain.flat_map(char::to_lowercase).collect()
}

/// The words with a dot inside, other than numbers and the likes of "a.m." They read as
/// addresses whatever follows the dot: there are more endings than anyone can list.
fn dotted(text: &str) -> Vec<String> {
    let seen = seen(text);
    // A site can have a heart in its name, but no quotation mark.
    let picture = |c: char| c >= '\u{2190}' && !('\u{3000}'..='\u{303f}').contains(&c);
    let within = |c: &char| {
        c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | '+' | '%') || picture(*c)
    };
    let mut words = vec![];
    for run in seen.split(|c| !within(c)) {
        let run: String = run.iter().collect();
        for word in run.split("..").map(|w| w.trim_matches('.')) {
            let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
            // "Great news.🎉" ends with a full stop.
            let inside = |at: &usize| word[at + 1..].starts_with(char::is_alphanumeric);
            let dots = word.match_indices('.').map(|(at, _)| at);
            let dots: Vec<usize> = dots.filter(inside).collect();
            let number = dots.len() < 3
                && (dots.iter()).all(|at| {
                    digit(word[..*at].chars().next_back()) && digit(word[at + 1..].chars().next())
                });
            let initials = word.split('.').all(|part| part.chars().count() == 1);
            if !dots.is_empty() && !number && !initials {
                words.push(word.to_owned());
            }
        }
    }
    words
}

/// Everybody named on an item.
fn people(item: &Item) -> impl Iterator<Item = &Person> {
    let (one, more) = match &item.body {
        ItemBody::Email(mail) => (Some(&mail.from), mail.to.as_slice()),
        ItemBody::Event(event) => (None, event.people.as_slice()),
        ItemBody::File(file) => (file.author.as_ref(), &[][..]),
        _ => (None, &[][..]),
    };
    one.into_iter().chain(more)
}

/// The words with a dot inside that copy next to this item may use: the name of a file,
/// and the address of whoever wrote or takes part.
fn names(item: &Item) -> Vec<String> {
    let there = match &item.body {
        ItemBody::Email(mail) => std::slice::from_ref(&mail.from),
        ItemBody::Event(event) => event.people.as_slice(),
        _ => &[],
    };
    let addresses = there.iter().filter_map(|person| person.address.as_deref());
    let mut names: Vec<String> = addresses.flat_map(dotted).collect();
    names.retain(|word| word.contains('@'));
    if let ItemBody::File(file) = &item.body
        && !file.extension.is_empty()
    {
        let end = format!(".{}", file.extension.to_lowercase());
        let own = dotted(&item.title).into_iter();
        names.extend(own.filter(|word| word.ends_with(&end)));
    }
    names
}

/// One line of text, without markup or a link that says it is one.
fn one_line(text: &str, max: usize) -> bool {
    if text.len() > max.saturating_mul(4)
        || !text.chars().any(|c| !c.is_whitespace() && !invisible(c))
        || text.chars().count() > max
        || text.chars().any(control)
        || text.contains(['<', '>', '`'])
    {
        return false;
    }
    let seen: String = seen(text).into_iter().collect();
    let markers = [
        "//", "www.", "&#", "&lt;", "&gt;", "](", "][", "**", "__", "~~",
    ];
    let schemes = [
        "http",
        "https",
        "mailto",
        "tel",
        "file",
        "ftp",
        "javascript",
        "vbscript",
        "data",
        "blob",
    ];
    // "Data: 12 rows" is a sentence. "data:text" is not.
    let leads = |(at, _): (usize, &str)| {
        let before = &seen[..at];
        let word = before.rsplit(|c: char| !c.is_alphanumeric()).next();
        schemes.contains(&word.unwrap_or_default())
            && seen[at + 1..].starts_with(|c: char| !c.is_whitespace())
    };
    !markers.iter().any(|marker| seen.contains(marker))
        && !seen.trim_start().starts_with("# ")
        && !seen.match_indices(':').any(leads)
}

/// Generated copy is one line of plain text, never a navigation mechanism.
pub fn plain_text(text: &str, max: usize) -> bool {
    plain_text_about(text, max, [])
}

/// The same for copy that stands next to `items`, which may call them by their names.
pub fn plain_text_about<'a>(
    text: &str,
    max: usize,
    items: impl IntoIterator<Item = &'a Item>,
) -> bool {
    if !one_line(text, max) {
        return false;
    }
    let dotted = dotted(text);
    if dotted.is_empty() {
        return true;
    }
    let names: BTreeSet<String> = items.into_iter().flat_map(names).collect();
    dotted.iter().all(|word| names.contains(word))
}

/// What a person typed. It is their own, so it may name a site or a file, but it is one
/// line of plain text like any other.
pub fn typed_text(text: &str, max: usize) -> bool {
    one_line(text, max)
}

pub(crate) fn id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text != "."
        && text != ".."
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn media_path(path: &str) -> bool {
    path.len() <= 256 && path.split('/').all(id)
}

/// One line, without characters that show nothing or turn the text around. Empty when
/// nothing is left to see.
pub fn in_one_line(text: &str, most: usize) -> String {
    let spaced = text.chars().map(|c| {
        if c.is_whitespace() || c.is_control() {
            ' '
        } else {
            c
        }
    });
    let kept: String = spaced.filter(|c| !control(*c)).collect();
    let mut kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if kept.chars().all(|c| c.is_whitespace() || invisible(c)) {
        return String::new();
    }
    if kept.len() > most {
        let end = (0..=most).rev().find(|at| kept.is_char_boundary(*at));
        kept.truncate(end.unwrap_or_default());
        kept.push('…');
    }
    kept
}

/// A line of a file with its indentation, at most so many letters of it. What can't be seen in
/// it stands there as its number, because a computer reads it all the same.
pub fn as_it_stands(line: &str, most: usize) -> String {
    let mut kept = String::new();
    for c in line.trim_end().chars() {
        match c {
            '\t' => kept.push(c),
            c if control(c) => kept.push_str(&format!("U+{:04X}", c as u32)),
            c => kept.push(c),
        }
    }
    if let Some((end, _)) = kept.char_indices().nth(most) {
        kept.truncate(end);
        kept.push('…');
    }
    kept
}

const LONGEST_LINE: usize = 1000;
const LONGEST_NAME: usize = 200;

/// The same item, fit to be shown: a title, and names in one line each. Mail arrives with
/// hidden characters and without a subject, and is no less mail for that.
pub fn cleaned(mut item: Item) -> Item {
    let short = |text: &mut String| *text = in_one_line(text, 2 * LONGEST_LINE);
    let maybe = |text: &mut Option<String>| {
        *text = text
            .take()
            .map(|t| in_one_line(&t, 2 * LONGEST_LINE))
            .filter(|t| !t.is_empty());
    };
    let person = |person: &mut Person| {
        person.address = person.address.take().and_then(|address| {
            let shows = |c: &char| !c.is_whitespace() && !c.is_control() && !invisible(*c);
            let address: String = address.chars().filter(shows).take(254).collect();
            (!address.is_empty()).then_some(address)
        });
        maybe(&mut person.role);
        person.name = in_one_line(&person.name, LONGEST_NAME);
        if person.name.is_empty() {
            let unnamed = || "Someone without a name".to_owned();
            person.name = person.address.clone().unwrap_or_else(unnamed);
        }
    };
    item.title = in_one_line(&item.title, LONGEST_LINE);
    if item.title.is_empty() {
        let title = match &item.body {
            ItemBody::Email(_) => "No subject",
            _ => "Untitled",
        };
        item.title = title.into();
    }
    item.tags = (item.tags.iter())
        .map(|tag| in_one_line(tag, LONGEST_NAME))
        .filter(|tag| !tag.is_empty())
        .collect();
    item.links.retain(|link| id(link.to.as_str()));
    match &mut item.body {
        ItemBody::Email(mail) => {
            person(&mut mail.from);
            mail.to.iter_mut().for_each(person);
            short(&mut mail.gist);
        }
        ItemBody::Event(event) => {
            event.people.iter_mut().for_each(person);
            maybe(&mut event.place);
        }
        ItemBody::File(file) => {
            file.author.iter_mut().for_each(person);
            short(&mut file.summary);
            file.cover = file.cover.take().filter(|cover| media_path(cover));
        }
        ItemBody::Todo(todo) => maybe(&mut todo.project),
        ItemBody::Media(media) => {
            short(&mut media.caption);
            maybe(&mut media.album);
            maybe(&mut media.place);
        }
        ItemBody::Metric(metric) => maybe(&mut metric.story),
        ItemBody::Note(_) => {}
    }
    item
}

/// Source text is data, not generated copy. A real letter or note may contain
/// paragraphs, addresses and literal URLs. Only typed media paths are resources.
pub fn valid_item(item: &Item) -> bool {
    let named = |name: &str| {
        !name.trim().is_empty()
            && name.len() <= 1024
            && !name.chars().any(|c| c != '\t' && control(c))
    };
    if !id(item.id.as_str())
        || !named(&item.title)
        || !people(item).all(|person| named(&person.name))
        || item.links.iter().any(|link| !id(link.to.as_str()))
    {
        return false;
    }
    match &item.body {
        ItemBody::Metric(metric) => {
            metric.step_ms > 0
                && !metric.points.is_empty()
                && metric.points.iter().all(|p| p.value.is_finite())
                && metric.goal.is_none_or(f64::is_finite)
                && !matches!(metric.unit, Unit::Rating { out_of: 0 })
        }
        ItemBody::Media(media) => {
            media_path(&media.blob)
                && media.width > 0
                && media.height > 0
                && media.palette.iter().all(|color| {
                    color.len() == 7
                        && color.starts_with('#')
                        && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
                })
        }
        ItemBody::File(file) => file.cover.as_deref().is_none_or(media_path),
        ItemBody::Event(event) => event.end_ms >= event.start_ms,
        _ => true,
    }
}

#[derive(Default)]
struct Check<'a> {
    faults: Vec<Fault>,
    seen: BTreeSet<&'a ItemId>,
}

struct Fields<'a> {
    kind: CardKind,
    variant: Option<&'a str>,
    title: Option<&'a str>,
    note: Option<&'a str>,
    window_days: Option<u16>,
    window_ended_days_ago: Option<u16>,
    window_against: Option<u16>,
    drill: Option<&'a DrillTarget>,
}

impl<'a> Check<'a> {
    fn fault(&mut self, at: impl Into<String>, problem: &str) {
        self.faults.push(Fault {
            at: at.into(),
            problem: problem.into(),
        });
    }

    fn text(&mut self, at: &str, text: Option<&str>, max: usize, items: &[&Item]) {
        if text.is_some_and(|t| !plain_text_about(t, max, items.iter().copied())) {
            self.fault(
                at,
                &format!(
                    "Expected 1-{max} characters of plain text without links or words with a \
                     dot inside."
                ),
            );
        }
    }

    /// The person's own words, and names that the service gives.
    fn given(&mut self, at: &str, text: &str, max: usize) {
        if !typed_text(text, max) {
            self.fault(at, &format!("Expected 1-{max} characters of plain text."));
        }
    }

    /// What was said about a view. The things it names may have changed since, or gone.
    fn words(&mut self, words: &Words) {
        if !words.sentences.is_empty() {
            self.given("words.model", &words.model, 128);
        }
        if words.sentences.len() > MAX_SENTENCES || words.letters() > words.room.letters() {
            self.fault("words", "More words than there is room for.");
        }
        for (i, sentence) in words.sentences.iter().take(MAX_SENTENCES).enumerate() {
            let at = format!("words.sentences[{i}]");
            self.given(&at, &sentence.text, MAX_SENTENCE);
            if sentence.about.len() > MAX_ABOUT
                || !sentence.about.iter().all(|one| id(one.id.as_str()))
            {
                self.fault(at, "Invalid ids.");
            }
        }
        if let Some(stopped) = &words.stopped {
            self.given("words.stopped", stopped, 280);
        }
    }

    fn frame(
        &mut self,
        title: &str,
        summary: Option<&str>,
        count: usize,
        followups: &[String],
        items: &[&Item],
    ) {
        self.text("title", Some(title), MAX_TITLE, items);
        self.text("summary", summary, 280, items);
        if !(1..=MAX_CARDS).contains(&count) {
            self.fault("cards", "Expected 1-8 cards.");
        }
        if followups.len() > 3 {
            self.fault("followups", "At most three follow-ups.");
        }
        for (i, text) in followups.iter().take(3).enumerate() {
            self.text(&format!("followups[{i}]"), Some(text), 120, items);
        }
    }

    fn card(
        &mut self,
        index: usize,
        fields: Fields<'_>,
        items: impl ExactSizeIterator<Item = (&'a ItemId, Option<&'a Item>)>,
        named: &[&Item],
    ) {
        let at = format!("cards[{index}]");
        self.text(&format!("{at}.title"), fields.title, MAX_TITLE, named);
        self.text(&format!("{at}.note"), fields.note, 280, named);
        if fields.kind == CardKind::Answer && fields.note.is_none() {
            self.fault(format!("{at}.note"), "An answer needs text.");
        }
        if let Some(days) = fields.window_days
            && (!matches!(fields.kind, CardKind::Metric | CardKind::Chart)
                || !(1..=MAX_WINDOW_DAYS).contains(&days))
        {
            self.fault(
                format!("{at}.window_days"),
                "Only metrics and charts accept a window of 1-366 days.",
            );
        }
        if let Some(ago) = fields.window_ended_days_ago
            && (fields.window_days.is_none() || ago > MAX_WINDOW_DAYS)
        {
            self.fault(
                format!("{at}.window_ended_days_ago"),
                "Needs a window, and at most 366 days.",
            );
        }
        if let Some(earlier) = fields.window_against
            && (fields.window_days.is_none() || !(1..=MAX_WINDOW_DAYS).contains(&earlier))
        {
            self.fault(
                format!("{at}.window_against"),
                "Needs a window, and 1-366 days.",
            );
        }
        let target = match fields.drill {
            Some(DrillTarget::Ask { request }) => {
                let at = format!("{at}.drill.request");
                self.text(&at, Some(request), MAX_REQUEST, named);
                None
            }
            Some(DrillTarget::Item { id } | DrillTarget::Related { id }) => Some(id),
            None => None,
        };
        let Some(style) = variant(fields.kind, fields.variant, items.len()) else {
            if fields.variant.is_some_and(|name| {
                !library()
                    .iter()
                    .any(|c| c.kind == fields.kind && c.variants.iter().any(|v| v.id == name))
            }) {
                self.fault(format!("{at}.variant"), "Unknown variant for this card.");
            } else {
                self.fault(
                    format!("{at}.items"),
                    "Wrong number of items for this card.",
                );
            }
            return;
        };
        let mut found = target.is_none();
        for (i, (key, item)) in items.enumerate() {
            found |= target == Some(key);
            let problem = if !id(key.as_str()) {
                "Invalid item id."
            } else if !self.seen.insert(key) {
                "Repeated item id."
            } else if item.is_some_and(|it| !style.accepts.kinds.contains(&it.kind())) {
                "Wrong item kind."
            } else if item.is_some_and(|it| !valid_item(it)) {
                "Invalid item data."
            } else {
                continue;
            };
            self.fault(format!("{at}.items[{i}]"), problem);
        }
        if !found {
            self.fault(
                format!("{at}.drill.id"),
                "Drill target must belong to this card.",
            );
        }
    }

    fn finish(self) -> Result<(), Vec<Fault>> {
        if self.faults.is_empty() {
            Ok(())
        } else {
            Err(self.faults)
        }
    }
}

/// Checks what an agent wrote, before any item is read.
pub fn check_plan(plan: &ViewPlan) -> Result<(), Vec<Fault>> {
    check_plan_about(plan, &[])
}

/// The same, when it is known which items the plan could choose from.
pub fn check_plan_about(plan: &ViewPlan, items: &[&Item]) -> Result<(), Vec<Fault>> {
    let mut check = Check::default();
    check.frame(
        &plan.title,
        plan.summary.as_deref(),
        plan.cards.len(),
        &plan.followups,
        items,
    );
    for (i, card) in plan.cards.iter().take(MAX_CARDS).enumerate() {
        check.card(
            i,
            Fields {
                kind: card.kind,
                variant: card.variant.as_deref(),
                title: card.title.as_deref(),
                note: card.note.as_deref(),
                window_days: card.window_days,
                window_ended_days_ago: card.window_ended_days_ago,
                window_against: card.window_against,
                drill: card.drill.as_ref(),
            },
            card.items.iter().map(|key| (key, None)),
            items,
        );
    }
    check.finish()
}

/// Things that one sentence can be about.
pub const MAX_ABOUT: usize = 4;
/// More than fit into the longest room.
pub const MAX_SENTENCES: usize = 24;

/// Checks what a model says about `known` things, before anyone sees it. It says nothing
/// about whether it is true.
pub fn check_sentence(sentence: &Sentence, known: &[&Item]) -> Result<(), Vec<Fault>> {
    let mut check = Check::default();
    if !plain_text_about(&sentence.text, MAX_SENTENCE, known.iter().copied()) {
        check.fault("text", "Use one plain sentence without links or markup.");
    }
    let known = |id: &ItemId| known.iter().any(|item| item.id == *id);
    if sentence.about.len() > MAX_ABOUT || !sentence.about.iter().all(|one| known(&one.id)) {
        check.fault("about", "Use at most four ids of supplied items.");
    }
    check.finish()
}

/// Checks a finished view, including that each item suits its card.
pub fn check_view(view: &ViewSpec) -> Result<(), Vec<Fault>> {
    let mut check = Check::default();
    if view.version != VIEW_VERSION {
        check.fault("version", "Unsupported view version.");
    }
    if !id(&view.id) {
        check.fault("id", "Invalid view id.");
    }
    check.given("request", &view.request, MAX_REQUEST);
    if let Provenance::Model { model, .. } = &view.provenance {
        check.given("provenance.model", model, 128);
    }
    if let Some(words) = &view.words {
        check.words(words);
    }
    if let Some(evidence) = &view.evidence {
        if !view.cards.is_empty() || view.followups.len() > 3 {
            check.fault(
                "cards",
                "Evidence has no cards, and at most three follow-ups.",
            );
        }
        check.faults.extend(evidence::faults(view, evidence));
        return check.finish();
    }
    let shown: Vec<&Item> = view.cards.iter().flat_map(|card| &card.items).collect();
    check.frame(
        &view.title,
        view.summary.as_deref(),
        view.cards.len(),
        &view.followups,
        &shown,
    );
    let mut ids = BTreeSet::new();
    for (i, card) in view.cards.iter().take(MAX_CARDS).enumerate() {
        if !id(&card.id) || !ids.insert(&card.id) {
            check.fault(format!("cards[{i}].id"), "Invalid or repeated card id.");
        }
        check.card(
            i,
            Fields {
                kind: card.kind,
                variant: Some(&card.variant),
                title: card.title.as_deref(),
                note: card.note.as_deref(),
                window_days: card.window_days,
                window_ended_days_ago: card.window_ended_days_ago,
                window_against: card.window_against,
                drill: card.drill.as_ref(),
            },
            card.items.iter().map(|item| (&item.id, Some(item))),
            &card.items.iter().collect::<Vec<_>>(),
        );
    }
    check.finish()
}
