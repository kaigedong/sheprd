use crate::codex::bridge::tests::*;

fn send(bridge: &mut Bridge, text: &str) -> Vec<Out> {
    bridge.on_session(request(
        8,
        "session/prompt",
        json!({"sessionId": THREAD, "prompt": [{"type":"text","text":text}]}),
    ))
}

#[test]
fn commands_start_real_operations_and_reject_extra_input() {
    for (command, method) in [
        ("/review ", "review/start"),
        ("/compact", "thread/compact/start"),
    ] {
        let mut bridge = opened();
        assert!(response(&send(&mut bridge, &format!("{command} extra"))[0], 8).is_err());
        let operation = send(&mut bridge, command);
        let message = harness(&operation[0]);
        assert_eq!(message["method"], method);
        assert_eq!(message["params"]["threadId"], THREAD);
        if method == "review/start" {
            assert_eq!(message["params"]["target"]["type"], "uncommittedChanges");
        }
        bridge.on_harness(&answer(&message["id"], json!({})));
        notify(
            &mut bridge,
            "turn/started",
            json!({"threadId": THREAD, "turn":{"id":"one"}}),
        );
        let done = notify(
            &mut bridge,
            "turn/completed",
            json!({"threadId": THREAD, "turn":{"id":"one","status":"completed"}}),
        );
        assert!(response(done.last().unwrap(), 8).is_ok());
    }
}

#[test]
fn skills_are_local_to_the_thread_and_refresh() {
    let mut bridge = opened();
    let id = *bridge
        .pending
        .iter()
        .find(|(_, p)| matches!(p, Pending::Skills))
        .unwrap()
        .0;
    let list = bridge.on_harness(&answer(
        &json!(id),
        json!({"data":[{"skills":[
            {"name":"pdf","enabled":true,"description":"Read PDFs"},
            {"name":"pdf","enabled":true},{"name":"hidden","enabled":false},
            {"name":"two words","enabled":true}
        ]}]}),
    ));
    let commands = &update(&list[0])["availableCommands"];
    assert_eq!(commands.as_array().unwrap().len(), 3);
    assert_eq!(commands[2]["name"], "skill:pdf");
    let refresh = notify(&mut bridge, "skills/changed", json!({}));
    let call = harness(&refresh[0]);
    assert_eq!(call["method"], "skills/list");
    assert_eq!(call["params"]["cwds"], json!(["/work"]));
    assert!(response(&send(&mut bridge, "/skill:hidden")[0], 8).is_err());
    let turn = send(&mut bridge, "/skill:pdf Read it");
    assert_eq!(
        harness(&turn[0])["params"]["input"][0]["text"],
        "$pdf Read it"
    );
}
