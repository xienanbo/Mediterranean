use clap::{Arg, ArgAction, Command, CommandFactory};
use serde_json::{Value, json};

use crate::Cli;

pub fn build_manifest() -> Value {
    let cmd = Cli::command();
    let commands: Vec<Value> = cmd
        .get_subcommands()
        .map(|sub| {
            let mut path = vec![sub.get_name().to_string()];
            command_node(sub, &mut path)
        })
        .collect();

    json!({
        "schema_version": "1.0",
        "name": "mediterranean",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Mediterranean: AI-callable cross-platform ops workbench (CLI entry)",
        "usage": "mediterranean [--json] [--data-dir DIR] <command> [options]",
        "conventions": {
            "json_flag": "--json",
            "data_dir_flag": "--data-dir",
            "note": "Pass --json for machine-readable output. Human confirmation prompts are only available on an interactive terminal; non-interactive calls that need confirmation fail with error code confirmation_required (exit 3)."
        },
        "output_envelope": {
            "ok": "bool",
            "data": "any (null on error)",
            "error": { "code": "string", "message": "string" },
            "meta": { "version": "string", "elapsed_ms": "u64", "timestamp": "RFC3339 string" }
        },
        "exit_codes": {
            "0": "success",
            "1": "error (not_found / internal / host_key / ssh / vault / storage)",
            "2": "invalid_input",
            "3": "confirmation_required or confirmation_denied",
            "4": "policy_denied"
        },
        "risk_levels": {
            "low": "read-only or metadata operation",
            "medium": "modifies local configuration or connects to a host",
            "high": "executes commands on hosts or handles secrets"
        },
        "commands": commands,
        "modules": application::builtin_modules(),
    })
}

fn command_node(cmd: &Command, path: &mut Vec<String>) -> Value {
    let full_path = path.join(" ");
    let args: Vec<Value> = cmd
        .get_arguments()
        .filter(|arg| !matches!(arg.get_id().as_str(), "help" | "version"))
        .map(arg_node)
        .collect();

    let mut subcommands: Vec<Value> = Vec::new();
    for sub in cmd.get_subcommands() {
        path.push(sub.get_name().to_string());
        subcommands.push(command_node(sub, path));
        path.pop();
    }

    let mut node = json!({
        "path": full_path,
        "summary": cmd.get_about().map(|s| s.to_string()).unwrap_or_default(),
        "risk": risk_for(&full_path),
        "args": args,
        "subcommands": subcommands,
    });
    if full_path == "exec" || full_path == "module run" {
        node["requires_policy_gate"] = Value::Bool(true);
        node["requires_host_key_trust"] = Value::Bool(true);
    }
    if full_path == "host test" {
        node["requires_host_key_trust"] = Value::Bool(true);
    }
    if full_path == "host edit" {
        node["requires_vault"] = Value::Bool(true);
    }
    if matches!(
        full_path.as_str(),
        "cloud sync"
            | "cloud cost"
            | "cloud account test"
            | "registry sync"
            | "registry source test"
            | "architecture runtime"
            | "alert test"
    ) {
        node["calls_external_api"] = Value::Bool(true);
    }
    node
}

fn arg_node(arg: &Arg) -> Value {
    let takes_value = !matches!(
        arg.get_action(),
        ArgAction::SetTrue | ArgAction::SetFalse | ArgAction::Count | ArgAction::Help | ArgAction::Version
    );
    let possible_values: Vec<String> = arg
        .get_possible_values()
        .iter()
        .map(|value| value.get_name().to_string())
        .collect();
    json!({
        "name": arg.get_id().as_str(),
        "long": arg.get_long(),
        "short": arg.get_short().map(|c| c.to_string()),
        "help": arg.get_help().map(|s| s.to_string()).unwrap_or_default(),
        "required": arg.is_required_set(),
        "takes_value": takes_value,
        "value_name": arg.get_value_names().and_then(|names| names.first().map(|s| s.to_string())),
        "possible_values": possible_values,
        "global": arg.is_global_set(),
    })
}

fn risk_for(path: &str) -> &'static str {
    match path {
        "exec" | "module run" | "vault get" | "vault set" | "vault delete" => "high",
        "host add" | "host edit" | "host remove" | "host test" | "host import" | "known-hosts remove"
        | "cloud account add" | "cloud account edit" | "cloud account remove"
        | "cloud account test" | "cloud sync"
        | "registry source add" | "registry source edit" | "registry source remove"
        | "registry source test" | "registry sync"
        | "alert channel add" | "alert channel remove" | "alert rule add"
        | "alert rule remove" | "alert test" => "medium",
        "host list" | "policy check" | "policy list" | "vault list" | "known-hosts list"
        | "module list" | "manifest" | "host" | "policy" | "vault" | "known-hosts" | "module"
        | "cloud" | "cloud account" | "cloud account list" | "cloud instances" | "cloud cost"
        | "registry" | "registry source" | "registry source list" | "registry services"
        | "registry instances" | "registry configs" | "architecture" | "architecture graph"
        | "architecture runtime"
        | "alert" | "alert channel" | "alert channel list" | "alert rule" | "alert rule list"
        | "alert history" => "low",
        _ => "medium",
    }
}
