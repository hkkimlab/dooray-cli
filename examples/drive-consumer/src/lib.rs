//! A separate consumer, with no CLI or Node dependency.
use dooray_core::{Changes, Client, Result, drive::DriveOps, missing};
use std::path::Path;

pub async fn download_first(client: &Client, drive: &str, dest: &Path) -> Result<()> {
    let page = client
        .changes(
            drive,
            Changes {
                size: Some(1),
                ..Default::default()
            },
        )
        .await?;
    let id = page
        .first()
        .and_then(|v| v["file"]["id"].as_str())
        .ok_or_else(|| missing("no file change"))?;
    client.drive(drive).fetch(id, dest).await
}
#[cfg(test)]
mod tests {
    use super::*;
    use dooray_core::Config;
    use wiremock::{Mock, MockServer, ResponseTemplate as R, matchers::*};
    #[tokio::test]
    async fn standalone() {
        let server = MockServer::start().await;
        Mock::given(path("/drive/v2/drives/42/changes"))
            .and(query_param("size", "1"))
            .respond_with(R::new(200).set_body_raw(
                r#"{"header":{"isSuccessful":true},"result":[{"file":{"id":9007199254740993}}]}"#,
                "application/json",
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/drive/v1/drives/42/files/9007199254740993"))
            .and(query_param("media", "raw"))
            .respond_with(R::new(200).set_body_bytes(b"hello"))
            .expect(1)
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("file");
        let c = Client::new(Config::new("synthetic", server.uri(), server.uri())).unwrap();
        download_first(&c, "42", &dest).await.unwrap();
        assert_eq!(std::fs::read(dest).unwrap(), b"hello");
    }
}
