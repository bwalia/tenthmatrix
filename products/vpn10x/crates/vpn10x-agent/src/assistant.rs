//! Talking to the control plane's assistant, for administrators.
//!
//! A thin client. The assistant proposes; `decide` is a separate call made only
//! when a person says yes, and the control plane carries out what it stored,
//! not anything sent from here.

use crate::client::{auth_headers, ControlClient};
use crate::state::AgentState;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use uuid::Uuid;

/// Longer than the control plane allows itself, so its explanation arrives.
const TIMEOUT: Duration = Duration::from_secs(190);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reply {
    pub conversation_id: Uuid,
    pub text: String,
    pub proposals: Vec<Proposal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proposal {
    pub id: Uuid,
    pub summary: String,
    pub status: String,
    pub change: Value,
    #[serde(default)]
    pub result: Option<Vec<Outcome>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub subject: String,
    pub ok: bool,
    pub message: String,
}

impl ControlClient {
    /// Whether this person may use an assistant here. Anything short of a clear
    /// yes is a no: members, older control planes and unreachable ones alike.
    pub async fn assistant_available(&self, state: &AgentState) -> bool {
        let me = async {
            let response = self
                .http
                .get(endpoint(state, "admin/me"))
                .headers(auth_headers(state)?)
                .timeout(Duration::from_secs(10))
                .send()
                .await?;
            answer(response).await
        };
        matches!(me.await, Ok(me) if me["assistant"] == true)
    }

    pub async fn assistant_ask(
        &self,
        state: &AgentState,
        conversation: Option<Uuid>,
        message: &str,
    ) -> Result<Reply> {
        let body = serde_json::json!({ "conversation_id": conversation, "message": message });
        let answer = self
            .assistant_post(state, "assistant/messages", &body)
            .await?;
        serde_json::from_value(answer).context("could not read the assistant's reply")
    }

    /// Confirm a proposal, and learn what came of it.
    pub async fn assistant_confirm(&self, state: &AgentState, id: Uuid) -> Result<Proposal> {
        let path = format!("assistant/actions/{id}/confirm");
        let answer = self
            .assistant_post(state, &path, &serde_json::json!({}))
            .await?;
        serde_json::from_value(answer).context("could not read the outcome")
    }

    pub async fn assistant_reject(&self, state: &AgentState, id: Uuid) -> Result<()> {
        let path = format!("assistant/actions/{id}/reject");
        self.assistant_post(state, &path, &serde_json::json!({}))
            .await
            .map(|_| ())
    }

    async fn assistant_post(&self, state: &AgentState, path: &str, body: &Value) -> Result<Value> {
        let response = self
            .http
            .post(endpoint(state, path))
            .headers(auth_headers(state)?)
            .timeout(TIMEOUT)
            .json(body)
            .send()
            .await
            .context("the control plane could not be reached")?;
        answer(response).await
    }
}

fn endpoint(state: &AgentState, path: &str) -> String {
    format!("{}/api/v1/{path}", state.control_url.trim_end_matches('/'))
}

/// The body, or the control plane's own words for what went wrong.
async fn answer(response: reqwest::Response) -> Result<Value> {
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    match (status.as_u16(), body["message"].as_str()) {
        (401, _) => anyhow::bail!("your sign-in has ended; sign in again"),
        (403, _) => anyhow::bail!("the assistant is for administrators"),
        (_, Some(message)) => anyhow::bail!("{message}"),
        _ => anyhow::bail!("the control plane answered {status}"),
    }
}
