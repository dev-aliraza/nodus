//! The board tools' rail tools, as the core backs them (RAIL-130…RAIL-134,
//! RAIL-150): the board does their work, and tickets put on a rail or taken
//! off step it, so the ready ones start at once (RAIL-053); a rail's
//! brain's tools step it too, and its retries are delivered (`brain.rs`).

use std::sync::Weak;

use serde_json::Value;

use crate::Nodus;
use crate::nodus::Inner;

/// What steps a board's rails for the board tools.
pub(crate) struct CoreRailTools(pub(crate) Weak<Inner>);

impl nodus_tools::RailTools for CoreRailTools {
    fn tickets_changed(&self, project_id: &str) {
        if let Some(core) = self.0.upgrade() {
            core.poke_rails(project_id);
        }
    }

    fn brain_tool<'a>(
        &'a self,
        brain: &'a str,
        tool: &'a str,
        args: &'a Value,
    ) -> nodus_tools::BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let inner = self.0.upgrade().ok_or_else(|| "Nodus is closing".to_owned())?;
            let nodus = Nodus { inner };
            nodus.on_core(nodus.brain_tool(brain, tool, args)).await
        })
    }
}
