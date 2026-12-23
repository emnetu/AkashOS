use super::*;

/// The same numbers every time.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = self.0.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % limit
    }

    /// Few different lines, so that many look alike.
    fn lines(&mut self, most: usize) -> Vec<String> {
        let count = self.below(most + 1);
        (0..count)
            .map(|_| format!("{}\n", ["a", "b", "c", "", "}"][self.below(5)]))
            .collect()
    }

    fn version_of(&mut self, start: &str) -> String {
        let mut lines: Vec<String> = start.split_inclusive('\n').map(Into::into).collect();
        for _ in 0..self.below(4) {
            let at = self.below(lines.len() + 1);
            let gone = self.below(3).min(lines.len() - at);
            let come = self.lines(2);
            lines.splice(at..at + gone, come);
        }
        let mut text = lines.concat();
        if self.below(5) == 0 && text.ends_with('\n') {
            text.pop();
        }
        text
    }
}

fn compared<'a>(start: &'a str, agent: &'a str, now: &'a str) -> Compared<'a> {
    let [start, agent, now] = [start, agent, now].map(|text| Some(text.as_bytes()));
    Compared::new(start, agent, now, Edits::between(start, agent))
}

/// What the file becomes. The same as now when there is nothing to do.
fn becomes(compared: &Compared, chosen: &[usize]) -> String {
    match compared.with(chosen) {
        Some(data) => String::from_utf8(data.expect("the file stays")).unwrap(),
        None => compared.sides[2].concat(),
    }
}

/// The slow way: from the bottom to the top, one edit after the other.
fn by_hand<'a>(start: &str, edits: impl Iterator<Item = (&'a Edit, &'a [&'a str])>) -> String {
    let mut lines: Vec<&str> = start.split_inclusive('\n').collect();
    let mut edits: Vec<_> = edits.collect();
    edits.sort_by_key(|(edit, _)| std::cmp::Reverse(edit.old.start));
    for (edit, side) in edits {
        lines.splice(edit.old.clone(), side[edit.new.clone()].iter().copied());
    }
    lines.concat()
}

#[test]
fn any_choice_of_blocks_brings_exactly_those_and_keeps_what_the_person_changed_elsewhere() {
    let mut numbers = Numbers(7);
    let mut seen = [0; 3];
    for _ in 0..20_000 {
        let mut start = numbers.lines(12).concat();
        if numbers.below(5) == 0 {
            start.pop();
        }
        let agent = numbers.version_of(&start);
        let now = numbers.version_of(&start);

        let untouched = compared(&start, &agent, &start);
        let all: Vec<usize> = (0..untouched.stands.len()).collect();
        assert_eq!(becomes(&untouched, &all), agent);

        let both = compared(&start, &agent, &now);
        let [_, by_agent, by_person] = &both.sides;
        let (mine, yours) = (&both.mine.all, &both.yours.all);
        for (block, stands) in both.stands.iter().enumerate() {
            seen[*stands as usize] += 1;
            // Everything this block touches, until nothing is added any more.
            let (mut own, mut theirs) = (vec![block], Vec::new());
            loop {
                let before = own.len() + theirs.len();
                let meets = |edit: &Edit, others: &[Edit], some: &[usize]| {
                    some.iter().any(|other| others[*other].meets(edit))
                };
                theirs = (0..yours.len())
                    .filter(|i| meets(&yours[*i], mine, &own))
                    .collect();
                own = (0..mine.len())
                    .filter(|i| *i == block || meets(&mine[*i], yours, &theirs))
                    .collect();
                if own.len() + theirs.len() == before {
                    break;
                }
            }
            let one = by_hand(&start, own.iter().map(|i| (&mine[*i], &by_agent[..])));
            let other = by_hand(&start, theirs.iter().map(|i| (&yours[*i], &by_person[..])));
            let expected = match theirs.is_empty() {
                true => Stands::Fits,
                false if one == other => Stands::AlreadyThere,
                false => Stands::ChangedMeanwhile,
            };
            assert_eq!(*stands, expected, "{start:?} {agent:?} {now:?} {block}");
        }

        let chosen: Vec<usize> = all.into_iter().filter(|_| numbers.below(2) == 0).collect();
        let new = |block: &&usize| both.stands[**block] != Stands::AlreadyThere;
        let new: Vec<&Edit> = chosen.iter().filter(new).map(|i| &mine[*i]).collect();
        let kept = yours
            .iter()
            .filter(|edit| !new.iter().any(|own| own.meets(edit)));
        let kept = kept.map(|edit| (edit, &by_person[..]));
        let expected = by_hand(
            &start,
            kept.chain(new.iter().map(|own| (*own, &by_agent[..]))),
        );
        assert_eq!(
            becomes(&both, &chosen),
            expected,
            "{start:?} {agent:?} {now:?} {chosen:?}"
        );
    }
    assert!(seen.iter().all(|count| *count > 200), "{seen:?}");
}

#[test]
fn a_version_takes_on_the_line_ends_the_file_has_now() {
    let like = |version: &str, now: &str| {
        let other = ended_like(Some(version.as_bytes()), Some(now.as_bytes()));
        other.map(|other| String::from_utf8(other).unwrap())
    };
    assert_eq!(like("a\nb\n", "a\r\nc\r\n").unwrap(), "a\r\nb\r\n");
    assert_eq!(like("a\r\nb\n", "a\r\n").unwrap(), "a\r\nb\r\n");
    assert_eq!(like("a\r\nb\n", "a\n").unwrap(), "a\nb\n");
    for (version, now) in [
        ("a\nb\n", "c\n"),
        ("a\r\n", "b\r\n"),
        // Nobody can say which of the two it should be.
        ("a\nb\n", "a\r\nb\n"),
        ("a\r\nb\n", "a"),
        ("a\r\n", "\0\n"),
    ] {
        assert_eq!(like(version, now), None, "{version:?} {now:?}");
    }
}

#[test]
fn a_file_that_cannot_be_compared_goes_in_as_a_whole_or_not_at_all() {
    let whole = |start, agent, now| {
        let compared = Compared::new(start, agent, now, Edits::between(start, agent));
        assert_eq!(compared.stands.len(), 1);
        (compared.stands[0], compared.with(&[0]))
    };
    let [old, new, other] = [&b"\x89 old"[..], b"\x89 new", b"\x89 other"].map(Some);
    let put = |data: Data| Some(data.map(<[u8]>::to_vec));

    assert_eq!(whole(old, new, old), (Stands::Fits, put(new)));
    assert_eq!(whole(old, new, other), (Stands::ChangedMeanwhile, put(new)));
    assert_eq!(whole(old, new, new), (Stands::AlreadyThere, None));
    // Added by both, and deleted by one of them.
    let [mine, yours] = [&b"mine\n"[..], b"yours\n"].map(Some);
    assert_eq!(whole(None, mine, None), (Stands::Fits, put(mine)));
    assert_eq!(
        whole(None, mine, yours),
        (Stands::ChangedMeanwhile, put(mine))
    );
    assert_eq!(whole(mine, None, mine), (Stands::Fits, put(None)));
    assert_eq!(
        whole(mine, None, yours),
        (Stands::ChangedMeanwhile, put(None))
    );
    assert_eq!(whole(mine, None, None), (Stands::AlreadyThere, None));

    let gone = Compared::new(mine, yours, None, Edits::between(mine, yours));
    assert_eq!(gone.stands, [Stands::ChangedMeanwhile]);
    assert_eq!(gone.with(&[0]), put(yours));
}

/// `-3 text` and so on, with the numbers a person reads.
fn read(lines: &[DiffLine]) -> Vec<String> {
    let read = lines.iter().map(|line| {
        let (sign, number) = match line.kind {
            DiffLineKind::Context => (' ', line.new_line),
            DiffLineKind::Removal => ('-', line.old_line),
            DiffLineKind::Addition => ('+', line.new_line),
        };
        format!("{sign}{} {}", number.unwrap(), line.text)
    });
    read.collect()
}

#[test]
fn a_block_shows_its_lines_and_what_the_person_has_there_now() {
    let start = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n";
    let agent = "one\n2\nthree\nfour\nfive\nsix\n7 or so\neight\n";
    let now = "zero\none\ntwo\nthree\nfour\nfive\nsix\nseven!\neight\n";
    let compared = compared(start, agent, now);
    let shown = compared.shown(&mut LINES.clone());

    let first = &shown[0];
    assert_eq!(
        read(&first.lines),
        [" 1 one", "-2 two", "+2 2", " 3 three", " 4 four", " 5 five"]
    );
    assert!(matches!(first.standing, BlockStanding::Fits));
    let second = &shown[1];
    assert_eq!((second.added, second.removed, second.more), (1, 1, 0));
    let BlockStanding::ChangedMeanwhile { yours, more: 0 } = &second.standing else {
        panic!("the person changed the same line");
    };
    assert_eq!(
        read(yours),
        [
            " 5 four",
            " 6 five",
            " 7 six",
            "-7 seven",
            "+8 seven!",
            " 9 eight"
        ]
    );
    assert!(!yours[4].changed.is_empty());
}

#[test]
fn a_long_block_is_cut_and_says_how_much_is_missing() {
    let many = |word: &str| {
        (0..500)
            .map(|i| format!("{word} {i}\n"))
            .collect::<String>()
    };
    let (start, agent) = (
        many("old"),
        format!("{}{}", many("new"), "x".repeat(99_999)),
    );
    let of = |room: &mut usize| {
        let compared = compared(&start, &agent, &start);
        let shown = compared.shown(room).remove(0);
        let kinds = [DiffLineKind::Removal, DiffLineKind::Addition];
        let count = kinds.map(|kind| shown.lines.iter().filter(|line| line.kind == kind).count());
        (count, shown.more, shown.added, shown.removed)
    };
    let mut room = 100;
    assert_eq!(of(&mut room), ([30, 30], 941, 501, 500));
    assert_eq!(of(&mut room), ([20, 20], 961, 501, 500));
    assert_eq!(of(&mut room), ([0, 0], 1001, 501, 500));

    // A line nobody could read here isn't shown either.
    let wide = "x".repeat(99_999);
    let compared = compared("", &wide, "");
    let shown = &compared.shown(&mut LINES.clone())[0];
    assert_eq!((shown.lines.len(), shown.more), (0, 1));
}
