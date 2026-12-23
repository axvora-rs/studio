//! HTML page rendering for the workbench.

mod config;
mod doctor;
mod pages;

pub use config::render_config_page;
pub use doctor::{render_doctor_json, render_doctor_page, render_doctor_summary};
pub use pages::{
    card, render_commands_page, render_dashboard, render_edit_outcome, render_error_page,
    render_new_page, render_not_found, render_page,
};
