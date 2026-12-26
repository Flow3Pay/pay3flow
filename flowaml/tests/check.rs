use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use flowaml::{
    config::Config,
    db::{self, Storage},
    networks::{canonical_address, EVM_NETWORKS, NETWORKS},
    router, AppState,
};
use serde_json::Value;
use std::sync::Arc;
use tower::ServiceExt;

async fn check_all(storage: Storage) {
    let app = router(AppState {
        storage,
        cfg: Arc::new(Config {
            database_url: String::new(),
            bind: "127.0.0.1:0".parse().unwrap(),
            api_key: Some("test".into()),
            cache_ttl_secs: 300,
        }),
    });
    for &network in NETWORKS {
        let sample = match network {
            "everscale" => format!("0:{}", "AB".repeat(32)),
            "ton" => "EQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAM9c".into(),
            "near" => "Alice.Near".into(),
            "tron" => "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb".into(),
            "solana" => bs58::encode([9; 32]).into_string(),
            "sui" | "aptos" => "0xAb".into(),
            _ if EVM_NETWORKS.contains(&network) => format!("0x{}", "AB".repeat(20)),
            _ => panic!("missing test address for {network}"),
        };
        let canonical = canonical_address(network, &sample).unwrap();
        for (address, cached) in [(&sample, false), (&canonical, true)] {
            let request = Request::get(format!("/v1/check?network={network}&address={address}"))
                .header("x-api-key", "test")
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{network}");
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap())
                    .unwrap();
            assert_eq!(body["network"], network);
            assert_eq!(body["address"], canonical);
            assert_eq!(body["cached"], cached, "{network}");
            assert_eq!(body["status"], "completed");
            let burn = matches!(network, "ton" | "tron");
            assert_eq!(body["score"], if burn { 5 } else { 9 }, "{network}");
            assert_eq!(body["rating"], if burn { "mistrust" } else { "safe" });
        }
    }
}

#[tokio::test]
async fn all_networks() {
    check_all(Storage::Memory(Default::default())).await;
}

#[tokio::test]
#[ignore = "requires FLOWAML_TEST_DATABASE_URL"]
async fn all_networks_postgres() {
    let url = std::env::var("FLOWAML_TEST_DATABASE_URL").unwrap();
    let schema = format!("aml_test_{}", uuid::Uuid::new_v4().simple());
    let root = db::build_pool(&url).unwrap().get().await.unwrap();
    root.batch_execute(&format!("CREATE SCHEMA {schema}"))
        .await
        .unwrap();
    let sep = if url.contains('?') { '&' } else { '?' };
    let pool = db::build_pool(&format!("{url}{sep}options=-csearch_path%3D{schema}")).unwrap();
    db::apply_schema(&pool).await.unwrap();
    check_all(Storage::Postgres(pool)).await;
    root.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
        .await
        .unwrap();
}
