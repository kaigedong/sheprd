//! A local/SSH/WSL gen1 client. All transport I/O runs on a dedicated worker.
//! No reconnect/replay: commands carry the boot ID of the snapshot they act on.
//! Drain `Client::events` on a GUI background task, never block the UI thread.
#![doc = include_str!("../README.md")]
// Tests start real processes; production code builds them with `new_command`.
#![cfg_attr(test, allow(clippy::disallowed_methods))]

pub mod agent_choice;
pub mod agent_manage;
mod catalog;
pub mod clipboard;
mod compat;
pub mod config_migration;
mod connect;
#[cfg(unix)]
mod control_dir;
pub mod core_bridge;
pub mod device_tags;
mod discovery;
pub mod edited;
mod environment;
mod error;
mod event;
pub mod filesystem;
mod forward;
mod frame;
mod handle;
pub mod herdr;
mod host_theme;
#[cfg(any(windows, test))]
mod integrity;
mod limits;
pub mod link;
mod liveness;
mod local_network;
pub mod local_path;
pub mod login_env;
mod method;
pub mod one_shot;
mod options;
pub mod private_endpoint;
pub mod private_file;
mod process;
mod queue;
pub mod relay_host;
mod remote_host;
mod script;
pub mod scrollback;
mod session;
pub mod sessions;
pub mod settings_files;
pub mod ssh;
mod surface_images;
pub mod task_scheduler;
pub mod terminal_attach;
pub mod text;
mod transport;
mod upload;
pub mod workspaces;
pub mod wsl;

#[cfg(all(test, unix))]
#[path = "../../test-support/executable.rs"]
mod test_executable;
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(unsafe_code)]
#[path = "../../test-support/process.rs"]
mod test_process;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

pub use crossbeam_channel::Receiver;
pub use sheprd_protocol as protocol;

pub use catalog::{
    SavedHost, load_saved_host_selection, load_saved_hosts, store_saved_host,
    store_saved_host_selection, valid_profile_id,
};
pub use clipboard::{ClipboardImageCancellation, ClipboardImageUpload};
pub use compat::{MIN_HERDR_VERSION, VersionMismatch};
pub use connect::{Transport, connect, connect_with_connector, connect_with_surface_active};
#[cfg(feature = "cloud")]
pub use discovery::CloudProvider;
pub use discovery::{ConnectTarget, local_var, session_socket, set_login_config_home};
pub use environment::set_command_environment;
/// Error returned when queueing commands; also available as the crate's `Error`.
pub use error::Error as SendError;
pub use error::{Error, Result, StorageOperation};
pub use event::ClientEvent;
pub use forward::{ForwardEvent, PortForward, SharedForward, preferred_local_port};
pub use handle::{Client, ClientHandle};
pub use host_theme::HostTheme;
pub use limits::COMMAND_TIMEOUT;
pub use liveness::Suspicion;
pub use local_network::{LocalNetworkAccess, local_network_access, wait_for_local_network};
pub use method::Method;
pub use options::ConnectOptions;
#[cfg(windows)]
pub use process::CREATE_NO_WINDOW;
pub use process::{new_command, seal_commands};
pub use remote_host::RemoteHost;
pub use script::{
    ScriptHost, ScriptLimits, quoted_line, run_script, run_script_command, shell_quote,
};
pub use sessions::{
    LocalSession, RemoteSession, SessionState, delete_local_session, delete_remote_session,
    list_local_sessions, list_remote_sessions, list_running_sessions_in,
};
pub use ssh::mux::Lane as SshLane;
pub use ssh::{
    Bridge, SshChannel, connect_command, powershell_command, remote_socket, rides_own_master,
    script_command, serve_command, shared_generation, shared_script_command,
    shared_script_command_until,
};
pub use ssh::{
    Destination, FORWARD_READY, HostKeyFingerprint, HostKeyScan, HostKeys, HostProbe,
    MAX_UNVERIFIED_HOSTS, NewHostKey, RouteKind, RouteProbeOutcome, SshFailure, TailscaleCheck,
    classify_host, classify_ssh_target, confirm_host_key, forward_command, known_host_keys,
    probe_host, probe_host_with, probe_ssh_route_rtt, register_verified_route, relay_region,
    remote_config_value, remote_origin_url, resolve_destination, scan_host_key, set_host_keys,
    set_unverified_hosts, target_host_name, trust_host_key, write_verified_route_known_hosts,
};
pub use surface_images::{
    ImageStore, MAX_IMAGE_BYTES, MAX_IMAGE_SIDE, MAX_IMAGES, MAX_PLACEMENTS, SurfaceImage,
    SurfaceImages, valid_asset,
};
pub use terminal_attach::TerminalAttach;
pub use transport::Stream;
#[cfg(windows)]
pub use transport::{overlapped_output, pipe_available};
pub use upload::{
    DeliveryDestination, DeliveryError, deliver_to_host, deliver_to_host_with,
    remove_uploaded_files, remove_uploaded_files_with, upload_files, upload_files_with,
};
pub use wsl::{
    WslHost, WslHosts, add_wsl_host, delete_distro_session, list_distro_sessions, list_distros,
    list_running_distros, load_wsl_hosts, load_wsl_hosts_at, probe_distro, remove_wsl_host,
    store_wsl_selection, valid_distro, wsl_api_bridge, wsl_hosts_path, wsl_paths,
    wsl_shell_command,
};
