use super::*;
use cleanup::CONVERSATIONS;

const FOREIGN: &str = "d54a1501-3faa-419e-8508-8a9ee4c40d89";
const LATER: &str = "ecb38f86-0738-4901-8a60-d13ad1c5b1c6";

#[tokio::test(start_paused = true)]
async fn after_a_power_cut_only_names_from_before_startup_are_deleted_even_signed_out() {
    for created in [false, true] {
        let cli = StandIn::new(&[("session.create", Late(Duration::from_secs(1)))]);
        cli.state.lock().unwrap().kept.insert(FOREIGN.into());
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let agent = agent_on(kernel.clone());
        agent.warm(Some(ProviderId::Copilot));
        cli.until(|_| !recorded(&agent).is_empty()).await;
        let ours = recorded(&agent).into_iter().next().unwrap();
        if created {
            cli.until(|s| s.kept.contains(&ours)).await;
        }
        assert_eq!(cli.state().kept.contains(&ours), created);
        let reboot = Arc::new(kernel.after_power_cut(0));
        cli.die.notify_one();
        cli.until(|s| s.ended).await;
        agent.close_questions().await;

        let fs = Arc::new(AkashFs::open(reboot.clone()).unwrap());
        let next = Agent::new(fs, reboot).unwrap();
        next.disconnect(ProviderId::Copilot).await.unwrap();
        assert_eq!(recorded(&next), HashSet::from([ours.clone()]));
        // Even with a real deletion to make, never send a prefix the CLI could resolve.
        for id in [&FOREIGN[..8], "not-a-uuid"] {
            next.fs.set_record(CONVERSATIONS, id, b"").unwrap();
        }
        let before = cli.state().calls.len();
        next.clean_up();
        // Even before the background task runs, new conversations are out of scope.
        next.fs.set_record(CONVERSATIONS, LATER, b"").unwrap();
        cli.state.lock().unwrap().kept.insert(LATER.into());
        next.close_questions().await;

        let state = cli.state();
        assert_eq!(&state.calls[before..], ["connect", "session.delete"]);
        assert_eq!(state.sent.last().unwrap()["sessionId"], ours);
        assert_eq!(state.kept, HashSet::from([FOREIGN.into(), LATER.into()]));
        assert_eq!(recorded(&next), HashSet::from([LATER.into()]));
    }
}

#[tokio::test(start_paused = true)]
async fn empty_lists_damaged_names_and_uuid_prefixes_never_start_copilot() {
    let cli = StandIn::new(&[]);
    cli.state.lock().unwrap().kept.insert(FOREIGN.into());
    for damaged in [false, true] {
        let agent = agent();
        if damaged {
            for id in [&FOREIGN[..8], "not-a-uuid", &FOREIGN.replace('-', "")] {
                agent.fs.set_record(CONVERSATIONS, id, b"").unwrap();
            }
            agent
                .fs
                .set_record(CONVERSATIONS, FOREIGN, b"damaged")
                .unwrap();
        }
        agent.clean_up();
        agent.close_questions().await;
        assert!(recorded(&agent).is_empty());
        assert!(cli.state().calls.is_empty());
        assert_eq!(cli.state().kept, HashSet::from([FOREIGN.into()]));
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_creation_still_needs_a_confirmed_deletion() {
    for (creation, deletion, left) in [
        (Refuse, None, 0),
        (Reply::RefuseBeforeWriting, None, 0),
        (Refuse, Some(Refuse), 2),
        (Refuse, Some(Say(json!({}))), 2),
    ] {
        let mut script = vec![("session.create", creation)];
        if let Some(reply) = deletion {
            script.push(("session.delete", reply));
        }
        let cli = StandIn::new(&script);
        let agent = agent();
        agent.warm(Some(ProviderId::Copilot));
        let notice = agent
            .notice(ProviderId::Copilot, &["I prefer short headings."])
            .await;
        assert_eq!(
            notice.unwrap_err().to_string(),
            Problem::Rejected.to_string()
        );
        cli.until(|s| s.all("session.create").count() == 2).await;
        agent.close_questions().await;

        let state = cli.state();
        let ids = |method| {
            state
                .all(method)
                .map(|p| p["sessionId"].as_str().unwrap().to_owned())
                .collect::<HashSet<_>>()
        };
        assert_eq!(ids("session.create").len(), 2);
        assert_eq!(ids("session.delete"), ids("session.create"));
        assert_eq!(state.kept.len(), left);
        assert_eq!(recorded(&agent), state.kept);
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_deletion_is_retried_until_confirmed() {
    let cli = StandIn::new(&[("session.delete", unsuccessful())]);
    let agent = agent();
    agent.warm(Some(ProviderId::Copilot));
    cli.until(|s| !s.kept.is_empty()).await;
    agent.close_questions().await;
    let left = cli.state().kept;
    assert_eq!(left.len(), 1);
    assert_eq!(recorded(&agent), left);

    let restart = || Agent::new(agent.fs.clone(), agent.kernel.clone()).unwrap();
    let next = restart();
    next.clean_up();
    next.close_questions().await;
    assert_eq!(cli.state().all("session.delete").count(), 2);
    assert_eq!(recorded(&next), left);

    let cli = StandIn::new(&[]);
    cli.state.lock().unwrap().kept = left;
    let last = restart();
    last.clean_up();
    last.close_questions().await;
    assert!(cli.state().kept.is_empty());
    assert!(recorded(&last).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_shutdown_deadline_kills_startup_cleanup_without_losing_the_name() {
    let cli = StandIn::new(&[("session.delete", Silence)]);
    let agent = agent();
    agent.fs.set_record(CONVERSATIONS, LATER, b"").unwrap();
    agent.clean_up();
    let stop = timeout(Duration::from_secs(3), agent.close_questions());
    assert!(stop.await.is_err());
    cli.until(|s| s.ended).await;
    assert_eq!(cli.state().all("session.delete").count(), 1);
    assert_eq!(recorded(&agent), HashSet::from([LATER.into()]));
}

#[tokio::test(start_paused = true)]
async fn stopping_during_preparation_waits_for_creation_before_deleting() {
    let cli = StandIn::new(&[("session.create", Late(Duration::from_secs(1)))]);
    let agent = agent();
    agent.warm(Some(ProviderId::Copilot));
    cli.until(|_| !recorded(&agent).is_empty()).await;
    assert!(cli.state().kept.is_empty());
    timeout(Duration::from_secs(3), agent.close_questions())
        .await
        .unwrap();
    let state = cli.state();
    assert_eq!(state.all("session.create").count(), 1);
    assert_eq!(state.all("session.delete").count(), 1);
    assert!(state.kept.is_empty());
    assert!(recorded(&agent).is_empty());
}

#[tokio::test(start_paused = true)]
async fn not_found_while_creation_may_still_be_running_is_not_confirmation() {
    let late = Late(TURN_TIMEOUT + Duration::from_secs(1));
    let cli = StandIn::new(&[("session.create", late)]);
    let agent = agent();
    agent.warm(Some(ProviderId::Copilot));
    cli.until(|_| !recorded(&agent).is_empty()).await;
    let pending = recorded(&agent);
    sleep(TURN_TIMEOUT).await;
    cli.until(|s| s.ended).await;
    agent.close_questions().await;
    assert_eq!(cli.state().all("session.delete").count(), 1);
    assert_eq!(recorded(&agent), pending);

    let next = Agent::new(agent.fs.clone(), agent.kernel.clone()).unwrap();
    next.clean_up();
    next.close_questions().await;
    assert_eq!(cli.state().all("session.delete").count(), 2);
    assert!(recorded(&next).is_empty());
}
