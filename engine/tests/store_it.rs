//! Datasets under a prefix of an S3-compatible store (the operator's, read-only): read through the same table as files
//! on disk, so each reader's rows and hidden columns stand, and the start refuses what could reach past its bucket. A
//! store in memory stands in for the bucket; against a real one, `FERRUM_METRICS_S3_TEST_URL` (and `_BUCKET`, `_ACCESS_FILE`,
//! `_SECRET_FILE`) switch `a_real_store_is_read` on.
//!
//! | id | region | owner | status | total | secret |
//! |---|---|---|---|---|---|
//! | 1 | North | ann@x.test | Paid | 100.00 | a |
//! | 2 | North | bob@x.test | Open | 50.00 | b |
//! | 3 | South | Ann@X.test | Paid | 25.50 | c |
//! | 4 | South | cid@x.test | Paid | 10.00 | d |
//!
//! All: 185.5. North: 150. Without `secret`: the column is not there.

use ferrum_metrics_engine::{Allowed, Config, Dataset, Engine, Format, Query, RowRule, Store};
use object_store::memory::InMemory;
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

const ORDERS: &str = "id,region,owner,status,total,secret\n1,North,ann@x.test,Paid,100.00,a\n2,North,bob@x.test,Open,50.00,b\n3,South,Ann@X.test,Paid,25.50,c\n4,South,cid@x.test,Paid,10.00,d\n";

fn model() -> serde_json::Value {
    json!({"catalog": "wren", "schema": "public", "models": [{"name": "orders", "tableReference": {"table": "orders_lake"}, "primaryKey": "id", "columns": [
        {"name": "id", "type": "integer"}, {"name": "region", "type": "varchar"}, {"name": "owner", "type": "varchar"},
        {"name": "status", "type": "varchar"}, {"name": "total", "type": "double"}, {"name": "secret", "type": "varchar"}
    ]}]})
}

fn config(path: &str) -> Config {
    let store = Store { url: "s3://lakebucket".into(), ..Default::default() };
    Config {
        datasets: vec![Dataset { name: "orders_lake".into(), workspace: "acme".into(), format: Format::Csv, path: path.into() }],
        stores: BTreeMap::from([("lake".to_string(), store)]),
        limits: Default::default(),
    }
}

/// A bucket in memory holding the orders under `orders/`.
async fn bucket() -> Arc<InMemory> {
    let bucket = Arc::new(InMemory::new());
    bucket.put(&ObjectPath::from("orders/orders.csv"), PutPayload::from(ORDERS)).await.unwrap();
    bucket.put(&ObjectPath::from("other/orders.csv"), PutPayload::from("id,region,owner,status,total,secret\n9,East,z@y.test,Paid,1000.00,z\n")).await.unwrap();
    bucket
}

fn engine(path: &str, bucket: Arc<InMemory>) -> Engine {
    Engine::with_stores(config(path), BTreeMap::from([("lake".to_string(), bucket as Arc<dyn ObjectStore>)])).expect("an engine")
}

fn ask(sql: &str, allowed: Allowed) -> Query {
    Query { workspace: "acme".into(), tenant: String::new(), manifest: model(), sql: sql.into(), datasets: vec![allowed] }
}

fn everything() -> Allowed {
    Allowed { name: "orders_lake".into(), rows: vec![], hide: vec![] }
}

async fn one(e: &Engine, sql: &str, allowed: Allowed) -> Option<String> {
    let a = e.query(&ask(sql, allowed)).await.unwrap_or_else(|r| panic!("{sql}: {r}"));
    a.rows[0][0].clone()
}

#[tokio::test]
async fn an_object_store_dataset_reads_through_the_readers_rules() {
    let e = engine("s3://lake/orders/", bucket().await);
    assert_eq!(one(&e, "select sum(total) from orders", everything()).await.as_deref(), Some("185.5"), "only its own prefix is read");
    let north = Allowed { rows: vec![RowRule { column: "region".into(), values: vec!["North".into()], any_case: false }], ..everything() };
    assert_eq!(one(&e, "select sum(total) from orders", north).await.as_deref(), Some("150.0"), "a reader's rows");
    let ann = Allowed { rows: vec![RowRule { column: "owner".into(), values: vec!["ann@x.test".into()], any_case: true }], ..everything() };
    assert_eq!(one(&e, "select sum(total) from orders", ann).await.as_deref(), Some("125.5"), "by address, in any case");
}

#[tokio::test]
async fn hidden_columns_stay_hidden_in_a_store_dataset() {
    let e = engine("s3://lake/orders/", bucket().await);
    let hidden = Allowed { hide: vec!["secret".into()], ..everything() };
    let said = e.query(&ask("select max(secret) from orders", hidden.clone())).await.expect_err("a column the reader does not see");
    assert_eq!(said.status, 400, "{said}");
    assert_eq!(one(&e, "select sum(total) from orders", hidden).await.as_deref(), Some("185.5"), "the rest reads");
}

#[tokio::test]
async fn one_object_is_a_dataset_too() {
    let e = engine("s3://lake/orders/orders.csv", bucket().await);
    assert_eq!(one(&e, "select count(*) from orders", everything()).await.as_deref(), Some("4"));
}

#[tokio::test]
async fn written_at_is_the_newest_object() {
    let e = engine("s3://lake/orders/", bucket().await);
    let a = e.query(&ask("select count(*) from orders", everything())).await.unwrap();
    let at = a.datasets[0].written_at.as_deref().expect("an object's time is known");
    let age = chrono::Utc::now() - chrono::DateTime::parse_from_rfc3339(at).unwrap().with_timezone(&chrono::Utc);
    assert!(age.num_seconds().abs() < 120, "written just now: {at}");
}

#[tokio::test]
async fn a_dataset_that_is_not_there_says_so_without_the_stores_words() {
    let e = engine("s3://lake/nothing-here/", bucket().await);
    let said = e.query(&ask("select count(*) from orders", everything())).await;
    match said {
        // A prefix with no object is an empty table or an unreadable one: either way the store's own words stay in the log.
        Ok(a) => assert_eq!(a.rows[0][0].as_deref(), Some("0")),
        Err(r) => assert!(r.status == 503 && !r.message.contains("lakebucket") && !r.message.contains("s3://"), "{r}"),
    }
}

#[test]
fn a_prefix_escaping_its_bucket_stops_the_start() {
    let given = |bucket| BTreeMap::from([("lake".to_string(), bucket)]);
    let bucket: Arc<dyn ObjectStore> = Arc::new(InMemory::new());
    for path in ["s3://lake/../x/", "s3://lake/a/../../x", "s3://lake//x", "s3://lake/./x", "s3://lake/a\\b/"] {
        let e = Engine::with_stores(config(path), given(Arc::clone(&bucket))).expect_err(path);
        assert!(e.contains("orders_lake") && e.contains("relative"), "{path}: {e}");
    }
    assert!(Engine::with_stores(config("s3://lake/"), given(Arc::clone(&bucket))).is_ok(), "the bucket's root is a prefix");
    let e = Engine::with_stores(config("s3://elsewhere/x/"), given(bucket)).expect_err("a store that is not listed");
    assert!(e.contains("not one of the stores listed"), "{e}");
}

#[test]
fn a_missing_key_file_stops_the_start_naming_no_secret() {
    let dir = std::env::temp_dir().join(format!("ferrum-store-it-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("access"), "AKIAEXAMPLEKEYTHATMUSTNOTLEAK\n").unwrap();
    let with = |access: &str, secret: &str| {
        let mut c = config("s3://lake/orders/");
        let store = c.stores.get_mut("lake").unwrap();
        store.endpoint = Some("https://store.invalid".into());
        store.access_key_file = Some(dir.join(access));
        store.secret_key_file = Some(dir.join(secret));
        c
    };
    let e = Engine::new(with("access", "no-such-file")).expect_err("no secret key file");
    assert!(e.contains("store lake's secret key") && !e.contains("AKIAEXAMPLEKEYTHATMUSTNOTLEAK"), "{e}");
    std::fs::write(dir.join("empty"), "  \n").unwrap();
    let e = Engine::new(with("access", "empty")).expect_err("an empty secret key file");
    assert!(e.contains("is empty"), "{e}");
    // Both or neither.
    let mut one = with("access", "empty");
    one.stores.get_mut("lake").unwrap().secret_key_file = None;
    assert!(Engine::new(one).expect_err("one key file").contains("both key files, or neither"));
    // Plain http is for a store that says so.
    let mut plain = config("s3://lake/orders/");
    plain.stores.get_mut("lake").unwrap().endpoint = Some("http://store.internal:9000".into());
    assert!(Engine::new(plain.clone()).expect_err("plain http").contains("allow_http"));
    plain.stores.get_mut("lake").unwrap().allow_http = true;
    assert!(Engine::new(plain).is_ok());
}

/// Against a real store, when one is named: the engine puts the orders under a prefix of its own through the same
/// client, and reads them back through a reader's rules.
#[tokio::test]
async fn a_real_store_is_read() {
    let (Ok(endpoint), Ok(bucket)) = (std::env::var("FERRUM_METRICS_S3_TEST_URL"), std::env::var("FERRUM_METRICS_S3_TEST_BUCKET")) else {
        return;
    };
    let store = Store {
        url: format!("s3://{bucket}"),
        endpoint: Some(endpoint.clone()),
        allow_http: endpoint.starts_with("http://"),
        access_key_file: std::env::var_os("FERRUM_METRICS_S3_TEST_ACCESS_FILE").map(Into::into),
        secret_key_file: std::env::var_os("FERRUM_METRICS_S3_TEST_SECRET_FILE").map(Into::into),
        ..Default::default()
    };
    let prefix = format!("engine-it-{}/", std::process::id());
    let mut c = config(&format!("s3://lake/{prefix}"));
    c.stores.insert("lake".into(), store);
    let e = Engine::new(c).expect("an engine over the real store");
    // Writing goes through the store's own client, as an operator's loader would; the engine itself only reads.
    let writer = object_store::aws::AmazonS3Builder::new()
        .with_bucket_name(&bucket)
        .with_endpoint(&endpoint)
        .with_allow_http(endpoint.starts_with("http://"))
        .with_region("us-east-1")
        .with_virtual_hosted_style_request(false)
        .with_access_key_id(std::fs::read_to_string(std::env::var("FERRUM_METRICS_S3_TEST_ACCESS_FILE").unwrap()).unwrap().trim())
        .with_secret_access_key(std::fs::read_to_string(std::env::var("FERRUM_METRICS_S3_TEST_SECRET_FILE").unwrap()).unwrap().trim())
        .build()
        .unwrap();
    let key = ObjectPath::from(format!("{prefix}orders.csv"));
    writer.put(&key, PutPayload::from(ORDERS)).await.unwrap();
    let north = Allowed { rows: vec![RowRule { column: "region".into(), values: vec!["North".into()], any_case: false }], ..everything() };
    let got = one(&e, "select sum(total) from orders", north).await;
    writer.delete(&key).await.unwrap();
    assert_eq!(got.as_deref(), Some("150.0"));
}
