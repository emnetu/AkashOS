//! How OpenAI writes a conversation down: a list of items, each of them whole when it is done.

use std::{collections::BTreeMap, iter::once, mem};

use akash_run::{Answer, INSTRUCTIONS, tools};
use serde_json::{Value, json};

use super::{ANSWER_TOKENS, Called, Dialect, Fault, Halt, Problem, Said, Sign, fault::told};

#[derive(Default)]
pub(super) struct Gpt {
    items: BTreeMap<u64, Value>,
}

impl Dialect for Gpt {
    const PATH: &str = "responses";

    fn request(model: &str, key: bool, past: &[Value]) -> Value {
        let function = |tool: akash_run::Tool| {
            json!({
                "type": "function", "name": tool.name, "description": tool.description,
                "parameters": tool.input,
            })
        };
        // Only as the first item do instructions stay in the cache.
        let instructions = json!({ "role": "developer", "content": INSTRUCTIONS });
        let mut body = json!({
            "model": model, "store": false, "stream": true,
            "input": once(&instructions).chain(past).collect::<Vec<_>>(),
            // A ChatGPT plan takes functions only as part of a group.
            "tools": [{
                "type": "namespace", "name": "project",
                "description": "Your copy of the project, and the person you work for.",
                "tools": tools().into_iter().map(function).collect::<Vec<_>>(),
            }],
        });
        // A plan has a limit of its own and refuses this one.
        if key {
            body["max_output_tokens"] = ANSWER_TOKENS.into();
        }
        body
    }

    fn results(results: Vec<(String, Answer)>) -> Vec<Value> {
        let result = |(id, answer): (String, Answer)| json!({ "type": "function_call_output", "call_id": id, "output": answer.text });
        results.into_iter().map(result).collect()
    }

    fn hear(&mut self, mut event: Value) -> Result<Sign, Fault> {
        let index = event["output_index"].as_u64().unwrap_or_default();
        match event["type"].as_str().unwrap_or_default() {
            "response.output_item.added" => return Ok(Sign::Began),
            "response.output_text.delta" => {
                let words = event["delta"].as_str().ok_or(Problem::Interrupted)?;
                return Ok(Sign::Words(index, words.into()));
            }
            "response.output_item.done" => {
                self.items.insert(index, event["item"].take());
            }
            "response.completed" => return self.whole().map(Sign::Whole),
            "response.incomplete" => {
                let details = &event["response"]["incomplete_details"];
                return Err(match details["reason"].as_str() {
                    Some("content_filter") => Fault::Lasting(Halt::Declined),
                    _ => Fault::CutOff,
                });
            }
            "response.refusal.delta" | "response.refusal.done" => {
                return Err(Fault::Lasting(Halt::Declined));
            }
            "response.failed" | "error" => return Err(told(&event)),
            _ => {}
        }
        Ok(Sign::Life)
    }
}

impl Gpt {
    fn whole(&mut self) -> Result<Said, Fault> {
        let mut said = Said::default();
        let mut spoke = false;
        for item in mem::take(&mut self.items).into_values() {
            match item["type"].as_str().unwrap_or_default() {
                "function_call" => said.calls.push(call(&item)?),
                "message" => spoke = true,
                _ => {}
            }
            said.items.push(item);
        }
        // It doesn't take thoughts back without what they led to.
        if !spoke && said.calls.is_empty() {
            said.items.clear();
        }
        Ok(said)
    }
}

fn call(item: &Value) -> Result<Called, Fault> {
    let field = |name: &str| item[name].as_str().ok_or(Fault::CutOff);
    Ok(Called {
        id: field("call_id")?.into(),
        name: field("name")?.into(),
        input: serde_json::from_str(field("arguments")?).map_err(|_| Fault::CutOff)?,
    })
}
