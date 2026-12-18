use dooray_core::*;
use serde_json::{Value as V, json};
use wiremock::{Mock, MockServer, ResponseTemplate as R, matchers::*};
fn client(s: &MockServer) -> Client {
    Client::new(Config::new("synthetic", s.uri(), s.uri())).unwrap()
}
fn ok(v: V) -> R {
    R::new(200).set_body_json(json!({"header":{"isSuccessful":true},"result":v}))
}
#[tokio::test]
async fn repeats_stop_and_incomplete_lists_cannot_delete() {
    let s = MockServer::start().await;
    Mock::given(path("/list"))
        .respond_with(ok(json!([{"id":"1"}])))
        .expect(4)
        .mount(&s)
        .await;
    let c = client(&s);
    assert_eq!(c.list("/list", V::Null, 0).await.unwrap().len(), 1);
    assert!(c.complete_list("/list", V::Null).await.is_err());
}
#[tokio::test]
async fn stream_redirect_strips_auth_and_preserves_destination_on_failure() {
    let s = MockServer::start().await;
    let other = MockServer::start().await;
    Mock::given(path("/redirect"))
        .respond_with(R::new(307).insert_header("location", other.uri()))
        .mount(&s)
        .await;
    Mock::given(any())
        .respond_with(R::new(404))
        .mount(&other)
        .await;
    let f = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(f.path(), "old").unwrap();
    assert!(
        client(&s)
            .download("/redirect", V::Null, f.path(), false)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(f.path()).unwrap(), b"old");
    assert!(
        !other.received_requests().await.unwrap()[0]
            .headers
            .contains_key("authorization")
    );
}
#[tokio::test]
async fn post_not_replayed_and_body_error_preserved() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(R::new(500).set_body_json(json!({"header":{"resultMessage":"failed+once"}})))
        .expect(1)
        .mount(&s)
        .await;
    let e = client(&s)
        .call("POST", "/", V::Null, json!({}))
        .await
        .unwrap_err();
    assert_eq!((e.api_code, e.message), (500, "failed once".into()));
}

#[tokio::test]
async fn truncated_success_cannot_replace_an_existing_file() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let uri = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = [0; 2048];
        stream.read_exact(&mut buf[..1]).await.unwrap();
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\npartial",
            )
            .await
            .unwrap();
        stream.shutdown().await.unwrap();
    });
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("original");
    std::fs::write(&dest, b"keep").unwrap();
    let c = Client::new(Config::new("synthetic", uri, "")).unwrap();
    assert!(c.download("/raw", V::Null, &dest, false).await.is_err());
    server.await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"keep");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn incomplete_folder_listing_keeps_orphan() {
    use dooray_core::drive::{Mirror, mirror};
    let s = MockServer::start().await;
    Mock::given(any())
        .respond_with(
            R::new(200)
                .set_body_json(json!({"header":{"isSuccessful":true},"result":[],"totalCount":1})),
        )
        .expect(1)
        .mount(&s)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("orphan");
    std::fs::write(&file, "keep").unwrap();
    let c = client(&s);
    let result = mirror(
        &c.drive("42"),
        dir.path(),
        "root",
        Mirror {
            delete: true,
            ..Default::default()
        },
        |_, _| {},
    )
    .await;
    assert!(result.is_err());
    assert_eq!(std::fs::read(file).unwrap(), b"keep");
}

#[tokio::test]
async fn shared_bandwidth_and_no_blind_file_update_replay() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(R::new(200).set_body_bytes(vec![7; 32768]))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .respond_with(R::new(507))
        .expect(1)
        .mount(&s)
        .await;
    let c = client(&s).with_transfer_limit(131072);
    let other = c.clone();
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("source.xlsx");
    let dest = dir.path().join("dest");
    std::fs::write(&src, vec![8; 32768]).unwrap();
    let start = std::time::Instant::now();
    let (up, down) = tokio::join!(
        c.upload("PUT", "/upload", V::Null, &src, false),
        other.download("/download", V::Null, &dest, false)
    );
    assert_eq!(up.unwrap_err().api_code, 507);
    down.unwrap();
    assert!(start.elapsed() >= std::time::Duration::from_millis(490));
    assert_eq!(std::fs::read(dest).unwrap(), vec![7; 32768]);
    let requests = s.received_requests().await.unwrap();
    let upload = requests.iter().find(|r| r.method == "PUT").unwrap();
    assert!(upload.body.windows(11).any(|v| v == b"source.xlsx"));
    assert!(
        upload
            .body
            .windows(32768)
            .any(|v| v.iter().all(|&b| b == 8))
    );
}
