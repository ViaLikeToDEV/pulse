#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod config;
mod hotkey;
mod logging;
mod metrics;
mod perf;
mod render;
mod startup;
mod theme;
mod tray;
mod util;
mod window;

use std::path::PathBuf;

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == name {
            return it.next().cloned();
        }
        if let Some(rest) = a.strip_prefix(&format!("{name}=")) {
            return Some(rest.to_string());
        }
    }
    None
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = arg_value(&args, "--out").map(PathBuf::from);

    if has_flag(&args, "--version") || has_flag(&args, "-V") {
        perf::emit(&format!("pulse {}", version()), out.as_deref());
        return;
    }
    if has_flag(&args, "--help") || has_flag(&args, "-h") {
        perf::emit(
            "pulse - lightweight resource monitoring overlay\n\n\
             Usage:\n  pulse                     run the overlay\n  pulse --startup           run (started at logon)\n  pulse --bridge            elevated CPU temperature helper\n  pulse --enable-cpu-temp   set up CPU temperature (elevated)\n  pulse --disable-cpu-temp  remove CPU temperature helper (elevated)\n  pulse --diagnose          print sensor diagnostics (JSON)\n  pulse --perf [seconds]    run a performance self-test\n  pulse --version\n\n\
             Common options:\n  --out <path>              also write output to a file",
            out.as_deref(),
        );
        return;
    }
    if has_flag(&args, "--bridge") {
        std::process::exit(bridge::run());
    }
    if has_flag(&args, "--enable-cpu-temp") {
        std::process::exit(startup::enable_cpu_temp());
    }
    if has_flag(&args, "--disable-cpu-temp") {
        std::process::exit(startup::disable_cpu_temp());
    }
    if has_flag(&args, "--diagnose") {
        perf::diagnose(out);
        return;
    }
    if has_flag(&args, "--autostart") {
        match arg_value(&args, "--autostart") {
            Some(value) => {
                let enabled = matches!(value.as_str(), "on" | "1" | "true" | "enable");
                let ok = startup::set_autostart(enabled);
                perf::emit(
                    &format!(
                        "autostart {} -> {}",
                        if enabled { "on" } else { "off" },
                        if ok { "ok" } else { "failed" }
                    ),
                    out.as_deref(),
                );
                std::process::exit(if ok { 0 } else { 1 });
            }
            None => {
                perf::emit(
                    &format!(
                        "autostart={}",
                        if startup::autostart_enabled() { "on" } else { "off" }
                    ),
                    out.as_deref(),
                );
                return;
            }
        }
    }

    let mut opts = window::RunOptions {
        startup: has_flag(&args, "--startup"),
        perf_seconds: None,
        out,
    };
    if let Some(idx) = args.iter().position(|a| a == "--perf") {
        let seconds = args
            .get(idx + 1)
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(10);
        opts.perf_seconds = Some(seconds.max(1));
    } else if let Some(value) = arg_value(&args, "--perf") {
        if let Ok(seconds) = value.parse::<u32>() {
            opts.perf_seconds = Some(seconds.max(1));
        }
    }

    let code = window::run(opts);
    std::process::exit(code);
}
