//! AXVORA Studio workbench binary.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use axum::serve;
use clap::Parser;
use tokio::net::TcpListener;

use axvora_studio::cli::find_cli;
use axvora_studio::constants::{DEFAULT_BIND, DEFAULT_PORT, DEFAULT_TIMEOUT_SECS};
use axvora_studio::http::app;
use axvora_studio::origin::is_loopback_bind;
use axvora_studio::self_test::run_self_test;
use axvora_studio::workbench::Workbench;

#[derive(Debug, Parser)]
#[command(
    name = "axvora-studio",
    about = "AXVORA Studio workbench: an optional local web view of an AXVORA project, read-only unless --allow-edit is given."
)]
struct Args {
    /// Address to bind
    #[arg(long, default_value = DEFAULT_BIND)]
    bind: String,

    /// Port to bind (0 picks one)
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,

    /// AXVORA project directory to inspect
    #[arg(long, default_value = ".")]
    project: PathBuf,

    /// Path to the axvora CLI (default: auto-detect)
    #[arg(long = "bin")]
    binary: Option<String>,

    /// CLI timeout in seconds
    #[arg(long, default_value_t = DEFAULT_TIMEOUT_SECS)]
    timeout: u64,

    /// Enable guarded editing of axvora.toml
    #[arg(long = "allow-edit")]
    allow_edit: bool,

    /// Run built-in rendering and escaping checks, then exit
    #[arg(long = "self-test")]
    self_test: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    if args.self_test {
        return ExitCode::from(run_self_test() as u8);
    }
    if args.timeout == 0 {
        eprintln!("studio: --timeout must be positive");
        return ExitCode::from(2);
    }

    let project_dir = match args.project.canonicalize() {
        Ok(path) => path,
        Err(_) => {
            // expand ~ style is not applied; match Python resolve behaviour for missing dirs
            let expanded = args.project;
            if !expanded.is_dir() {
                eprintln!(
                    "studio: project directory not found: {}",
                    expanded.display()
                );
                return ExitCode::from(2);
            }
            match expanded.canonicalize() {
                Ok(path) => path,
                Err(err) => {
                    eprintln!("studio: project directory not found: {err}");
                    return ExitCode::from(2);
                }
            }
        }
    };

    if !project_dir.is_dir() {
        eprintln!(
            "studio: project directory not found: {}",
            project_dir.display()
        );
        return ExitCode::from(2);
    }

    let cli = find_cli(args.binary.as_deref(), &project_dir);
    let workbench = Workbench::new(project_dir.clone(), cli.clone())
        .with_timeout(args.timeout)
        .with_allow_edit(args.allow_edit);

    let addr: SocketAddr = match format!("{}:{}", args.bind, args.port).parse() {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("studio: could not bind {}:{}: {err}", args.bind, args.port);
            return ExitCode::from(2);
        }
    };

    let listener = match TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("studio: could not bind {}:{}: {err}", args.bind, args.port);
            return ExitCode::from(2);
        }
    };

    let local = match listener.local_addr() {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("studio: could not read bound address: {err}");
            return ExitCode::from(2);
        }
    };

    if !is_loopback_bind(&args.bind) {
        eprintln!(
            "studio: warning: bound to {}, which is not loopback; this workbench has no authentication",
            args.bind
        );
    }

    println!("AXVORA Studio workbench: http://{local}/");
    println!("  project: {}", project_dir.display());
    println!(
        "  axvora:  {}",
        cli.as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| { "not found (pages fall back to documented contracts)".into() })
    );
    println!(
        "  mode:    {}",
        if args.allow_edit {
            "guarded editing of axvora.toml enabled"
        } else {
            "read-only (pass --allow-edit to edit axvora.toml)"
        }
    );
    println!("  press Ctrl+C to stop");

    let router = app(workbench);
    match serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        Ok(()) => {
            println!("\nstudio: stopping");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("studio: server error: {err}");
            ExitCode::from(2)
        }
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
