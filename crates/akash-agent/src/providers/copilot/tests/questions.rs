use akash_proto::{Provenance, Timing};

use super::*;

const FIRST: &str = "{\"says\":\"Theo needs a decision.\",\"about\":[\"mail-one\"]}\n";
const SECOND: &str = "{\"says\":\"It is about air freight.\",\"about\":[\"mail-one\"]}\n";
const READY: &str = "session.account.getActive";
const COPILOT: Option<ProviderId> = Some(ProviderId::Copilot);

fn asking(agent: &Arc<Agent>) -> mpsc::Receiver<AgentEvent> {
    let (tx, rx) = mpsc::channel(8);
    let agent = agent.clone();
    tokio::spawn(async move { agent.ask(drill(false), COPILOT, tx).await });
    rx
}

async fn view(events: &mut mpsc::Receiver<AgentEvent>) {
    loop {
        match events.recv().await.unwrap() {
            AgentEvent::Thinking { .. } => {}
            AgentEvent::View { view, coming } => {
                assert_eq!(Some(coming.unwrap().provider), COPILOT);
                assert_eq!(view.provenance, Provenance::Local);
                assert!(view.words.is_none());
                assert_eq!(view.cards[0].items[0].id.as_str(), "mail-one");
                return;
            }
            _ => panic!("Expected the local view first"),
        }
    }
}

async fn sentence(events: &mut mpsc::Receiver<AgentEvent>, expected: &str) {
    let event = events.recv().await.unwrap();
    let AgentEvent::Said {
        model: name,
        sentence,
    } = event
    else {
        panic!("Expected {expected:?}, got {event:?}")
    };
    assert_eq!(name, model(ProviderId::Copilot));
    assert_eq!(sentence.text, expected);
    assert_eq!(sentence.about[0].title, "Brass hinges");
}

async fn end(mut events: mpsc::Receiver<AgentEvent>, problem: Option<NoticeReason>) -> Timing {
    if let Some(reason) = problem {
        let AgentEvent::Notice { notice } = events.recv().await.unwrap() else {
            panic!("Expected a notice")
        };
        assert_eq!(notice.reason, reason);
    }
    let AgentEvent::Done { timing, .. } = events.recv().await.unwrap() else {
        panic!("Expected Done without another view or repeated words")
    };
    assert!(events.recv().await.is_none());
    timing
}

fn delta(text: &str) -> Act {
    Act::Tell(
        "assistant.message_delta",
        json!({"messageId":"said","deltaContent":text}),
    )
}

#[tokio::test]
async fn one_warm_program_two_fresh_conversations_and_a_six_second_model() {
    let slow = vec![
        Act::Pause(Duration::from_secs(6)),
        Act::Speak(&[FIRST]),
        Act::Pause(Duration::from_millis(200)),
    ];
    let next = vec![Act::Speak(&[SECOND])];
    let cli = StandIn::new(&[(ASKING, Play(vec![slow, next]))]);
    let agent = Arc::new(agent());
    let start = agent.kernel.uptime_us();
    for _ in 0..100 {
        agent.warm(COPILOT);
    }
    assert!(cli.state().calls.is_empty());
    cli.until(|s| s.all("connect").count() == 1).await;
    let program = agent.elapsed(start);
    cli.until(|s| s.all(READY).count() == 1).await;
    let ready = agent.elapsed(start);
    let before = cli.state();
    assert_eq!(before.all(ASKING).count(), 0);
    assert_eq!(before.kept.len(), 1);
    let start = agent.kernel.uptime_us();
    let mut first = asking(&agent);
    view(&mut first).await;
    let local = agent.elapsed(start);
    assert!(local < 100.0, "view took {local} ms");
    sentence(&mut first, "Theo needs a decision.").await;
    let words = agent.elapsed(start);
    assert!(words >= 6_000.0);
    assert_eq!(cli.state().all("session.delete").count(), 0);

    // The first turn has not finished yet.
    let start = agent.kernel.uptime_us();
    let mut second = asking(&agent);
    view(&mut second).await;
    let second_local = agent.elapsed(start);
    sentence(&mut second, "It is about air freight.").await;
    let second_words = agent.elapsed(start);
    let timing = end(first, None).await;
    assert!(timing.words_ms.unwrap() >= 6_000.0);
    end(second, None).await;
    eprintln!(
        "Copilot stand-in, 20 ms per RPC: start {program:.1} ms, ready {ready:.1} ms from warm; \
         slow view {local:.1} ms, first line {words:.1} ms; next view {second_local:.1} ms, \
         first line {second_words:.1} ms"
    );
    cli.until(|s| s.all(READY).count() == 3).await;
    let state = cli.state();
    assert_eq!(state.all("connect").count(), 1);
    let created: Vec<_> = state
        .all("session.create")
        .map(|s| &s["sessionId"])
        .collect();
    let used: Vec<_> = state.all(ASKING).map(|s| &s["sessionId"]).collect();
    assert_eq!(used, created[..2]);
    assert_ne!(used[0], used[1]);
    assert_eq!(state.kept.len(), 1);
    assert!(state.kept.contains(created[2].as_str().unwrap()));
    drop(agent);
    cli.until(|s| s.ended).await;
    assert!(cli.state().kept.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_idle_program_is_replaced_but_a_lost_turn_is_never_replayed() {
    let half = vec![
        delta(FIRST),
        delta("{\"says\":\"Incomplete"),
        Act::Pause(Duration::from_millis(100)),
        Act::Die,
    ];
    let next = vec![Act::Speak(&[SECOND])];
    let cli = StandIn::new(&[(ASKING, Play(vec![half, next]))]);
    let agent = Arc::new(agent());
    agent.warm(COPILOT);
    cli.until(|s| s.all(READY).count() == 1).await;
    cli.die.notify_one();
    cli.until(|s| s.ended).await;
    let mut first = asking(&agent);
    view(&mut first).await;
    sentence(&mut first, "Theo needs a decision.").await;
    end(first, Some(NoticeReason::ProviderUnreachable)).await;
    assert_eq!(cli.state().all(ASKING).count(), 1);
    let mut second = asking(&agent);
    view(&mut second).await;
    sentence(&mut second, "It is about air freight.").await;
    end(second, None).await;
    assert_eq!(cli.state().all("connect").count(), 3);
    agent.warm(None);
    cli.until(|s| s.ended).await;
}

#[tokio::test(start_paused = true)]
async fn a_refused_deletion_does_not_swallow_the_next_question() {
    let cli = StandIn::new(&[("session.delete", unsuccessful())]);
    let agent = Arc::new(agent());
    for _ in 0..2 {
        let mut events = asking(&agent);
        view(&mut events).await;
        sentence(&mut events, "Theo needs a decision.").await;
        end(events, Some(NoticeReason::Internal)).await;
    }
    assert_eq!(cli.state().all(ASKING).count(), 2);
    agent.warm(None);
    cli.until(|s| s.ended).await;
}

#[tokio::test(start_paused = true)]
async fn a_closed_window_sign_out_or_switch_stops_a_speaking_session() {
    for stop in ["close", "sign out", "switch"] {
        let cli = StandIn::new(&[(ASKING, Play(vec![vec![delta(FIRST), Act::Hang]]))]);
        let agent = Arc::new(agent());
        let mut events = asking(&agent);
        view(&mut events).await;
        sentence(&mut events, "Theo needs a decision.").await;
        if stop == "close" {
            drop(events);
            cli.until(|s| s.all("session.abort").count() == 1).await;
            agent.warm(None);
        } else {
            if stop == "sign out" {
                agent.disconnect(ProviderId::Copilot).await.unwrap();
            } else {
                agent.warm(Some(ProviderId::Claude));
            }
            end(events, Some(NoticeReason::ProviderRejected)).await;
        }
        cli.until(|s| s.ended).await;
        let state = cli.state();
        assert_eq!(state.all("session.abort").count(), 1);
        assert!(state.kept.is_empty(), "left on {stop}: {:?}", state.calls);
    }
}

#[tokio::test(start_paused = true)]
async fn shutdown_waits_for_empty_and_speaking_conversations_and_rejects_late_work() {
    for stop in ["idle", "speaking", "just switched"] {
        let half = vec![delta(FIRST), delta("{\"says\":\"Unfinished"), Act::Hang];
        let cli = StandIn::new(&[
            (ASKING, Play(vec![half])),
            ("session.delete", Late(Duration::from_millis(200))),
        ]);
        let agent = Arc::new(agent());
        agent.warm(COPILOT);
        cli.until(|s| s.all(READY).count() == 1).await;
        let speaking = if stop == "speaking" {
            let mut events = asking(&agent);
            view(&mut events).await;
            sentence(&mut events, "Theo needs a decision.").await;
            cli.until(|s| s.all(READY).count() == 2).await;
            Some(events)
        } else {
            None
        };
        if stop == "just switched" {
            agent.warm(None);
        }
        let closing = agent.close_questions();
        tokio::pin!(closing);
        tokio::select! {
            () = &mut closing => panic!("Stopped before deleting the {stop} conversation"),
            () = cli.until(|s| s.all("session.detach").next().is_some()) => {}
        }
        // A glance or question already on its way can't reopen the program.
        agent.warm(COPILOT);
        let mut late = asking(&agent);
        view(&mut late).await;
        end(late, Some(NoticeReason::ProviderUnreachable)).await;
        timeout(Duration::from_secs(3), closing).await.unwrap();
        let state = cli.state();
        assert!(
            state.ended && state.kept.is_empty(),
            "{stop}: {:?}",
            state.calls
        );
        assert_eq!(state.all("connect").count(), 1);
        assert_eq!(
            state.all("session.abort").count(),
            usize::from(speaking.is_some())
        );
        if let Some(events) = speaking {
            end(events, Some(NoticeReason::ProviderUnreachable)).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_shutdown_deadline_ends_a_program_that_never_confirms_deletion() {
    let cli = StandIn::new(&[("session.delete", Silence)]);
    let agent = agent();
    agent.warm(COPILOT);
    cli.until(|s| s.all(READY).count() == 1).await;
    let closing = timeout(Duration::from_secs(3), agent.close_questions());
    assert!(closing.await.is_err());
    assert_eq!(cli.state().all("session.delete").count(), 1);
    timeout(Duration::from_millis(10), cli.until(|s| s.ended))
        .await
        .expect("The deadline must kill the program, not leave it waiting for the CLI");
}

#[tokio::test(start_paused = true)]
async fn a_partial_answer_keeps_both_the_interruption_and_an_unconfirmed_deletion() {
    for (stop, problem, reason) in [
        (
            "time out",
            Problem::Timeout,
            NoticeReason::ProviderUnreachable,
        ),
        ("limit", Problem::RateLimit, NoticeReason::UsageLimit),
        (
            "sign out",
            Problem::Disconnected,
            NoticeReason::ProviderRejected,
        ),
    ] {
        let mut acts = vec![delta(FIRST), delta(SECOND.trim_end())];
        if stop == "limit" {
            acts.push(Act::Tell("session.error", json!({"statusCode":429})));
        }
        acts.push(Act::Hang);
        let cli = StandIn::new(&[
            (ASKING, Play(vec![acts])),
            ("session.delete", unsuccessful()),
        ]);
        let agent = Arc::new(agent());
        let mut events = asking(&agent);
        view(&mut events).await;
        sentence(&mut events, "Theo needs a decision.").await;
        if stop == "sign out" {
            agent.disconnect(ProviderId::Copilot).await.unwrap();
        }
        let AgentEvent::Notice { notice } = events.recv().await.unwrap() else {
            panic!("Expected one notice, not an unterminated line")
        };
        assert_eq!(notice.reason, reason);
        assert!(notice.detail.contains(&problem.to_string()), "{stop}");
        assert!(
            notice.detail.contains(&Problem::Undeleted.to_string()),
            "{stop}"
        );
        assert!(end(events, None).await.words_ms.is_some());
        assert_eq!(cli.state().all(ASKING).count(), 1);
        assert_eq!(cli.state().all("session.abort").count(), 1);
        agent.warm(None);
        cli.until(|s| s.ended).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_start_holds_off_typing_for_thirty_seconds_but_never_a_question() {
    for step in ["connect", READY] {
        let cli = StandIn::new(&[(step, Refuse)]);
        let agent = Arc::new(agent());
        agent.warm(COPILOT);
        cli.until(|s| s.ended).await;
        for _ in 0..29 {
            agent.warm(COPILOT);
            sleep(Duration::from_secs(1)).await;
        }
        assert_eq!(cli.state().all("connect").count(), 1);
        sleep(Duration::from_secs(2)).await;
        agent.warm(COPILOT);
        cli.until(|s| s.ended && s.all("connect").count() == 2)
            .await;
        assert!(cli.state().kept.is_empty());

        let recovered = StandIn::new(&[]);
        let mut events = asking(&agent);
        view(&mut events).await;
        timeout(
            Duration::from_secs(1),
            sentence(&mut events, "Theo needs a decision."),
        )
        .await
        .unwrap();
        end(events, None).await;
        drop(agent);
        recovered.until(|s| s.ended).await;
        assert!(recovered.state().kept.is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn activity_extends_the_ten_minutes_but_disconnected_typing_never_starts_a_program() {
    let cli = StandIn::new(&[]);
    let agent = agent();
    agent.warm(COPILOT);
    cli.until(|s| s.all(READY).count() == 1).await;
    sleep(Duration::from_secs(599)).await;
    agent.warm(COPILOT);
    sleep(Duration::from_secs(599)).await;
    assert!(!cli.state().ended);
    sleep(Duration::from_secs(2)).await;
    cli.until(|s| s.ended).await;
    assert!(cli.state().kept.is_empty());
    agent.disconnect(ProviderId::Copilot).await.unwrap();
    agent.warm(COPILOT);
    sleep(Duration::from_secs(1)).await;
    assert_eq!(cli.state().all("connect").count(), 1);
}

#[tokio::test(start_paused = true)]
async fn invalid_lines_do_not_use_up_the_room_or_make_a_second_turn() {
    let bad = "rubbish\n[\"Not an object.\",[\"mail-one\"]]\n\
        {\"says\":\"Not supported.\",\"about\":[\"other\"]}\n\
        {\"says\":\"Two sentences. Not one.\",\"about\":[\"mail-one\"]}\n";
    let invalid = vec![delta(bad)];
    let mixed = vec![
        delta(bad),
        delta("{\"says\":\"Twice.\",\"about\":[\"mail-one\",\"mail-one\"]}\n"),
        delta(&format!(
            "{{\"says\":\"{}\",\"about\":[\"mail-one\"]}}\n",
            "x".repeat(241)
        )),
        delta("{\"says\":\"Theo needs a "),
        delta("decision.\",\"about\":[\"mail-one\"]}\r\n"),
    ];
    let cli = StandIn::new(&[(ASKING, Play(vec![invalid, mixed]))]);
    let agent = Arc::new(agent());
    let mut events = asking(&agent);
    view(&mut events).await;
    let timing = end(events, Some(NoticeReason::InvalidView)).await;
    assert!(timing.words_ms.is_none());
    let mut events = asking(&agent);
    view(&mut events).await;
    sentence(&mut events, "Theo needs a decision.").await;
    end(events, None).await;
    assert_eq!(cli.state().all(ASKING).count(), 2);
    agent.warm(None);
    cli.until(|s| s.ended).await;
}
