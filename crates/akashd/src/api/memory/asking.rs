//! Keep explicit saves and personal answers local, off the pinnable canvas.

use akash_memory::{Error, Memories};
use akash_proto::{
    AgentEvent, Ask, AskMemory, AskRequest, Confidence, MemoryAnswer, MemoryInput, Notice,
    NoticeReason, ProviderId, Recall, Remember, Stage, Timing,
};
use tokio::sync::{mpsc, watch};

use crate::{Services, reply::Reply};

pub(in crate::api) enum Answer {
    Ordinary,
    With(Recall, watch::Receiver<()>),
    Local(String, Option<MemoryAnswer>),
}

pub(in crate::api) fn prepare(s: &Services, request: &AskRequest, local: bool) -> Reply<Answer> {
    let Ask::Request { request: line } = &request.ask else {
        return Ok(Answer::Ordinary);
    };
    let context = request
        .memory
        .as_ref()
        .filter(|m| m.input == MemoryInput::Typed);
    let trimmed = line.trim();
    if let Some((start, rest)) = trimmed.split_at_checked("remember this".len())
        && start.eq_ignore_ascii_case("remember this")
        && (rest.is_empty() || rest.starts_with([' ', ':', ',']))
    {
        return remember(s, context, rest.trim_start_matches([' ', ':', ',']));
    }
    let Some(context) = context else {
        return Ok(Answer::Ordinary);
    };
    if !akash_cards::typed_text(line, akash_cards::MAX_REQUEST) {
        return Ok(Answer::Ordinary);
    }
    let recall = s
        .memories
        .recall(line, context.scope.project(), &context.related)?;
    let lower = trimmed.to_ascii_lowercase();
    let revisit = [
        "what about that",
        "remind me",
        "do you remember",
        "what did we",
        "what was that",
        "what did i",
        "who is my",
        "what do i prefer",
    ]
    .iter()
    .any(|start| lower.starts_with(start));
    let confidence = recall.confidence;
    if let Some(question) = recall.question {
        return if revisit || confidence != Confidence::None {
            Ok(Answer::Local(
                question,
                Some(MemoryAnswer::Clarify { confidence }),
            ))
        } else {
            Ok(Answer::Ordinary)
        };
    }
    let Some(best) = recall.memories.first() else {
        return Ok(Answer::Ordinary);
    };
    if revisit || local && trimmed.ends_with('?') {
        let detail = if best.guessed {
            format!("My guess: {}", best.sentence)
        } else {
            best.sentence.clone()
        };
        return Ok(Answer::Local(
            detail,
            Some(MemoryAnswer::Matched {
                ids: vec![best.id.clone()],
                confidence,
                sent_to: None,
            }),
        ));
    }
    if local {
        Ok(Answer::Ordinary)
    } else {
        Ok(Answer::With(recall, s.conversation.cancellation()))
    }
}

fn remember(s: &Services, context: Option<&AskMemory>, sentence: &str) -> Reply<Answer> {
    if !s.memories.consent()?.enabled {
        let off = Memories::not_saved();
        return Ok(Answer::Local(
            off.message,
            off.offer.map(|offer| MemoryAnswer::Off { offer }),
        ));
    }
    let Some(context) = context else {
        return Ok(Answer::Local(
            "I can only remember words typed in the asking field.".into(),
            None,
        ));
    };
    let fact = Remember {
        sentence: sentence.into(),
        scope: context.scope.clone(),
        related: context.related.clone(),
        expires_ms: None,
    };
    match s.memories.remember(fact) {
        Ok(saved) => {
            s.conversation.saved(std::slice::from_ref(&saved));
            Ok(Answer::Local(
                saved.message,
                Some(MemoryAnswer::Saved {
                    id: saved.memory.id,
                    undo: saved.undo,
                }),
            ))
        }
        Err(error @ (Error::Secret | Error::Invalid | Error::Full)) => {
            Ok(Answer::Local(error.to_string(), None))
        }
        Err(error) => Err(error.into()),
    }
}

impl Answer {
    pub(in crate::api) async fn send(
        self,
        s: &Services,
        request: AskRequest,
        provider: Option<ProviderId>,
        out: mpsc::Sender<AgentEvent>,
    ) {
        let (detail, memory) = match self {
            Self::Ordinary => return s.agent.ask(request, provider, out).await,
            Self::With(recall, mut changed) => tokio::select! {
                biased;
                _ = changed.changed() => ("Your memories changed. Ask again to use the current ones.".into(), None),
                () = s.agent.ask_with_memory(request, provider, recall, out.clone()) => return,
            },
            Self::Local(detail, memory) => {
                let _ = out
                    .send(AgentEvent::Thinking {
                        stage: Stage::Listening,
                    })
                    .await;
                (detail, memory)
            }
        };
        let notice = Notice {
            reason: NoticeReason::Memory,
            title: "Memory".into(),
            detail,
            can_compose_locally: false,
            next: None,
        };
        if out.send(AgentEvent::Notice { notice }).await.is_ok() {
            let _ = out
                .send(AgentEvent::Done {
                    timing: Timing::default(),
                    memory,
                })
                .await;
        }
    }
}
