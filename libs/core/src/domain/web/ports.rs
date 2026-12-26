use super::{Page, PageError, PageUrl};
#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait PageReader: Send + Sync {
    fn read(&self, url: &PageUrl) -> impl Future<Output = Result<Page, PageError>> + Send;
}
