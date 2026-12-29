use std::{sync::OnceLock, time::Instant};

use axum::{
    extract::{MatchedPath, Request},
    middleware::Next,
    response::Response,
};
use opentelemetry::{
    KeyValue, global,
    metrics::{Histogram, Meter},
};

const UNMATCHED: &str = "unmatched";
const OTHER_METHOD: &str = "_OTHER";
const KNOWN_METHODS: [&str; 9] = [
    "CONNECT", "DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT", "TRACE",
];
const REQUEST_BOUNDARIES: [f64; 14] = [
    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
];

fn method_label(method: &str) -> &str {
    if KNOWN_METHODS.contains(&method) {
        method
    } else {
        OTHER_METHOD
    }
}

pub struct HttpMetrics {
    duration: Histogram<f64>,
}

impl HttpMetrics {
    pub fn new(meter: &Meter) -> Self {
        Self {
            duration: meter
                .f64_histogram("http.server.request.duration")
                .with_unit("s")
                .with_description("Duration of inbound HTTP requests")
                .with_boundaries(REQUEST_BOUNDARIES.to_vec())
                .build(),
        }
    }

    pub fn record(&self, method: &str, route: &str, status: u16, seconds: f64) {
        self.duration.record(
            seconds,
            &[
                KeyValue::new("http.request.method", method_label(method).to_owned()),
                KeyValue::new("http.route", route.to_owned()),
                KeyValue::new("http.response.status_code", i64::from(status)),
            ],
        );
    }
}

fn shared() -> &'static HttpMetrics {
    static METRICS: OnceLock<HttpMetrics> = OnceLock::new();
    METRICS.get_or_init(|| HttpMetrics::new(&global::meter("matos-telemetry")))
}

pub async fn http_metrics(request: Request, next: Next) -> Response {
    measure(shared(), request, next).await
}

pub async fn measure(metrics: &HttpMetrics, request: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let before = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned());
    let response = next.run(request).await;
    let route = response
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
        .or(before.as_deref())
        .unwrap_or(UNMATCHED);
    metrics.record(
        method.as_str(),
        route,
        response.status().as_u16(),
        started.elapsed().as_secs_f64(),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, middleware::from_fn, routing::get};
    use opentelemetry::metrics::MeterProvider;
    use opentelemetry_sdk::metrics::{
        InMemoryMetricExporter, PeriodicReader, SdkMeterProvider,
        data::{AggregatedMetrics, MetricData},
    };
    use std::sync::Arc;

    fn app(metrics: Arc<HttpMetrics>) -> Router {
        Router::new()
            .route("/items/{id}", get(|| async { "ok" }))
            .layer(from_fn(move |request, next| {
                let metrics = Arc::clone(&metrics);
                async move { measure(&metrics, request, next).await }
            }))
    }

    fn points(exporter: &InMemoryMetricExporter) -> Vec<(String, String, i64)> {
        let mut found = Vec::new();
        for resource in exporter.get_finished_metrics().unwrap() {
            for scope in resource.scope_metrics() {
                for metric in scope.metrics() {
                    assert_eq!(metric.name(), "http.server.request.duration");
                    assert_eq!(metric.unit(), "s");
                    let AggregatedMetrics::F64(MetricData::Histogram(histogram)) = metric.data()
                    else {
                        panic!("not a f64 histogram");
                    };
                    for point in histogram.data_points() {
                        let attr = |name: &str| {
                            point
                                .attributes()
                                .find(|kv| kv.key.as_str() == name)
                                .map(|kv| kv.value.to_string())
                                .unwrap()
                        };
                        found.push((
                            attr("http.request.method"),
                            attr("http.route"),
                            attr("http.response.status_code").parse().unwrap(),
                        ));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn an_unknown_method_is_recorded_as_other() {
        assert_eq!(method_label("GET"), "GET");
        assert_eq!(method_label("PURGE"), "_OTHER");
    }

    #[tokio::test]
    async fn records_the_route_template_and_the_status() {
        let exporter = InMemoryMetricExporter::default();
        let provider = SdkMeterProvider::builder()
            .with_reader(PeriodicReader::builder(exporter.clone()).build())
            .build();
        let metrics = Arc::new(HttpMetrics::new(&provider.meter("test")));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(axum::serve(listener, app(metrics)).into_future());

        let matched = reqwest::get(format!("http://{addr}/items/42"))
            .await
            .unwrap();
        assert_eq!(matched.status(), 200);
        let unknown = reqwest::get(format!("http://{addr}/nowhere/secret"))
            .await
            .unwrap();
        assert_eq!(unknown.status(), 404);
        provider.force_flush().unwrap();

        let mut found = points(&exporter);
        found.sort();
        assert_eq!(
            found,
            vec![
                ("GET".to_owned(), "/items/{id}".to_owned(), 200),
                ("GET".to_owned(), "unmatched".to_owned(), 404),
            ]
        );
    }
}
