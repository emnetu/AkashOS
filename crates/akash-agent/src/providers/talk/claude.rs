//! How Claude writes a conversation down: messages made of blocks, each block sent in pieces.

use std::{collections::BTreeMap, mem};

use akash_run::{Answer, INSTRUCTIONS, tools};
use serde_json::{Value, json};

use super::{ANSWER_TOKENS, Called, Dialect, Fault, Halt, Problem, Said, Sign, fault::told};

#[derive(Default)]
pub(super) struct Claude {
    blocks: BTreeMap<u64, Block>,
    /// Why the model stopped.
    reason: String,
}

struct Block {
    content: Value,
    /// The input of a call, which is only JSON once it is whole.
    input: String,
}

impl Dialect for Claude {
    const PATH: &str = "messages";

    fn request(model: &str, _: bool, past: &[Value]) -> Value {
        let tool = |tool: akash_run::Tool| {
            json!({
                "name": tool.name, "description": tool.description, "input_schema": tool.input,
            })
        };
        json!({
            "model": model, "max_tokens": ANSWER_TOKENS, "stream": true,
            "system": INSTRUCTIONS,
            "tools": tools().into_iter().map(tool).collect::<Vec<_>>(),
            "messages": past,
            // What it has read before costs a tenth.
            "cache_control": { "type": "ephemeral" },
        })
    }

    fn results(results: Vec<(String, Answer)>) -> Vec<Value> {
        let result = |(id, answer): (String, Answer)| {
            json!({
                "type": "tool_result", "tool_use_id": id,
                "content": answer.text, "is_error": answer.refused,
            })
        };
        let content: Vec<Value> = results.into_iter().map(result).collect();
        vec![json!({ "role": "user", "content": content })]
    }

    fn hear(&mut self, mut event: Value) -> Result<Sign, Fault> {
        let index = event["index"].as_u64().unwrap_or_default();
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => return Ok(Sign::Began),
            "content_block_start" => {
                let content = event["content_block"].take();
                let input = String::new();
                self.blocks.insert(index, Block { content, input });
            }
            "content_block_delta" => return self.add(index, &event["delta"]),
            "message_delta" => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    self.reason = reason.into();
                }
            }
            "message_stop" => return self.whole().map(Sign::Whole),
            "error" => return Err(told(&event)),
            _ => {}
        }
        Ok(Sign::Life)
    }
}

impl Claude {
    fn add(&mut self, index: u64, delta: &Value) -> Result<Sign, Fault> {
        let block = self.blocks.get_mut(&index).ok_or(Problem::Interrupted)?;
        let piece = |field: &str| delta[field].as_str().ok_or(Problem::Interrupted);
        match delta["type"].as_str().unwrap_or_default() {
            "text_delta" => {
                let words = piece("text")?;
                append(&mut block.content["text"], words);
                return Ok(Sign::Words(index, words.into()));
            }
            "input_json_delta" => block.input.push_str(piece("partial_json")?),
            "thinking_delta" => append(&mut block.content["thinking"], piece("thinking")?),
            "signature_delta" => block.content["signature"] = piece("signature")?.into(),
            _ => {}
        }
        Ok(Sign::Life)
    }

    fn whole(&mut self) -> Result<Said, Fault> {
        match self.reason.as_str() {
            "end_turn" | "stop_sequence" | "pause_turn" | "tool_use" => {}
            "refusal" => return Err(Fault::Lasting(Halt::Declined)),
            "model_context_window_exceeded" => return Err(Fault::Lasting(Halt::TooLong)),
            _ => return Err(Fault::CutOff),
        }
        let mut said = Said::default();
        let mut content = Vec::new();
        let mut spoke = false;
        for mut block in mem::take(&mut self.blocks).into_values() {
            match block.content["type"].as_str().unwrap_or_default() {
                "tool_use" => said.calls.push(block.call()?),
                "text" => {
                    let text = block.content["text"].as_str().unwrap_or_default();
                    // It doesn't take back what it can send itself.
                    if text.trim().is_empty() {
                        continue;
                    }
                    spoke = true;
                }
                _ => {}
            }
            content.push(block.content);
        }
        if said.calls.is_empty() == (self.reason == "tool_use") {
            return Err(Fault::CutOff);
        }
        // Thoughts alone aren't an answer, and it doesn't take them back either.
        if spoke || !said.calls.is_empty() {
            let message = json!({ "role": "assistant", "content": content });
            said.items.push(message);
        }
        Ok(said)
    }
}

impl Block {
    fn call(&mut self) -> Result<Called, Fault> {
        if !self.input.is_empty() {
            let input = serde_json::from_str(&self.input);
            self.content["input"] = input.map_err(|_| Fault::CutOff)?;
        }
        let field = |name: &str| self.content[name].as_str().ok_or(Fault::CutOff);
        Ok(Called {
            id: field("id")?.into(),
            name: field("name")?.into(),
            input: self.content["input"].clone(),
        })
    }
}

fn append(text: &mut Value, piece: &str) {
    match text {
        Value::String(text) => text.push_str(piece),
        none => *none = piece.into(),
    }
}
