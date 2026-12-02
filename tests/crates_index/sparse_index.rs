#[test]
fn crate_from_cache() {
    let index = crates_index::SparseIndex::with_path(
        std::path::Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("tests/fixtures/sparse_registry_cache/cargo_home"),
        crates_index::sparse::URL,
    )
    .unwrap();

    let crate_ = index.crate_from_cache("autocfg").unwrap();

    assert_eq!(crate_.name(), "autocfg");
    assert_eq!(crate_.versions().len(), 13);
    assert_eq!(crate_.earliest_version().version(), "0.0.1");
    assert_eq!(crate_.highest_version().version(), "1.1.0");
}

#[test]
fn crate_from_current_cargo_custom_registry_cache() {
    use std::{fs, path::Path};

    let cargo_home = tempfile::tempdir().unwrap();
    let url = "sparse+http://127.0.0.1:8000/api/v1/crates/";
    // Cargo 1.100 used this directory for the local Kellnr registry.
    let cache = cargo_home.path().join("registry/index/127.0.0.1-d04ee4de53d29e97");
    let entry = cache.join(".cache/au/to/autocfg");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/sparse_registry_cache/cargo_home/registry/index/index.crates.io-6f17d22bba15001f/.cache/au/to/autocfg"),
        entry,
    )
    .unwrap();

    let index = crates_index::SparseIndex::with_path(cargo_home.path(), url).unwrap();
    assert_eq!(index.url(), "http://127.0.0.1:8000/api/v1/crates/");
    assert_eq!(
        index.crate_from_cache("autocfg").unwrap().highest_version().version(),
        "1.1.0"
    );
}

#[cfg(all(test, feature = "sparse"))]
mod with_sparse_http_feature {
    use crates_index::SparseIndex;

    #[inline]
    fn crates_io() -> SparseIndex {
        SparseIndex::with_path(
            std::path::Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
                .join("tests/fixtures/sparse_registry_cache/cargo_home"),
            crates_index::sparse::URL,
        )
        .unwrap()
    }

    mod make_cache_request {
        use crate::sparse_index::with_sparse_http_feature::crates_io;
        use http::{header, Request};

        // Validates that a valid request is generated when there is no cache entry
        // for a crate
        #[test]
        fn generate_request_for_missing_cache_entry() {
            let index = crates_io();
            let builder = index.make_cache_request("serde").unwrap();
            let req: Request<Vec<u8>> = builder.body(vec![]).unwrap();

            assert_eq!(req.uri(), format!("{}se/rd/serde", index.url()).as_str());
            assert!(req.headers().get(header::IF_NONE_MATCH).is_none());
            assert!(req.headers().get(header::IF_MODIFIED_SINCE).is_none());
            assert_eq!(req.headers().get(header::ACCEPT_ENCODING).unwrap(), "gzip,identity");
            assert_eq!(
                req.headers()
                    .get(header::HeaderName::from_static("cargo-protocol"))
                    .unwrap(),
                "version=1"
            );
            assert_eq!(req.headers().get(header::ACCEPT).unwrap(), "text/plain");
        }

        // Validates that a valid request is generated when there is a local cache
        // entry for a crate
        #[test]
        fn generate_request_for_local_cache_entry() {
            let index = crates_io();
            let builder = index.make_cache_request("autocfg").unwrap();
            let req: Request<Vec<u8>> = builder.body(vec![]).unwrap();

            assert_eq!(req.uri(), format!("{}au/to/autocfg", index.url()).as_str());
            assert_eq!(
                req.headers().get(header::IF_NONE_MATCH).unwrap(),
                "W/\"aa975a09419f9c8f61762a3d06fdb67d\""
            );
            assert!(req.headers().get(header::IF_MODIFIED_SINCE).is_none());
        }
    }

    #[test]
    fn crate_url_uses_a_lowercase_index_path() {
        let index = crates_io();

        assert_eq!(
            index.crate_url("MyCrate").as_deref(),
            Some("https://index.crates.io/my/cr/mycrate"),
        );
    }

    mod parse_cache_response {
        use crate::sparse_index::with_sparse_http_feature::crates_io;
        use http::header;

        // curl -v -H 'accept-encoding: gzip,identity' -H 'if-none-match: W/"aa975a09419f9c8f61762a3d06fdb67d"' https://index.crates.io/au/to/autocfg
        // as of 2023-06-15
        const AUTOCFG_INDEX_ENTRY: &[u8] = include_bytes!("../../tests/fixtures/autocfg.txt");

        // Validates that a response with the full index contents are properly parsed
        #[test]
        fn modified_response() {
            let index = crates_io();
            let response = http::Response::builder()
                .status(http::StatusCode::OK)
                .header(header::ETAG, "W/\"5f15de4a723e10b3f9eaf048d693cccc\"")
                .body(AUTOCFG_INDEX_ENTRY.to_vec())
                .unwrap();

            let krate = index.parse_cache_response("autocfg", response, false).unwrap().unwrap();
            assert_eq!(krate.highest_version().version(), "1.1.0");
        }

        // Validates that a response for an index entry that has not been modified is
        // parsed correctly
        #[test]
        fn unmodified_response() {
            let index = crates_io();
            let response = http::Response::builder()
                .status(http::StatusCode::NOT_MODIFIED)
                .header(header::ETAG, "W/\"5f15de4a723e10b3f9eaf048d693cccc\"")
                .body(Vec::new())
                .unwrap();

            let krate = index.parse_cache_response("autocfg", response, false).unwrap().unwrap();
            assert_eq!(krate.name(), "autocfg");
            assert_eq!(krate.versions().len(), 13);
            assert_eq!(krate.earliest_version().version(), "0.0.1");
            assert_eq!(krate.highest_version().version(), "1.1.0");
        }

        // Validates that a response for an index entry that does not exist is
        // parsed correcty
        #[test]
        fn missing_response() {
            let index = crates_io();
            let response = http::Response::builder()
                .status(http::StatusCode::NOT_FOUND)
                .body(Vec::new())
                .unwrap();

            assert!(index.parse_cache_response("serde", response, false).unwrap().is_none());
        }
    }

    #[test]
    fn make_config_request() {
        use crate::sparse_index::with_sparse_http_feature::crates_io;
        use http::{header, Request};

        let index = crates_io();
        let builder = index.make_config_request().unwrap();
        let req: Request<Vec<u8>> = builder.body(vec![]).unwrap();

        assert_eq!(req.uri(), format!("{}config.json", index.url()).as_str());
        assert!(req.headers().get(header::IF_NONE_MATCH).is_none());
        assert!(req.headers().get(header::IF_MODIFIED_SINCE).is_none());
        assert_eq!(req.headers().get(header::ACCEPT_ENCODING).unwrap(), "gzip,identity");
        assert_eq!(
            req.headers()
                .get(header::HeaderName::from_static("cargo-protocol"))
                .unwrap(),
            "version=1"
        );
        assert_eq!(req.headers().get(header::ACCEPT).unwrap(), "text/plain");
    }

    mod parse_config_response {
        use crates_index::{Error, SparseIndex};
        use std::io;

        // curl -v -H 'accept-encoding: gzip,identity' https://index.crates.io/config.json
        const CONFIG_JSON: &[u8] = include_bytes!("../../tests/fixtures/config.json");

        fn crates_io_tmp() -> (tempfile::TempDir, SparseIndex) {
            let dir = tempfile::tempdir().unwrap();
            let index = SparseIndex::with_path(dir.path(), crates_index::sparse::URL).unwrap();
            (dir, index)
        }

        fn make_response() -> http::Response<Vec<u8>> {
            http::Response::builder()
                .status(http::StatusCode::OK)
                .body(CONFIG_JSON.to_vec())
                .unwrap()
        }

        #[test]
        fn parse() {
            let (_dir, index) = crates_io_tmp();

            let config = index.parse_config_response(make_response(), false).unwrap();

            assert_eq!(config.dl, "https://static.crates.io/crates");
            assert_eq!(config.api.as_deref(), Some("https://crates.io"));

            assert!(
                matches!(index.index_config(), Err(Error::Io(_))),
                "the configuration shouldn't exist, hence we cannot query the index configuration"
            );
        }

        #[test]
        fn parse_and_store() {
            let (_dir, index) = crates_io_tmp();

            match index.index_config() {
                Err(Error::Io(err)) => {
                    assert_eq!(err.kind(), io::ErrorKind::NotFound);
                }
                _ => unreachable!("precondition: there is no configuration and this triggers an IO error"),
            };

            let config = index.parse_config_response(make_response(), true).unwrap();
            let stored_config = index.index_config().unwrap();

            assert_eq!(config.dl, stored_config.dl);
            assert_eq!(config.api, stored_config.api);
        }
    }
}
