//! Questions to the service that can wait a moment for their turn.

use leptos::prelude::*;
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen_futures::JsFuture;
use web_sys::AbortSignal;

use crate::live::{self, Refused};

/// How often to ask again when the service had to put a question aside.
pub const TRIES: u8 = 20;
/// It looks into one repository at a time, and a large one takes a while.
const PAUSE_MS: i32 = 80;
const LONGEST_MS: i32 = 400;

/// Asks, and asks again for as long as too much goes on.
pub async fn ask<A: DeserializeOwned>(
    path: &str,
    question: &impl Serialize,
    signal: Option<&AbortSignal>,
) -> Result<A, Refused> {
    let mut tries = 0;
    loop {
        match live::post(path, question, signal).await {
            Err(refused) if refused.status == Some(429) && tries < TRIES => {
                tries += 1;
                pause(tries).await;
            }
            answer => return answer,
        }
    }
}

/// Waits before a question is asked again, longer each time.
pub async fn pause(tries: u8) {
    wait((PAUSE_MS * i32::from(tries)).min(LONGEST_MS)).await;
}

pub async fn wait(ms: i32) {
    let wait = js_sys::Promise::new(&mut |done, _| {
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
    });
    let _ = JsFuture::from(wait).await;
}
