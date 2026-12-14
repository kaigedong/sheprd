//! What Git found for a Herdr 1 snapshot's folders is the window's: a new
//! state from the connection keeps it rather than dropping it until the next
//! window tick regroups the sidebar.

use super::*;

#[test]
fn a_connection_update_keeps_the_folder_checkouts() {
    let mut endpoint = Endpoint::new(LOCAL.into(), "Local".into(), ConnectTarget::Local, true);
    let found = crate::session_model::FolderCheckouts::new(
        [(
            "/repo".to_owned(),
            crate::session_model::FolderCheckout::default(),
        )]
        .into(),
    );
    endpoint.live.folder_checkouts = found.clone();
    {
        let mut state = endpoint.connection.inbox.lock().unwrap();
        state.status = ConnectionStatus::Connected;
        state.dirty = true;
    }
    endpoint.poll(Instant::now());
    assert!(endpoint.live.status.is_connected(), "the update landed");
    assert!(Arc::ptr_eq(&endpoint.live.folder_checkouts, &found));
}
