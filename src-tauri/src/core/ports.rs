//! What the rules need from outside. Whoever provides it is chosen where the app is put together.

use super::talk::{Digest, Send, Side, Topic, Turn, TurnState};
use super::task::Task;

/// Where a window's conversation and tasks are kept.
pub trait Records: std::marker::Send + Sync {
    /// All turns in the order they were said.
    fn turns(&self) -> Result<Vec<Turn>, String>;
    /// Adds what the user said, unless `request` was added before. Returns what is kept, and
    /// whether it is new.
    fn say(&self, request: &str, turn: Turn) -> Result<(Turn, bool), String>;
    fn set_turn(&self, id: &str, state: TurnState, error: Option<&str>) -> Result<(), String>;
    /// In one step: the user's turn `to` is done, `reply` follows, `task` begins, and `sends` wait.
    fn reply(
        &self,
        to: &str,
        reply: &Turn,
        task: Option<&Task>,
        sends: &[Send],
    ) -> Result<(), String>;
    /// All messages to agents in channels, in the order they were written.
    fn sends(&self) -> Result<Vec<Send>, String>;
    fn tasks(&self) -> Result<Vec<Task>, String>;
    /// Keeps the task as it now is. What it was before has to stay in the history.
    fn save_task(&self, task: &Task) -> Result<(), String>;
    /// Like `say`, and begins the side chat that `turn` is the first of.
    fn begin_side(&self, side: &Side, request: &str, turn: Turn) -> Result<(Turn, bool), String>;
    fn close_side(&self, id: &str, closed: bool) -> Result<(), String>;
    fn sides(&self) -> Result<Vec<Side>, String>;
    fn begin_topic(&self, topic: &Topic) -> Result<(), String>;
    fn topics(&self) -> Result<Vec<Topic>, String>;
    fn add_digest(&self, digest: &Digest) -> Result<(), String>;
    /// Of all conversations, oldest first.
    fn digests(&self) -> Result<Vec<Digest>, String>;
}
