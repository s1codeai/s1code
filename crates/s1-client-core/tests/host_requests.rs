#![cfg(all(feature = "remote", not(target_arch = "wasm32")))]

use s1_client_core::net::remote::{Failure, account::Storage};
use s1_protocol::connect::host_request::Status;
use std::{env, path::Path};

#[tokio::test]
#[ignore = "driven by tests/connect/host-requests.test.mjs"]
async fn decide_listed_host_request() {
    let home = env::var("S1_HOST_TEST_CLIENT").unwrap();
    let account = Storage::at(Path::new(&home)).active().await.unwrap();
    let mut list = account.host_requests().await.unwrap();
    assert_eq!(list.len(), 1);
    let item = list.pop().unwrap();
    assert_eq!(item.code.unwrap(), env::var("S1_HOST_TEST_CODE").unwrap());
    let record = item.record;
    assert_eq!(record.status, Status::Pending);
    assert!(!record.reported.host_name.is_empty());
    let id = &record.request_id;
    assert_eq!(id.as_str(), env::var("S1_HOST_TEST_ID").unwrap());
    let next = match env::var("S1_HOST_TEST_DECISION").unwrap().as_str() {
        "approve" => {
            let mismatch = account
                .approve_host_request(id, &record.environment_public_key, "wrong")
                .await;
            assert_eq!(mismatch, Err(Failure::IdentityMismatch));
            account
                .approve_host_request(
                    id,
                    &record.environment_public_key,
                    &record.host_key_thumbprint,
                )
                .await
                .unwrap();
            Some(Status::Approved)
        }
        "reject" => {
            account.reject_host_request(id).await.unwrap();
            None
        }
        unexpected => panic!("unexpected decision {unexpected}"),
    };
    let list = account.host_requests().await.unwrap();
    assert_eq!(list.first().map(|item| item.record.status), next);
}
