use super::*;

const FILES: [&str; 3] = ["a.md", "new/b.md", "old.md"];

/// A run that changed a file, made one in a new folder and deleted one.
async fn three_files(lab: &Lab, runs: &Runs) -> Run {
    for name in ["a.md", "old.md"] {
        fs::write(lab.project().join(name), "Before.\n").unwrap();
    }
    let script = vec![
        read("a.md"),
        write("a.md", "After.\n"),
        write("new/b.md", "New.\nAnd long.\n"),
        read("old.md"),
        using("delete_file", json!({ "path": "old.md" })),
    ];
    finished(runs, script).await
}

/// Puts only the first files in, as if AkashOS had ended after them.
fn begin(runs: &Runs, run: &Run, count: usize) {
    let record = runs.0.record(&run.run_id).unwrap();
    let project = &*runs.place_of(&record).unwrap().project;
    let looked = Looked::at(&runs.0.store, &record, project).unwrap();
    let chosen = Chosen::of(&looked, &accept(runs, run, &[0, 1, 2], &[])).unwrap();
    let parts = chosen.parts;
    assert!(parts.iter().map(|part| &*part.file.path).eq(FILES));
    runs.begin(&record, project, &parts).unwrap();
    for part in &parts[..count] {
        part.put_in(project).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_applied_or_undone_is_the_same_after_a_restart() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let run = three_files(&lab, &runs).await;
    let before = all(&lab);
    let every = accept(&runs, &run, &[0, 1, 2], &[]);
    let applied = runs.apply(&every).unwrap().run;
    let after = all(&lab);
    drop(runs);

    let runs = lab.open().await;
    assert_eq!(now(&runs, &run.run_id), applied);
    assert!(applied.can_undo);
    let undone = runs.undo(&run.run_id).unwrap().run;
    assert_eq!(all(&lab), before);
    drop(runs);

    let runs = lab.open().await;
    assert_eq!(now(&runs, &run.run_id), undone);
    assert_eq!((undone.state, undone.can_undo), (RunState::Ready, false));
    assert_eq!(all(&lab), before);
    // The project is as it was read, so the same choice is still good.
    runs.apply(&every).unwrap();
    assert_eq!(all(&lab), after);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_while_a_result_goes_in_tells_how_far_it_came() {
    for (count, how_far) in [
        (0, "Nothing of it is there."),
        (1, "It is in 1 of 3 files."),
        (2, "It is in 2 of 3 files."),
        (3, "All of it is there."),
    ] {
        let lab = Lab::new();
        let runs = lab.open().await;
        let run = three_files(&lab, &runs).await;
        let before = all(&lab);
        begin(&runs, &run, count);
        drop(runs);

        let runs = lab.open().await;
        let shown = now(&runs, &run.run_id);
        let because = format!("AkashOS was restarted while it went into your project. {how_far}");
        assert_eq!(shown.because, because);
        assert_eq!(shown.can_undo, count > 0);
        if count > 0 {
            assert_eq!(shown.state, RunState::Applied);
            let undone = runs.undo(&run.run_id).unwrap();
            assert_eq!(undone.files.len(), count);
        }
        assert_eq!(now(&runs, &run.run_id).state, RunState::Ready);
        assert_eq!((all(&lab), checkpoints(&lab, &runs)), (before, 0));
        runs.apply(&accept(&runs, &run, &[0, 1, 2], &[])).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_beginning_of_a_new_file_is_not_the_persons() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let run = three_files(&lab, &runs).await;
    let before = all(&lab);
    begin(&runs, &run, 1);
    fs::create_dir(lab.project().join("new")).unwrap();
    fs::write(lab.project().join("new/b.md"), "New.\nAnd").unwrap();
    drop(runs);

    let runs = lab.open().await;
    let shown = now(&runs, &run.run_id);
    assert!(
        shown.because.ends_with("It is in 2 of 3 files."),
        "{}",
        shown.because
    );
    runs.undo(&run.run_id).unwrap();
    assert_eq!(all(&lab), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_while_a_result_is_undone_leaves_the_rest_to_undo() {
    for (out, how_far) in [
        (1, "It is in 2 of 3 files."),
        (3, "Nothing of it is there."),
    ] {
        let lab = Lab::new();
        let runs = lab.open().await;
        let run = three_files(&lab, &runs).await;
        let before = all(&lab);
        runs.apply(&accept(&runs, &run, &[0, 1, 2], &[])).unwrap();
        let record = runs.0.record(&run.run_id).unwrap();
        let mut applied = record.applied.clone().unwrap();
        applied.complete = false;
        runs.store_applied(&run.run_id, &applied).unwrap();
        let project = &*runs.place_of(&record).unwrap().project;
        for part in &runs.parts(&record, &applied).unwrap()[..out] {
            let result = part.take(part.out(project), project);
            assert_eq!(result, FileOutcome::Restored);
        }
        drop(runs);

        let runs = lab.open().await;
        let shown = now(&runs, &run.run_id);
        let because = format!("AkashOS was restarted while you undid it. {how_far}");
        assert_eq!(shown.because, because);
        assert_eq!(shown.can_undo, out < 3);
        if shown.can_undo {
            runs.undo(&run.run_id).unwrap();
        }
        assert_eq!(now(&runs, &run.run_id).state, RunState::Ready);
        assert_eq!((all(&lab), checkpoints(&lab, &runs)), (before, 0));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn how_far_it_came_can_wait_until_the_project_is_open_again() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let run = three_files(&lab, &runs).await;
    begin(&runs, &run, 2);
    drop(runs);

    let runs = lab.open_with(Vec::new()).await;
    let shown = now(&runs, &run.run_id);
    assert_eq!((shown.project_id, shown.can_undo), (None, false));
    assert!(runs.undo(&run.run_id).is_err());
    drop(runs);

    let runs = lab.open().await;
    let shown = now(&runs, &run.run_id);
    assert!(
        shown.because.ends_with("It is in 2 of 3 files."),
        "{}",
        shown.because
    );
    assert!(shown.can_undo);
}
