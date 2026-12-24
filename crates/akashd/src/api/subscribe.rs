//! One response for the whole window. Dropping it releases the readers,
//! not the work they were observing.

use std::collections::HashSet;

use akash_live::{Error, Workspace};
use akash_proto::{StreamEvent, StreamRequest, TerminalCursor, TerminalEvent, TerminalOutput};
use axum::{
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::stream::{self, BoxStream, SelectAll, StreamExt};

use super::{Shared, live, memory, run};
use crate::{
    reply::{Body, Fault, Reply},
    world,
};

type Sources = SelectAll<BoxStream<'static, StreamEvent>>;

pub(super) async fn subscribe(
    State(s): Shared,
    Body(request): Body<StreamRequest>,
) -> Reply<Response> {
    let mut sources = Sources::new();
    terminals(&s.live, request.terminals, &mut sources)?;
    if !request.files.is_empty() {
        let files = s.live.subscribe_files(request.files)?;
        sources.push(
            stream::unfold(files, |mut files| async move {
                let event = files.next_event().await?;
                Some((StreamEvent::File { event }, files))
            })
            .boxed(),
        );
    }
    if request.world {
        sources.push(
            world::follow(s.clone())
                .map(|()| StreamEvent::World)
                .boxed(),
        );
    }
    if let Some(cursor) = request.runs {
        sources.push(run::follow(s.clone(), cursor));
    }
    if request.memory {
        sources.push(memory::follow(s.clone()));
    }
    if request.pulls {
        sources.push(live::pulls::follow(s.clone()));
    }
    if request.checkpoints {
        sources.push(
            stream::unfold(s.live.follow_checkpoints(), |mut listener| async move {
                let (works, trouble) = listener.next_event().await?;
                Some((StreamEvent::Checkpoints { works, trouble }, listener))
            })
            .boxed(),
        );
    }
    if request.machine {
        let readings = super::wait(s, |services| {
            services.kernel.subscribe_machine().map_err(|error| {
                tracing::error!(%error, "could not start machine readings");
                Fault::internal()
            })
        })
        .await?;
        sources.push(
            stream::unfold(readings, |mut readings| async move {
                let reading = readings.next().await?;
                Some((StreamEvent::Machine { reading }, readings))
            })
            .boxed(),
        );
    }
    if sources.is_empty() {
        return Err(Fault::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose something to follow.",
        ));
    }
    let lines = sources.map(|event| {
        serde_json::to_vec(&event).map(|mut json| {
            json.push(b'\n');
            json
        })
    });
    Ok((
        [(header::CONTENT_TYPE, "application/x-ndjson")],
        axum::body::Body::from_stream(lines),
    )
        .into_response())
}

fn terminals(live: &Workspace, cursors: Vec<TerminalCursor>, sources: &mut Sources) -> Reply<()> {
    let mut ids = HashSet::new();
    if cursors.len() > 16 || cursors.iter().any(|c| !ids.insert(&c.session_id)) {
        return Err(Fault::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose at most 16 different terminals.",
        ));
    }
    for cursor in cursors {
        let session_id = cursor.session_id.clone();
        match live.listen(cursor) {
            Ok(reader) => sources.push(
                stream::unfold(reader, move |mut reader| {
                    let session_id = session_id.clone();
                    async move {
                        let event = reader.next_event().await?;
                        Some((StreamEvent::Terminal { session_id, event }, reader))
                    }
                })
                .boxed(),
            ),
            // A stale pin must not take down the other sources in the window.
            Err(Error::Ended) => sources.push(
                stream::once(async move {
                    StreamEvent::Terminal {
                        session_id,
                        event: TerminalEvent {
                            seq: 0,
                            event: TerminalOutput::Ended,
                        },
                    }
                })
                .boxed(),
            ),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
