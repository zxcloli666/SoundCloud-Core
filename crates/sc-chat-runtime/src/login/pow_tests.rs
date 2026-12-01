use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use sc_chat::crypto::DeviceKeys;
use sc_chat::sc_chat_wire::pow::{POW_V, verify};
use sc_chat::sc_chat_wire::proto::Pow;
use uuid::Uuid;

use super::LOGIN;
use super::exchange::Signer;
use super::pow::prove;

const VECTOR_PUB: [u8; 32] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31,
];

fn vector() -> Pow {
    Pow {
        v: POW_V,
        seed: vec![7; 32],
        effort: 20,
        nonce: hex::decode("00000000000000000000000000000002").unwrap(),
        solution: hex::decode("5a559561b84137927e497d5f68ada6ec").unwrap(),
    }
}

fn signer() -> Signer {
    Signer {
        device_id: Uuid::new_v4(),
        keys: Arc::new(DeviceKeys::generate().unwrap()),
    }
}

#[test]
fn the_core_vector_is_bound_to_the_path_it_was_made_for() {
    assert_eq!(verify(&vector(), &VECTOR_PUB, "/auth/x"), Ok(()));
    assert!(verify(&vector(), &VECTOR_PUB, LOGIN).is_err());
}

#[tokio::test]
async fn a_proof_covers_the_inner_path_and_the_device_key() {
    let signer = signer();
    let cancel = Arc::new(AtomicBool::new(false));
    let proof = prove(&signer, LOGIN, vec![7; 32], 20, cancel)
        .await
        .unwrap();
    let key = signer.keys.auth_public();
    assert_eq!(verify(&proof, &key, LOGIN), Ok(()));
    assert!(verify(&proof, &key, "/auth/x").is_err());
    assert!(verify(&proof, &VECTOR_PUB, LOGIN).is_err());
    assert_eq!((proof.seed, proof.effort), (vec![7; 32], 20));
}

#[tokio::test]
async fn a_short_seed_is_a_protocol_error() {
    let cancel = Arc::new(AtomicBool::new(false));
    let result = prove(&signer(), LOGIN, vec![1; 5], 20, cancel).await;
    assert_eq!(result.err(), Some(sc_chat::ChatError::Protocol));
}

#[tokio::test]
async fn a_cancelled_flag_stops_the_proof() {
    let cancel = Arc::new(AtomicBool::new(true));
    let result = prove(&signer(), LOGIN, vec![7; 32], u32::MAX, cancel).await;
    assert_eq!(result.err(), Some(sc_chat::ChatError::NotReady));
}
