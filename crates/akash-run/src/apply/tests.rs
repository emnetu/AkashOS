use std::{collections::BTreeMap, fs, path::Path};

use akash_kernel::Kernel;
use akash_proto::{BlockStanding, PracticeStep, RunPath, RunReview, Version};
use serde_json::json;

use super::*;
use crate::lab::*;

mod restart;

fn read(path: &str) -> PracticeStep {
    using("read_file", json!({ "path": path }))
}

fn write(path: &str, text: &str) -> PracticeStep {
    using("write_file", json!({ "path": path, "text": text }))
}

fn edit(path: &str, old: &str, new: &str) -> PracticeStep {
    let input = json!({ "path": path, "old": old, "new": new });
    using("edit_file", input)
}

/// Twelve lines, far enough apart that changes in two of them are two places.
fn page() -> String {
    (1..=12).map(|line| format!("line {line}.\n")).collect()
}

fn with(text: &str, line: usize, new: &str) -> String {
    text.replace(&format!("line {line}.\n"), &format!("{new}\n"))
}

/// Changes line 2 and line 11.
fn two_places() -> Vec<PracticeStep> {
    vec![
        read("page.md"),
        edit("page.md", "line 2.", "agent 2."),
        edit("page.md", "line 11.", "agent 11."),
    ]
}

async fn finished(runs: &Runs, mut script: Vec<PracticeStep>) -> Run {
    script.push(finish());
    let run = start(runs, script);
    until_it(runs, &run, RunState::Ready).await
}

fn look_at(runs: &Runs, run: &Run) -> RunReview {
    runs.review(&run.run_id).ok().unwrap()
}

/// What accepting these places sends, right after a look at the result.
fn accept(runs: &Runs, run: &Run, blocks: &[u32], replace: &[u32]) -> RunApply {
    RunApply {
        run_id: run.run_id.clone(),
        revision: look_at(runs, run).revision,
        blocks: blocks.into(),
        replace: replace.into(),
        runs_later: vec![],
    }
}

fn outcomes(result: RunResult) -> Vec<(String, FileOutcome)> {
    let files = result.files.into_iter();
    files.map(|file| (file.path, file.result)).collect()
}

fn all(lab: &Lab) -> BTreeMap<String, String> {
    everything(&lab.project())
}

fn checkpoints(lab: &Lab, runs: &Runs) -> usize {
    let project = &lab.kernel.projects()[0];
    runs.0.checkpoints.list(&**project).unwrap().len()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_works_on_code_about_secrets_but_not_on_what_git_leaves_out() {
    let lab = Lab::new();
    let files = ["api_key.rs", "auth/token.ts", "secrets/manager.go"];
    for file in files {
        let file = lab.project().join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "wrong\n").unwrap();
    }
    fs::write(lab.project().join(".gitignore"), "local_secrets.py\n").unwrap();
    let before = all(&lab);
    let runs = lab.open().await;
    let change = |file: &&str| [read(file), edit(file, "wrong", "right")];
    let mut script: Vec<_> = files.iter().flat_map(change).collect();
    let more = "local_secrets.py\napi_key.rs";
    script.extend([
        // It can make one, because then it knows what is in it.
        write("auth/local_secrets.py", "demo\n"),
        read(".gitignore"),
        edit(".gitignore", "local_secrets.py", more),
    ]);
    let run = finished(&runs, script).await;
    let accept = accept(&runs, &run, &[0, 1, 2, 3, 4], &[]);
    let applied = outcomes(runs.apply(&accept).unwrap());
    assert!(applied.iter().all(|(_, is)| *is == FileOutcome::Applied));
    for file in files {
        assert_eq!(all(&lab)[file], "right\n");
    }

    // Git leaves out two of them now. They are the agent's all the same.
    let undone = outcomes(runs.undo(&run.run_id).unwrap());
    let restored = |(_, is): &(String, FileOutcome)| *is == FileOutcome::Restored;
    assert!(undone.iter().all(restored), "{undone:?}");
    assert_eq!(all(&lab), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_person_put_into_such_a_file_since_stays_and_is_never_shown() {
    let lab = Lab::new();
    let file = lab.project().join("local_secrets.py");
    fs::write(lab.project().join(".gitignore"), "local_secrets.py\n").unwrap();
    let runs = lab.open().await;
    let run = finished(&runs, vec![write("local_secrets.py", "demo\n")]).await;
    runs.apply(&accept(&runs, &run, &[0], &[])).unwrap();
    fs::write(&file, "mine\n").unwrap();

    let undone = outcomes(runs.undo(&run.run_id).unwrap());
    assert_eq!(undone[0].1, FileOutcome::KeptYours);
    assert_eq!(fs::read_to_string(file).unwrap(), "mine\n");
    let BlockStanding::Blocked { why } = &look_at(&runs, &run).blocks[0].standing else {
        panic!("Its lines are in the review");
    };
    assert_eq!(why, "It looks private now, so AkashOS leaves it alone.");
    let path = "local_secrets.py".into();
    let run_id = run.run_id;
    let shown = runs.file(&RunPath { run_id, path }).ok().unwrap();
    assert!(matches!(shown.now, Version::Other { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_person_chose_goes_in_and_comes_out_again() {
    let lab = Lab::new();
    fs::write(lab.project().join("old.md"), "Old.\n").unwrap();
    fs::write(lab.project().join("page.md"), page()).unwrap();
    let before = all(&lab);
    let runs = lab.open().await;
    let mut script = two_places();
    script.extend([
        write("a/b/new.md", "New.\n"),
        read("old.md"),
        using("delete_file", json!({ "path": "old.md" })),
    ]);
    let run = finished(&runs, script).await;
    assert_eq!(all(&lab), before);

    // Everything but the second place in the page.
    let applied = runs.apply(&accept(&runs, &run, &[0, 1, 2], &[])).unwrap();
    let shown = &applied.run;
    assert_eq!((shown.state, shown.can_undo), (RunState::Applied, true));
    let because = "You put a part of it into your project. 3 files changed.";
    assert_eq!(shown.because, because);
    assert!(
        outcomes(applied)
            .iter()
            .all(|(_, is)| *is == FileOutcome::Applied)
    );
    let mut expected = before.clone();
    expected.remove("old.md");
    expected.extend([
        ("a/".into(), String::new()),
        ("a/b/".into(), String::new()),
        ("a/b/new.md".into(), "New.\n".into()),
        ("page.md".into(), with(&page(), 2, "agent 2.")),
    ]);
    assert_eq!(all(&lab), expected);
    let twice = conflict(runs.apply(&accept(&runs, &run, &[3], &[])));
    assert_eq!(twice, "It is in your project already.");

    let undone = runs.undo(&run.run_id).unwrap();
    let shown = &undone.run;
    assert_eq!((shown.state, shown.can_undo), (RunState::Ready, false));
    let because = "You undid it. Nothing of it is in your project any more.";
    assert_eq!(shown.because, because);
    assert!(
        outcomes(undone)
            .iter()
            .all(|(_, is)| *is == FileOutcome::Restored)
    );
    assert_eq!(all(&lab), before);
    assert_eq!(checkpoints(&lab, &runs), 0);
    assert!(runs.standing(&shop()).is_none());
    let twice = conflict(runs.undo(&run.run_id));
    assert_eq!(twice, "There is nothing to undo.");
    let shown = now(&runs, &run.run_id);
    let since = &kinds(&runs, &shown)[run.steps as usize..];
    assert_eq!(since, [RunStepKind::Applied, RunStepKind::Undone]);

    // The other place on its own, as nothing of the first time is left.
    let applied = runs.apply(&accept(&runs, &run, &[3], &[])).unwrap();
    let left_out = |(_, is): &&(String, FileOutcome)| *is == FileOutcome::LeftOut;
    assert_eq!(outcomes(applied).iter().filter(left_out).count(), 2);
    let only = with(&page(), 11, "agent 11.");
    assert_eq!(all(&lab)["page.md"], only);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_runs_by_itself_needs_a_yes_of_its_own() {
    let lab = Lab::new();
    fs::write(lab.project().join("check.sh"), "cargo test\n").unwrap();
    let before = all(&lab);
    let runs = lab.open().await;
    let install = "{ \"scripts\": { \"postinstall\": \"node a.js\" } }\n";
    let sentence = json!({ "says": "The page is new.", "files": [
        "check.sh", "package.json", "page.md",
    ]});
    let end = json!({ "report": "Done.", "sentences": [sentence] });
    let script = vec![
        read("check.sh"),
        using("delete_file", json!({ "path": "check.sh" })),
        write("package.json", install),
        write("page.md", "New.\n"),
        using("finish", end),
    ];
    let run = start(&runs, script);
    let run = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(
        look_at(&runs, &run).handed.unwrap().sentences[0].blocks,
        [0, 1, 2]
    );

    let yes = |files: &[&str], blocks: &[u32]| {
        let mut asked = accept(&runs, &run, blocks, &[]);
        asked.runs_later = files.iter().map(|file| (*file).into()).collect();
        runs.apply(&asked)
    };
    for (files, blocks, missing) in [
        (&[][..], &[0, 1, 2][..], "check.sh"),
        (&["check.sh"], &[0, 1, 2], "package.json"),
        (&["package.json"], &[0, 2], "check.sh"),
    ] {
        assert_eq!(
            conflict(yes(files, blocks)),
            format!(
                "Nothing was applied, because of {missing}. It does something without being \
                 opened, so it needs a yes of its own."
            )
        );
    }
    for (files, blocks) in [
        (&["page.md"][..], &[2][..]),
        (&["check.sh"], &[2]),
        (&["check.sh", "package.json", "other.sh"], &[0, 1, 2]),
    ] {
        assert!(matches!(yes(files, blocks), Err(Error::Invalid(_))));
    }
    assert_eq!((all(&lab), checkpoints(&lab, &runs)), (before.clone(), 0));

    yes(&["package.json"], &[1, 2]).unwrap();
    let mut expected = before;
    expected.insert("package.json".into(), install.into());
    expected.insert("page.md".into(), "New.\n".into());
    assert_eq!(all(&lab), expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_person_changed_meanwhile_stays() {
    let lab = Lab::new();
    let file = lab.project().join("page.md");
    let is = || fs::read_to_string(&file).unwrap();
    fs::write(&file, page()).unwrap();
    let runs = lab.open().await;
    let run = finished(&runs, two_places()).await;

    let mine = with(&with(&page(), 6, "mine 6."), 11, "mine 11.");
    fs::write(&file, &mine).unwrap();
    let why = conflict(runs.apply(&accept(&runs, &run, &[0, 1], &[])));
    assert_eq!(
        why,
        "Nothing was applied, because of page.md. Your project has something else in the same \
         place now. Decide which of the two stays."
    );
    assert_eq!((is(), checkpoints(&lab, &runs)), (mine.clone(), 0));
    assert_eq!(now(&runs, &run.run_id), run);

    runs.apply(&accept(&runs, &run, &[0], &[])).unwrap();
    assert_eq!(is(), with(&mine, 2, "agent 2."));
    runs.undo(&run.run_id).unwrap();
    assert_eq!(is(), mine);

    // The agent's line in place of theirs, and an edit after that. Undo gives theirs back.
    runs.apply(&accept(&runs, &run, &[0, 1], &[1])).unwrap();
    let both = with(&with(&page(), 2, "agent 2."), 6, "mine 6.");
    let both = with(&both, 11, "agent 11.");
    assert_eq!(is(), both);
    fs::write(&file, with(&both, 8, "mine 8.")).unwrap();
    runs.undo(&run.run_id).unwrap();
    let mine = with(&mine, 8, "mine 8.");
    assert_eq!(is(), mine);

    // They went on with what the agent wrote, so it is theirs now.
    runs.apply(&accept(&runs, &run, &[0], &[])).unwrap();
    let further = is().replace("agent 2.", "agent 2 and mine.");
    fs::write(&file, &further).unwrap();
    let undone = runs.undo(&run.run_id).unwrap();
    let because = "You undid it. Your own version stayed in 1 file.";
    assert_eq!(undone.run.because, because);
    assert_eq!(undone.run.state, RunState::Ready);
    let kept = ("page.md".to_owned(), FileOutcome::KeptYours);
    assert_eq!(outcomes(undone), [kept]);
    assert_eq!((is(), checkpoints(&lab, &runs)), (further, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn line_ends_that_a_checkout_changed_are_nobodys_change() {
    let lab = Lab::new();
    let file = lab.project().join("page.md");
    let is = || fs::read_to_string(&file).unwrap();
    let check_out = |ends: &str| {
        for name in ["page.md", "hours.toml"] {
            let file = lab.project().join(name);
            let text = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
            fs::write(&file, text.replace('\n', ends)).unwrap();
        }
    };
    let changed = |place: usize| with(&page(), place, &format!("agent {place}."));
    fs::write(&file, page()).unwrap();
    let runs = lab.open().await;
    let mut script = two_places();
    script.push(read("hours.toml"));
    let run = finished(&runs, script).await;

    check_out("\r\n");
    let review = look_at(&runs, &run);
    assert!(review.outdated.is_empty());
    assert!(!review.files[0].changed_meanwhile);
    let shown = RunPath {
        run_id: run.run_id.clone(),
        path: "page.md".into(),
    };
    let shown = runs.file(&shown).ok().unwrap();
    assert!(shown.meanwhile.unwrap().is_empty());
    runs.apply(&accept(&runs, &run, &[0], &[])).unwrap();
    assert_eq!(is(), changed(2).replace('\n', "\r\n"));

    check_out("\n");
    assert_eq!(is(), changed(2));
    runs.undo(&run.run_id).unwrap();
    assert_eq!(is(), page());

    // And they were changed again between applying and undoing, next to a line of the person.
    runs.apply(&accept(&runs, &run, &[1], &[])).unwrap();
    fs::write(&file, with(&is(), 8, "mine 8.")).unwrap();
    check_out("\r\n");
    runs.undo(&run.run_id).unwrap();
    assert_eq!(is(), with(&page(), 8, "mine 8.").replace('\n', "\r\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_written_anew_ends_as_it_did() {
    let lab = Lab::new();
    for (name, text) in [("with.md", "one\ntwo\n"), ("without.md", "one\ntwo")] {
        fs::write(lab.project().join(name), text).unwrap();
    }
    let runs = lab.open().await;
    let script = vec![
        read("with.md"),
        write("with.md", "one\n2"),
        read("without.md"),
        write("without.md", "one\n2\n"),
    ];
    let run = finished(&runs, script).await;
    runs.apply(&accept(&runs, &run, &[0, 1], &[])).unwrap();
    let is = all(&lab);
    assert_eq!(
        (&*is["with.md"], &*is["without.md"]),
        ("one\n2\n", "one\n2")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn two_results_in_one_file_come_out_in_any_order() {
    let lab = Lab::new();
    fs::write(lab.project().join("page.md"), page()).unwrap();
    let before = all(&lab);
    let runs = lab.open().await;
    let first = vec![read("page.md"), edit("page.md", "line 2.", "first.")];
    let first = finished(&runs, first).await;
    let second = vec![
        read("page.md"),
        edit("page.md", "line 11.", "second."),
        write("new/second.md", "New.\n"),
    ];
    let second = finished(&runs, second).await;

    runs.apply(&accept(&runs, &first, &[0], &[])).unwrap();
    runs.apply(&accept(&runs, &second, &[0, 1], &[])).unwrap();
    runs.undo(&first.run_id).unwrap();
    let now = all(&lab);
    assert_eq!(now["page.md"], with(&page(), 11, "second."));
    assert_eq!(now["new/second.md"], "New.\n");
    runs.undo(&second.run_id).unwrap();
    assert_eq!(all(&lab), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_the_person_has_read_is_applied() {
    let lab = Lab::new();
    fs::write(lab.project().join("page.md"), page()).unwrap();
    let runs = lab.open().await;
    let run = finished(&runs, two_places()).await;
    let read = accept(&runs, &run, &[0, 1], &[]);

    // Not in the way of the agent's lines, but they haven't seen the two together.
    fs::write(lab.project().join("page.md"), with(&page(), 6, "mine 6.")).unwrap();
    let before = all(&lab);
    let why = conflict(runs.apply(&read));
    assert!(
        why.starts_with("The result or your project has changed"),
        "{why}"
    );

    for (blocks, replace) in [(&[2][..], &[][..]), (&[0], &[1]), (&[0, 9], &[9])] {
        let unknown = runs.apply(&accept(&runs, &run, blocks, replace));
        assert!(matches!(unknown, Err(Error::Invalid(_))));
    }
    assert_eq!((all(&lab), checkpoints(&lab, &runs)), (before, 0));
    assert_eq!(now(&runs, &run.run_id), run);
}

fn read_only(file: &Path, is: bool) {
    let mut permissions = fs::metadata(file).unwrap().permissions();
    permissions.set_readonly(is);
    fs::set_permissions(file, permissions).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_file_that_can_not_be_changed_keeps_all_the_others_out() {
    let lab = Lab::new();
    let names = ["a.md", "b.md", "c.md"];
    let [_, b, _] = names.map(|name| {
        let file = lab.project().join(name);
        fs::write(&file, "Before.\n").unwrap();
        file
    });
    let before = all(&lab);
    let runs = lab.open().await;
    let mut script = vec![write("a/new.md", "New.\n")];
    for name in names {
        script.extend([read(name), write(name, "After.\n")]);
    }
    let run = finished(&runs, script).await;
    let every = [0, 1, 2, 3];

    read_only(&b, true);
    let why = conflict(runs.apply(&accept(&runs, &run, &every, &[])));
    let refused = "Nothing was applied, because of b.md. It is read-only, or can't be changed \
                   safely.";
    assert_eq!(why, refused);
    assert_eq!((all(&lab), checkpoints(&lab, &runs)), (before.clone(), 0));
    let shown = now(&runs, &run.run_id);
    assert_eq!((shown.state, &*shown.because), (RunState::Ready, refused));
    assert!(!shown.can_undo);
    assert_eq!(runs.standing(&shop()).unwrap().needs.len(), 1);

    read_only(&b, false);
    runs.apply(&accept(&runs, &run, &every, &[])).unwrap();
    let after = all(&lab);
    assert!(names.iter().all(|name| after[*name] == "After.\n"));

    // Undo does what it can, and the rest later.
    read_only(&b, true);
    let undone = runs.undo(&run.run_id).unwrap();
    let because = "You undid it, but 1 file could not be changed.";
    assert_eq!(undone.run.because, because);
    assert_eq!(
        (undone.run.state, undone.run.can_undo),
        (RunState::Applied, true)
    );
    let blocked = outcomes(undone)
        .into_iter()
        .filter(|(_, is)| *is != FileOutcome::Restored);
    let blocked: Vec<_> = blocked.map(|(path, _)| path).collect();
    assert_eq!(blocked, ["b.md"]);
    let shown = now(&runs, &run.run_id);
    let why = conflict(runs.undo(&run.run_id));
    let refused = "Nothing was undone, because of b.md. It is read-only, or can't be changed \
                   safely.";
    assert_eq!(why, refused);
    assert_eq!(now(&runs, &run.run_id), shown);
    read_only(&b, false);
    let undone = runs.undo(&run.run_id).unwrap();
    assert_eq!(undone.run.state, RunState::Ready);
    assert_eq!((all(&lab), checkpoints(&lab, &runs)), (before, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_in_when_it_could_not_come_out_again() {
    let lab = Lab::new();
    let before = all(&lab);
    let runs = lab.open().await;
    let run = finished(&runs, vec![write("new.md", "New.\n")]).await;

    let identity = lab.kernel.projects()[0].identity().to_owned();
    let held = lab.kernel.volume(&format!("checkpoints-{identity}"));
    let held = held.unwrap();
    let accept = accept(&runs, &run, &[0], &[]);
    let why = conflict(runs.apply(&accept));
    let no_way_back = "Nothing was applied, because there would be no way back. ";
    assert!(why.starts_with(no_way_back), "{why}");
    assert_eq!(all(&lab), before);
    assert_eq!(now(&runs, &run.run_id), run);

    drop(held);
    runs.apply(&accept).unwrap();
    assert!(lab.project().join("new.md").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn choosing_nothing_closes_a_result_and_keeps_its_copy() {
    let lab = Lab::new();
    fs::write(lab.project().join("page.md"), page()).unwrap();
    let runs = lab.open().await;
    let run = finished(&runs, two_places()).await;
    let nothing = accept(&runs, &run, &[], &[]);
    assert_eq!(runs.standing(&shop()).unwrap().needs.len(), 1);

    // What they did themselves since doesn't matter for this.
    fs::write(lab.project().join("page.md"), with(&page(), 2, "mine 2.")).unwrap();
    let before = all(&lab);
    let closed = runs.apply(&nothing).unwrap();
    let because = "You put nothing of it into your project. Its copy is still here.";
    assert_eq!(closed.run.because, because);
    assert_eq!(
        (closed.run.state, closed.run.can_undo),
        (RunState::Stopped, false)
    );
    assert!(closed.run.refused);
    let left_out = ("page.md".to_owned(), FileOutcome::LeftOut);
    assert_eq!(outcomes(closed), [left_out]);
    assert_eq!(all(&lab), before);
    assert!(runs.standing(&shop()).is_none());
    let resume = |words: Option<&str>| {
        let words = words.map(Into::into);
        let run_id = run.run_id.clone();
        runs.resume(akash_proto::RunResume {
            run_id,
            words,
            may_change: None,
        })
    };
    let why = conflict(resume(None));
    assert_eq!(why, "It is finished. Say what should be different.");

    // They can still change their mind, and that comes out again too.
    let applied = runs.apply(&accept(&runs, &run, &[1], &[])).unwrap();
    assert_eq!(applied.run.state, RunState::Applied);
    let undone = runs.undo(&run.run_id).unwrap();
    assert_eq!(undone.run.state, RunState::Stopped);
    assert_eq!(all(&lab), before);
    let on = resume(Some("Leave line 2 alone.")).unwrap();
    assert!(!on.refused);
    until_it(&runs, &run, RunState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_unfinished_agent_has_can_be_refused_too() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let script = vec![write("new.md", "half\n"), wait(60_000)];
    let run = start(&runs, script);
    until(&runs, &run.run_id, |run| run.changed == 1).await;
    assert!(!runs.stop(&run.run_id).unwrap().refused);
    let closed = runs.apply(&accept(&runs, &run, &[], &[])).unwrap().run;
    assert!(closed.refused && closed.report.is_none());
    drop(runs);
    assert!(now(&lab.open().await, &run.run_id).refused);
}
