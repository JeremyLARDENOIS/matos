use matos_common::CoreError;

use super::{Runner, RunnerId};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait RunnerRepository: Send {
    /// Records an announcement: a new runner, or a known one seen again.
    fn upsert(&mut self, runner: &Runner) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Every runner that ever announced itself, by id.
    fn list(&mut self) -> impl Future<Output = Result<Vec<Runner>, CoreError>> + Send;

    fn find(
        &mut self,
        id: &RunnerId,
    ) -> impl Future<Output = Result<Option<Runner>, CoreError>> + Send;
}
