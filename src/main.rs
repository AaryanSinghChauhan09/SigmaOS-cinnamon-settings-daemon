//! sigmaos-cinnamon-settings-daemon — service supervisor CLI.
//!
//! Commands: start <name> <command...> | stop <name> | status <name> | list | restart <name> <command...>
//! Records live in $XDG_RUNTIME_DIR/sigmaos-services/ (or XDG state fallback).

// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
use sigmaos_cinnamon_settings_daemon::supervisor;
use std::io::Write;
use std::process::ExitCode;

fn out(s: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{s}");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: sigmaos-cinnamon-settings-daemon start|stop|status|list|restart ...");
        return ExitCode::from(2);
    }
    match args[0].as_str() {
        "start" | "restart" => {
            if args.len() < 3 {
                eprintln!(
                    "usage: sigmaos-cinnamon-settings-daemon {} <name> <command...>",
                    args[0]
                );
                return ExitCode::from(2);
            }
            let name = &args[1];
            let command = args[2..].join(" ");
            if args[0] == "restart" {
                let _ = supervisor::stop(name);
            }
            match supervisor::start(name, &command) {
                Ok(rec) => {
                    out(&format!("started {} (pid {})", rec.name, rec.pid));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "stop" => match supervisor::stop(&args[1]) {
            Ok(()) => {
                out(&format!("stopped {}", args[1]));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        "status" => match supervisor::status(&args[1]) {
            Ok(rec) => {
                out(&format!(
                    "{} pid={} alive={} cmd={} started={}",
                    rec.name,
                    rec.pid,
                    supervisor::pid_alive(rec.pid),
                    rec.command,
                    rec.started_at
                ));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        "list" => {
            let services = supervisor::list();
            if services.is_empty() {
                out("no services");
            }
            for (rec, alive) in services {
                out(&format!(
                    "{}	pid={}	{}	{}",
                    rec.name,
                    rec.pid,
                    if alive { "running" } else { "dead" },
                    rec.command
                ));
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("unknown command: {}", args[0]);
            ExitCode::from(2)
        }
    }
}
