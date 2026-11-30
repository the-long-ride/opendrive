use super::trusted_thumbnail_url;

#[test]
fn thumbnail_urls_accept_only_direct_https_google_hosts_without_credentials_or_custom_ports() {
    for allowed in [
        "https://drive.google.com/thumbnail?id=photo",
        "https://lh3.googleusercontent.com/thumbnail",
    ] {
        assert_eq!(trusted_thumbnail_url(allowed).unwrap().as_str(), allowed);
    }
    for rejected in [
        "not-a-url",
        "http://drive.google.com/thumbnail",
        "https://drive.google.com:8443/thumbnail",
        "https://account@drive.google.com/thumbnail",
        "https://:password@drive.google.com/thumbnail",
        "https://drive.google.com.other.example/thumbnail",
        "https://notgoogleusercontent.com/thumbnail",
    ] {
        assert!(trusted_thumbnail_url(rejected).is_err(), "{rejected}");
    }
}
