use super::{
    live::{post, request},
    *,
};

const SAVE: &str = "/api/memory/remember";
const CONSENT: &str = "/api/memory/consent";
const EXPORT: &str = "/api/memory/export";

fn fact(text: &str) -> Value {
    json!({"sentence":text,"scope":"everywhere"})
}

#[tokio::test]
async fn only_the_direct_window_can_opt_in_and_no_draft_is_kept() {
    let app = service().await;
    let yes = json!({"enabled":true});
    let refused = call(&app, Method::POST, CONSENT, &yes.to_string()).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let text = "Count the pebbles by hand.";
    let off = post(&app, SAVE, fact(text)).await;
    assert_eq!(off.status, StatusCode::CONFLICT);
    assert_eq!(off.json::<Value>()["offer"]["deed"]["do"], "enable_memory");
    assert!(!String::from_utf8_lossy(&off.body).contains(text));
    assert_eq!(post(&app, CONSENT, yes).await.status, StatusCode::OK);
    let mut forwarded = request(SAVE, fact(text));
    forwarded
        .headers_mut()
        .insert("x-forwarded-host", "127.0.0.1:7777".parse().unwrap());
    assert_eq!(send(&app, forwarded).await.status, StatusCode::FORBIDDEN);
    assert_eq!(
        post(&app, EXPORT, json!({})).await.json::<Value>(),
        json!([])
    );
}
