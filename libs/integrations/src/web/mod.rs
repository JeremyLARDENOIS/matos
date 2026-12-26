mod html;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use encoding_rs::{Encoding, UTF_8};
use matos_common::CoreError;
use matos_core::domain::integration::ConnectorFailure;
use matos_core::domain::web::{Page, PageError, PageLink, PageUrl, ports::PageReader};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, LOCATION, USER_AGENT};
use reqwest::{Client, Response, StatusCode, Url};
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::{NetworkPolicy, guard};

const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
const PAGE_MAX_BYTES: usize = 1024 * 1024;
const MAX_REDIRECTS: usize = 3;
const HOST_INTERVAL: Duration = Duration::from_secs(1);
const RENDER_TIMEOUT: Duration = Duration::from_secs(10);
const RENDERS: usize = 2;
const REASON_MAX_CHARS: usize = 200;
const AGENT: &str = concat!("matos/", env!("CARGO_PKG_VERSION"));
const ACCEPTED: &str = "text/html,application/xhtml+xml,application/json,text/plain;q=0.9";

static RENDER_SLOTS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(RENDERS)));

#[derive(Clone)]
pub struct WebPages {
    policy: NetworkPolicy,
    client: Client,
    next_visits: Arc<Mutex<HashMap<String, Instant>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Html,
    Plain,
}

struct Fetched {
    url: Url,
    status: StatusCode,
    format: Format,
    body: String,
}

impl WebPages {
    pub fn new() -> Result<Self, CoreError> {
        Self::with_policy(NetworkPolicy::default())
    }

    fn with_policy(policy: NetworkPolicy) -> Result<Self, CoreError> {
        Ok(Self {
            policy,
            client: guard::build_client(policy)?,
            next_visits: Arc::default(),
        })
    }

    async fn page(&self, url: Url) -> Result<Page, PageError> {
        let fetched = tokio::time::timeout(PAGE_TIMEOUT, self.fetch(url))
            .await
            .map_err(|_| PageError::Timeout)??;
        let (text, links) = match fetched.format {
            Format::Plain => (fetched.body, Vec::new()),
            Format::Html => render(fetched.body, fetched.url.clone()).await?,
        };
        Ok(Page {
            url: fetched.url,
            status: fetched.status.as_u16(),
            text,
            links,
        })
    }

    async fn fetch(&self, mut url: Url) -> Result<Fetched, PageError> {
        for _ in 0..=MAX_REDIRECTS {
            guard::check_url(self.policy, &url).await.map_err(refusal)?;
            self.wait_for_turn(&url).await;
            let response = self
                .client
                .get(url.clone())
                .header(USER_AGENT, AGENT)
                .header(ACCEPT, ACCEPTED)
                .send()
                .await
                .map_err(|error| refusal(guard::map_error(error)))?;
            let Some(target) = redirect_target(&response) else {
                return read_body(url, response).await;
            };
            url = self.follow(&url, &target)?;
        }
        Err(PageError::TooManyRedirects)
    }

    fn follow(&self, from: &Url, target: &str) -> Result<Url, PageError> {
        let joined = from
            .join(target)
            .map_err(|_| PageError::Unreachable("it redirects to an invalid address".to_owned()))?;
        if self.policy.allow_insecure_http {
            return Ok(joined);
        }
        PageUrl::try_from(joined)
            .map(|url| url.as_url().clone())
            .map_err(PageError::Redirect)
    }

    async fn wait_for_turn(&self, url: &Url) {
        let host = url.host_str().unwrap_or_default().to_owned();
        let turn = {
            let now = Instant::now();
            let mut visits = self
                .next_visits
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            visits.retain(|_, next| *next > now);
            let turn = visits.get(&host).copied().unwrap_or(now);
            visits.insert(host, turn + HOST_INTERVAL);
            turn
        };
        tokio::time::sleep_until(turn).await;
    }
}

impl PageReader for WebPages {
    async fn read(&self, url: &PageUrl) -> Result<Page, PageError> {
        self.page(url.as_url().clone()).await
    }
}

fn refusal(failure: ConnectorFailure) -> PageError {
    match failure {
        ConnectorFailure::Blocked(_) => PageError::NotPublic,
        ConnectorFailure::Timeout => PageError::Timeout,
        other => PageError::Unreachable(other.to_string().chars().take(REASON_MAX_CHARS).collect()),
    }
}

fn redirect_target(response: &Response) -> Option<String> {
    if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let location = response.headers().get(LOCATION)?;
    Some(String::from_utf8_lossy(location.as_bytes()).into_owned())
}

fn content_type(headers: &HeaderMap) -> &str {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

fn format_of(content_type: &str) -> Option<Format> {
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match essence.as_str() {
        "" | "text/html" | "application/xhtml+xml" => Some(Format::Html),
        "application/json" | "application/xml" => Some(Format::Plain),
        other
            if other.starts_with("text/")
                || other.ends_with("+json")
                || other.ends_with("+xml") =>
        {
            Some(Format::Plain)
        }
        _ => None,
    }
}

fn encoding_of(content_type: &str) -> &'static Encoding {
    content_type
        .split(';')
        .skip(1)
        .filter_map(|parameter| parameter.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("charset"))
        .and_then(|(_, label)| Encoding::for_label(label.trim().trim_matches('"').as_bytes()))
        .unwrap_or(UTF_8)
}

async fn read_body(url: Url, mut response: Response) -> Result<Fetched, PageError> {
    let declared = content_type(response.headers()).to_owned();
    let format = format_of(&declared)
        .ok_or_else(|| PageError::NotText(declared.chars().take(REASON_MAX_CHARS).collect()))?;
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| refusal(guard::map_error(error)))?
    {
        let room = PAGE_MAX_BYTES - bytes.len();
        bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if bytes.len() == PAGE_MAX_BYTES {
            break;
        }
    }
    let (body, _, _) = encoding_of(&declared).decode(&bytes);
    Ok(Fetched {
        url,
        status,
        format,
        body: body.into_owned(),
    })
}

async fn render(html: String, base: Url) -> Result<(String, Vec<PageLink>), PageError> {
    let unreadable = || PageError::Unreachable("its HTML could not be read".to_owned());
    let rendering = async {
        let slot = Arc::clone(&RENDER_SLOTS)
            .acquire_owned()
            .await
            .map_err(|_| unreadable())?;
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            html::text_and_links(&html, &base)
        })
        .await
        .map_err(|_| unreadable())
    };
    tokio::time::timeout(RENDER_TIMEOUT, rendering)
        .await
        .map_err(|_| unreadable())?
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::header;
    use axum::response::{IntoResponse, Redirect};
    use axum::routing::get;

    use super::*;

    fn open() -> WebPages {
        WebPages::with_policy(NetworkPolicy {
            allow_insecure_http: true,
            allow_private_networks: true,
        })
        .unwrap()
    }

    async fn serve(router: Router) -> Url {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Url::parse(&format!("http://{address}/")).unwrap()
    }

    fn typed(content_type: &'static str, body: impl IntoResponse) -> impl IntoResponse {
        ([(header::CONTENT_TYPE, content_type)], body)
    }

    #[tokio::test]
    async fn an_html_page_gives_its_text_and_absolute_links() {
        let site = serve(Router::new().route(
            "/",
            get(|| async {
                typed(
                    "text/html; charset=utf-8",
                    "<html><head><title>t</title><style>p{color:red}</style></head><body>\
                     <script>alert('non')</script><h1>Société Exemple</h1>\
                     <a href='#top'>Haut</a><a href='mailto:a@b.fr'>Mail</a>\
                     <footer><a href='/mentions-legales#siren'>Mentions <b>légales</b></a>\
                     <a href='/mentions-legales'>encore</a></footer></body></html>",
                )
            }),
        ))
        .await;

        let page = open().page(site.clone()).await.unwrap();

        assert_eq!(page.status, 200);
        assert!(page.text.contains("Société Exemple"), "{}", page.text);
        assert!(!page.text.contains("alert") && !page.text.contains("color"));
        assert_eq!(
            page.links,
            [PageLink {
                label: "Mentions légales".into(),
                url: site.join("/mentions-legales").unwrap(),
            }]
        );
    }

    #[tokio::test]
    async fn json_comes_back_as_it_was_and_an_error_page_keeps_its_status() {
        let site = serve(
            Router::new()
                .route(
                    "/.well-known/openid-configuration",
                    get(|| async { typed("application/json", r#"{"issuer":"https://iam"}"#) }),
                )
                .route(
                    "/latin",
                    get(|| async { typed("text/plain; charset=ISO-8859-1", vec![0xe9_u8]) }),
                ),
        )
        .await;
        let web = open();

        let json = web
            .page(site.join("/.well-known/openid-configuration").unwrap())
            .await
            .unwrap();
        let latin = web.page(site.join("/latin").unwrap()).await.unwrap();
        let missing = web.page(site.join("/nope").unwrap()).await.unwrap();

        assert_eq!(json.text, r#"{"issuer":"https://iam"}"#);
        assert_eq!(latin.text, "é");
        assert_eq!(missing.status, 404);
    }

    #[tokio::test]
    async fn a_file_that_is_not_text_is_refused() {
        let site =
            serve(Router::new().route("/", get(|| async { typed("application/pdf", "%PDF") })))
                .await;
        assert_eq!(
            open().page(site).await,
            Err(PageError::NotText("application/pdf".into()))
        );
    }

    #[tokio::test]
    async fn a_page_is_cut_at_one_mebibyte() {
        let site = serve(Router::new().route(
            "/",
            get(|| async { typed("text/plain", "a".repeat(PAGE_MAX_BYTES + 5_000)) }),
        ))
        .await;
        assert_eq!(open().page(site).await.unwrap().text.len(), PAGE_MAX_BYTES);
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_is_visited_once_a_second() {
        let web = open();
        let (first, other) = (
            Url::parse("https://a.fr/").unwrap(),
            Url::parse("https://b.fr/").unwrap(),
        );
        let started = Instant::now();

        web.wait_for_turn(&first).await;
        web.wait_for_turn(&other).await;
        assert_eq!(started.elapsed(), Duration::ZERO);
        web.wait_for_turn(&first).await;
        web.wait_for_turn(&first).await;

        assert!(started.elapsed() >= HOST_INTERVAL * 2);
    }

    #[tokio::test]
    async fn redirects_are_followed_three_times_and_no_more() {
        let site = serve(
            Router::new()
                .route("/", get(|| async { Redirect::to("/fin") }))
                .route("/fin", get(|| async { typed("text/plain", "arrivé") }))
                .route("/boucle", get(|| async { Redirect::to("/boucle") })),
        )
        .await;
        let web = open();

        let page = web.page(site.clone()).await.unwrap();
        let looping = web.page(site.join("/boucle").unwrap()).await;

        assert_eq!((page.url.path(), page.text.as_str()), ("/fin", "arrivé"));
        assert_eq!(looping, Err(PageError::TooManyRedirects));
    }

    #[tokio::test]
    async fn an_internal_address_is_refused_before_any_request() {
        let web = WebPages::new().unwrap();
        for address in [
            "https://localhost/",
            "https://10.0.0.5/",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/",
            "https://2130706433/",
        ] {
            let url = PageUrl::try_from(address).unwrap();
            assert_eq!(web.read(&url).await, Err(PageError::NotPublic), "{address}");
        }
    }

    #[test]
    fn a_redirect_leaves_neither_https_nor_the_usual_port() {
        let web = WebPages::new().unwrap();
        let from = Url::parse("https://exemple.fr/").unwrap();
        assert!(web.follow(&from, "/mentions").is_ok());
        for target in [
            "http://exemple.fr/",
            "https://exemple.fr:8443/",
            "file:///etc",
        ] {
            assert!(
                matches!(web.follow(&from, target), Err(PageError::Redirect(_))),
                "{target}"
            );
        }
    }

    #[tokio::test]
    async fn a_public_page_that_redirects_inside_is_not_followed() {
        let web = WebPages::new().unwrap();
        let from = Url::parse("https://exemple.fr/").unwrap();
        let target = web.follow(&from, "https://10.0.0.5/").unwrap();
        assert_eq!(web.page(target).await, Err(PageError::NotPublic));
    }
}
