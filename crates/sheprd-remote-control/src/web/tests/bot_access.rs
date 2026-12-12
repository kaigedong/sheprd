use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::{Value, json};

async fn owned(state: &Shared, token: &str, body: Value) -> Value {
    let mut req = post("/api/v2/bots", body);
    req.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    let (code, _, body) = send(state, req).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn bot_access_uses_one_time_signatures_and_never_returns_an_owner_token() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    assert_eq!(
        send(&state, post("/api/v2/bots", json!({"op":"list"})))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (_, token) = signed_in(&state, 1);
    let first = owned(
        &state,
        &token,
        json!({"op":"create","revision":0,"profile":{
            "name":"Kite","model":"local","memory":"private-canary"
        }}),
    )
    .await;
    let key = SigningKey::from_slice(&[7; 32]).unwrap();
    let bot = &first["bots"][0]["id"];
    let page=owned(&state,&token,json!({
        "op":"invite","bot":bot,"revision":0,"key":B64.encode(key.verifying_key().to_sec1_bytes().as_ref()),
        "label":"Sam","brief":"Write walking guides"
    })).await;
    let grant = page["invitations"][0]["id"].as_str().unwrap();
    let (_, _, body) = send(&state, post("/api/v2/bots/challenge", json!({}))).await;
    let challenge: Value = serde_json::from_str(&body).unwrap();
    let nonce = challenge["nonce"].as_str().unwrap();
    let body = r#"{"op":"accept","revision":0}"#;
    let message = format!("sheprd-bot-v1\n{grant}\n{nonce}\n{body}");
    let signature: Signature = key.sign(message.as_bytes());
    let request = || {
        post(
            "/api/v2/bots/recipient",
            json!({
                "grant":grant,"nonce":nonce,"body":body,"signature":B64.encode(signature.to_bytes())
            }),
        )
    };
    let (code, _, reply) = send(&state, request()).await;
    assert_eq!(code, StatusCode::OK);
    assert!(!reply.contains("private-canary") && !reply.contains(&token));
    assert!(reply.contains("Write walking guides"));
    assert_eq!(send(&state, request()).await.0, StatusCode::FORBIDDEN);
}
