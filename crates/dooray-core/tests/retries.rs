use dooray_core::*;
use serde_json::{Value as V, json};
use tokio::time::{Duration, Instant};
use wiremock::{Mock, MockServer, ResponseTemplate as R, matchers::*};

// Wiremock serves on a separate runtime. Keep paused Tokio from jumping directly
// to the HTTP timeout while the loopback socket has data in flight.
fn tick() {
    tokio::spawn(async {
        loop {
            tokio::time::advance(Duration::from_millis(10)).await;
            tokio::task::yield_now().await;
        }
    });
}
fn client(s: &MockServer) -> Client {
    Client::new(Config::new("synthetic", s.uri(), s.uri())).unwrap()
}
fn success() -> R {
    R::new(200).set_body_json(json!({"header":{"isSuccessful":true},"result":"ok"}))
}
#[tokio::test(start_paused = true)]
async fn retries_get_put_delete_only_three_times() {
    tick();
    for m in ["GET", "PUT", "DELETE"] {
        let s = MockServer::start().await;
        Mock::given(method(m))
            .respond_with(R::new(503))
            .expect(3)
            .mount(&s)
            .await;
        let start = Instant::now();
        assert_eq!(
            client(&s)
                .call(m, "/", V::Null, V::Null)
                .await
                .unwrap_err()
                .api_code,
            503
        );
        assert!(start.elapsed() >= Duration::from_secs(3));
    }
}
#[tokio::test(start_paused = true)]
async fn rate_limited_post_honours_retry_after() {
    tick();
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(R::new(429).insert_header("retry-after", "9"))
        .up_to_n_times(1)
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .respond_with(success())
        .expect(1)
        .mount(&s)
        .await;
    let start = Instant::now();
    assert_eq!(
        client(&s).write("POST", "/", json!({})).await.unwrap(),
        "ok"
    );
    assert!(start.elapsed() >= Duration::from_secs(9));
}
#[tokio::test(start_paused = true)]
async fn cancel_during_backoff() {
    tick();
    let s = MockServer::start().await;
    Mock::given(any())
        .respond_with(R::new(429).insert_header("retry-after", "45"))
        .expect(1)
        .mount(&s)
        .await;
    let c = client(&s);
    let handle = tokio::spawn(async move { c.get("/", V::Null).await });
    while s.received_requests().await.unwrap().is_empty() {
        tokio::task::yield_now().await
    }
    for _ in 0..20 {
        tokio::task::yield_now().await
    }
    handle.abort();
    assert!(handle.await.unwrap_err().is_cancelled());
    tokio::time::advance(Duration::from_secs(90)).await;
}
#[tokio::test(start_paused = true)]
async fn cloned_clients_share_limiter() {
    tick();
    let s = MockServer::start().await;
    Mock::given(any())
        .respond_with(
            success()
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-replenish-rate", "1"),
        )
        .mount(&s)
        .await;
    let c = client(&s);
    c.get("/", V::Null).await.unwrap();
    let start = Instant::now();
    c.clone().get("/", V::Null).await.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(1));
}
#[tokio::test(start_paused = true)]
async fn network_failure_never_replays_post() {
    tick();
    use tokio::net::TcpListener;
    for (method, count) in [("GET", 3), ("PUT", 3), ("DELETE", 3), ("POST", 1)] {
        let sock = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let uri = format!("http://{}", sock.local_addr().unwrap());
        let c = Client::new(Config::new("synthetic", uri, "")).unwrap();
        let task = tokio::spawn(async move { c.write(method, "/", V::Null).await });
        let mut attempts = 0;
        tokio::pin!(task);
        let e = loop {
            tokio::select! {r=&mut task=>break r.unwrap().unwrap_err(),v=sock.accept()=>{drop(v.unwrap());attempts+=1;}}
        };
        assert_eq!(attempts, count);
        assert_eq!(e.kind, Kind::Api);
        assert!(!e.message.contains("synthetic"));
    }
}
