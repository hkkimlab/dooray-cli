use dooray_core::{Changes, Client, Config};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::*};
#[tokio::test]
async fn one_page_preserves_cursor_and_unknown_fields() {
    let s = MockServer::start().await;
    let raw = r#"{"header":{"isSuccessful":true},"result":[{"revision":9007199254740994,"extra":{"id":3000000000000000001}}],"totalCount":10}"#;
    Mock::given(method("GET"))
        .and(path("/drive/v2/drives/123/changes"))
        .and(query_param("fileId", "9007199254740993"))
        .and(query_param("latestRevision", "9007199254740994"))
        .and(query_param("size", "2"))
        .and(header("authorization", "dooray-api synthetic"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(raw, "application/json"))
        .expect(1)
        .mount(&s)
        .await;
    let c = Client::new(Config::new("synthetic", s.uri(), s.uri())).unwrap();
    let page = c
        .changes(
            "123",
            Changes {
                since: Some("9007199254740994"),
                file_id: Some("9007199254740993"),
                size: Some(2),
            },
        )
        .await
        .unwrap();
    assert_eq!(page[0]["revision"], "9007199254740994");
    assert_eq!(page[0]["extra"]["id"], "3000000000000000001");
}
