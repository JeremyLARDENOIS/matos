use std::{future::Future, io, time::Duration};

use axum::{Router, http::StatusCode, routing::get};
use tokio::net::TcpListener;

const READY_TIMEOUT: Duration = Duration::from_secs(2);

pub async fn serve_health<F, Fut>(
    listener: TcpListener,
    ready: F,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()>
where
    F: Fn() -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = bool> + Send,
{
    serve_with_timeout(listener, ready, shutdown, READY_TIMEOUT).await
}

async fn serve_with_timeout<F, Fut>(
    listener: TcpListener,
    ready: F,
    shutdown: impl Future<Output = ()> + Send + 'static,
    timeout: Duration,
) -> io::Result<()>
where
    F: Fn() -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = bool> + Send,
{
    let app = Router::new()
        .route("/health/live", get(|| async { StatusCode::NO_CONTENT }))
        .route(
            "/health/ready",
            get(move || {
                let ready = ready.clone();
                async move {
                    match tokio::time::timeout(timeout, ready()).await {
                        Ok(true) => StatusCode::NO_CONTENT,
                        _ => StatusCode::SERVICE_UNAVAILABLE,
                    }
                }
            }),
        );
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
}

#[cfg(test)]
mod tests {
    use std::{future::pending, net::SocketAddr};

    use super::*;

    async fn start<F, Fut>(ready: F, timeout: Duration) -> SocketAddr
    where
        F: Fn() -> Fut + Clone + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve_with_timeout(listener, ready, pending(), timeout));
        addr
    }

    async fn status(addr: SocketAddr, path: &str) -> u16 {
        reqwest::get(format!("http://{addr}{path}"))
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    #[tokio::test]
    async fn live_answers_204_whatever_the_readiness() {
        let addr = start(|| async { false }, READY_TIMEOUT).await;
        assert_eq!(status(addr, "/health/live").await, 204);
    }

    #[tokio::test]
    async fn ready_follows_the_closure() {
        let up = start(|| async { true }, READY_TIMEOUT).await;
        let down = start(|| async { false }, READY_TIMEOUT).await;
        assert_eq!(status(up, "/health/ready").await, 204);
        assert_eq!(status(down, "/health/ready").await, 503);
    }

    #[tokio::test]
    async fn a_slow_ready_yields_503_after_the_timeout() {
        let addr = start(
            || async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                true
            },
            Duration::from_millis(100),
        )
        .await;
        let started = std::time::Instant::now();
        assert_eq!(status(addr, "/health/ready").await, 503);
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
