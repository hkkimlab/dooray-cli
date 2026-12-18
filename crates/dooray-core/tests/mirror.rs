use dooray_core::{drive::*, *};
use serde_json::{Value as V, json};
use std::{fs, path::Path};
struct Fake;
impl DriveOps for Fake {
    async fn children(&self, _: &str) -> Result<Vec<V>> {
        Ok(vec![json!({"id":"1","name":"child","size":3})])
    }
    async fn fetch(&self, _: &str, _: &Path) -> Result<()> {
        panic!("unexpected download")
    }
    async fn send(&self, _: &str, _: Option<&str>, _: &Path) -> Result<()> {
        panic!("unexpected upload")
    }
    async fn mkdir(&self, _: &str, _: &str) -> Result<String> {
        panic!("unexpected mkdir")
    }
    async fn trash(&self, _: &str) -> Result<()> {
        panic!("unexpected deletion")
    }
}
#[tokio::test]
async fn equal_size_skip_force_and_dry_run() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("child"), "abc").unwrap();
    fs::write(d.path().join("extra"), "x").unwrap();
    for push in [false, true] {
        for force in [false, true] {
            let stats = mirror(
                &Fake,
                d.path(),
                "root",
                Mirror {
                    push,
                    force,
                    delete: true,
                    dry_run: true,
                },
                |_, _| {},
            )
            .await
            .unwrap();
            assert_eq!(stats.skipped, usize::from(!force));
            assert_eq!(stats.deleted, usize::from(!push));
            assert_eq!(
                stats.uploaded + stats.downloaded,
                usize::from(force) + usize::from(push)
            );
            assert!(d.path().join("extra").exists());
        }
    }
}
#[cfg(unix)]
#[tokio::test]
async fn no_symlink_traversal() {
    let d = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), d.path().join("child")).unwrap();
    fs::write(outside.path().join("keep"), "keep").unwrap();
    for push in [true, false] {
        assert!(
            mirror(
                &Fake,
                d.path(),
                "root",
                Mirror {
                    push,
                    force: true,
                    delete: true,
                    dry_run: false
                },
                |_, _| {}
            )
            .await
            .is_err()
        )
    }
    assert!(outside.path().join("keep").exists());
}

#[tokio::test]
async fn pull_delete_never_treats_a_case_alias_as_an_orphan() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("CHILD"), "old").unwrap();
    let alias = d.path().join("child").exists();
    let result = mirror(
        &Fake,
        d.path(),
        "root",
        Mirror {
            delete: true,
            dry_run: !alias,
            ..Default::default()
        },
        |_, _| {},
    )
    .await;
    if alias {
        assert!(result.is_err());
    } else {
        assert_eq!(result.unwrap().deleted, 1);
    }
    assert_eq!(fs::read(d.path().join("CHILD")).unwrap(), b"old");
}
