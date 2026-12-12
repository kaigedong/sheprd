use super::*;

#[test]
fn create_honors_the_phone_relay_for_both_modes() -> Result<(), serde_json::Error> {
    for mode in ["live", "static"] {
        let mut body = json!({"mode": mode, "lifetime_secs": 900});
        let legacy: Choice = serde_json::from_value(body.clone())?;
        assert_eq!(legacy.create_request("p1").relay, None);

        let url = "https://relay.example:8443/team";
        body["relay"] = json!(url);
        let choice: Choice = serde_json::from_value(body)?;
        assert_eq!(choice.create_request("p1").relay, Some(url));
    }
    Ok(())
}
