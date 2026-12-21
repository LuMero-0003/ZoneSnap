use zonesnap::model::update::{is_newer, parse_release, parse_version};

const HASH: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

fn release(tag: &str, assets: &str) -> String {
    format!(r#"{{"tag_name":"{tag}","draft":false,"assets":[{assets}]}}"#)
}

fn asset(name: &str, digest: &str) -> String {
    format!(r#"{{"name":"{name}","size":1,"digest":{digest},"browser_download_url":"https://example.invalid/x"}}"#)
}

#[test]
fn versions_parse_with_or_without_a_leading_v() {
    assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
    assert_eq!(parse_version("1.10.3"), Some((1, 10, 3)));
}

#[test]
fn anything_that_is_not_three_numbers_is_not_a_version() {
    for text in ["", "v", "1.2", "1.2.3.4", "v1.2.x", "1.2.3-beta", "../1.2.3", "v1.2.3/..", " 1.2.3", "1.-2.3", "+1.2.3"] {
        assert_eq!(parse_version(text), None, "{text:?}");
    }
}

#[test]
fn newer_compares_numbers_not_text() {
    assert!(is_newer((0, 10, 0), (0, 9, 9)));
    assert!(is_newer((1, 0, 0), (0, 99, 99)));
    assert!(!is_newer((0, 2, 0), (0, 2, 0)));
    assert!(!is_newer((0, 1, 9), (0, 2, 0)));
}

#[test]
fn a_release_yields_its_version_and_the_hash_of_the_named_file() {
    let json = release("v0.3.1", &format!("{},{}", asset("notes.txt", "null"), asset("ZoneSnap.exe", &format!("\"sha256:{HASH}\""))));
    let r = parse_release(&json, "ZoneSnap.exe").expect("valid release");
    assert_eq!(r.version, (0, 3, 1));
    assert_eq!(r.tag, "v0.3.1");
    assert_eq!(r.sha256[0], 0x9f);
    assert_eq!(r.sha256[31], 0x08);
}

#[test]
fn a_release_without_the_file_or_without_a_usable_hash_is_refused() {
    let good = format!("\"sha256:{HASH}\"");
    assert!(parse_release(&release("v1.0.0", &asset("Other.exe", &good)), "ZoneSnap.exe").is_err());
    assert!(parse_release(&release("v1.0.0", &asset("ZoneSnap.exe", "null")), "ZoneSnap.exe").is_err());
    assert!(parse_release(&release("v1.0.0", &asset("ZoneSnap.exe", "\"sha256:abcd\"")), "ZoneSnap.exe").is_err());
    assert!(parse_release(&release("v1.0.0", &asset("ZoneSnap.exe", &format!("\"md5:{HASH}\""))), "ZoneSnap.exe").is_err());
    assert!(parse_release(&release("nightly", &asset("ZoneSnap.exe", &good)), "ZoneSnap.exe").is_err());
    assert!(parse_release("not json", "ZoneSnap.exe").is_err());
    assert!(parse_release(r#"{"message":"Not Found"}"#, "ZoneSnap.exe").is_err());
}
