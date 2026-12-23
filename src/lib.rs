//! AXVORA Studio workbench library: CLI-backed local HTTP views.

pub mod cli;
pub mod config_edit;
pub mod constants;
pub mod dispatch;
pub mod doctor;
pub mod escape;
pub mod http;
pub mod origin;
pub mod render;
pub mod self_test;
pub mod workbench;

pub use cli::{CliResult, CliRunner, find_cli, run_cli, run_cli_defaults};
pub use config_edit::{
    EditOutcome, EditRejected, apply_config_edit, process_post, resolve_config_target,
    write_config_atomically,
};
pub use constants::*;
pub use dispatch::{DispatchResponse, dispatch};
pub use escape::{e, e_opt, pre};
pub use http::app;
pub use origin::{check_request_origin, is_loopback_bind, is_loopback_hostname};
pub use self_test::run_self_test;
pub use workbench::Workbench;
