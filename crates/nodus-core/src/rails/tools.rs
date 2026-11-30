//! The board tools' rail tools, as the core backs them (RAIL-130…RAIL-133):
//! the board does their work, and tickets put on a rail step it, so the
//! ready ones start at once (RAIL-053).

use std::sync::Weak;

use crate::nodus::Inner;

/// What steps a board's rails for the board tools.
pub(crate) struct CoreRailTools(pub(crate) Weak<Inner>);

impl nodus_tools::RailTools for CoreRailTools {
    fn tickets_added(&self, project_id: &str) {
        if let Some(core) = self.0.upgrade() {
            core.poke_rails(project_id);
        }
    }
}
