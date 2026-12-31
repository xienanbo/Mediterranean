//! Declarative command policy engine.
//!
//! Built-in rules cover common dangerous / mutating commands. Users can add
//! rules in `policy.toml` inside the data directory. Evaluation is
//! deny-first: any matching `deny` rule wins, otherwise the first matching
//! `require_confirm` rule applies, otherwise the command is allowed.
//!
//! Built-in rules are matched against several "command views" derived from
//! the raw command so that trivial shell obfuscation does not bypass them:
//!   - the raw command as provided
//!   - the command with quotes / backslash escapes removed, `${IFS}`/`$IFS`
//!     normalized to spaces, and whitespace collapsed
//!   - every simple command split on shell separators (`;`, `&&`, `||`, `|`,
//!     `&`, newlines, subshells, command substitutions, backticks)
//!   - each simple command with leading env assignments, shell control
//!     keywords, redirections and wrappers (`sudo`, `env`, `nohup`, `nice`,
//!     `timeout`, `xargs`, `command`, `exec`, `doas`, `pkexec`, ...) stripped
//!   - commands nested inside `sh -c` / `bash -lc` / `eval` / `su -c`,
//!     recursively
//!   - executable paths reduced to their basename (`/sbin/reboot` → `reboot`)
//!
//! Custom rules from `policy.toml` are matched against the same views.

use std::collections::HashSet;
use std::path::Path;

use domain::{
    OperationCheckInput, OperationRule, PolicyCheckInput, PolicyDecision, PolicyEffect,
    PolicyRule,
};
use ports::{PolicyEngine, PortError};
use regex::Regex;
use serde::Deserialize;

struct CompiledRule {
    rule: PolicyRule,
    regex: Regex,
}

struct CompiledOperationRule {
    rule: OperationRule,
    regex: Regex,
}

pub struct TomlPolicy {
    rules: Vec<CompiledRule>,
    operation_rules: Vec<CompiledOperationRule>,
}

#[derive(Deserialize, Default)]
struct PolicyFile {
    #[serde(default)]
    rules: Vec<PolicyRule>,
    #[serde(default)]
    operation_rules: Vec<OperationRule>,
}

impl TomlPolicy {
    /// Load `policy.toml`, creating a template file on first run.
    pub fn load_or_create(path: &Path) -> Result<Self, PortError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| PortError::Policy(format!("create policy dir: {e}")))?;
        }
        if !path.exists() {
            std::fs::write(path, DEFAULT_POLICY_TOML)
                .map_err(|e| PortError::Policy(format!("write default policy: {e}")))?;
        }
        let raw = std::fs::read_to_string(path)
            .map_err(|e| PortError::Policy(format!("read policy file: {e}")))?;
        Self::from_toml(&raw)
    }

    pub fn from_toml(raw: &str) -> Result<Self, PortError> {
        let file: PolicyFile =
            toml::from_str(raw).map_err(|e| PortError::Policy(format!("parse policy: {e}")))?;
        let mut rules = Vec::new();
        for rule in builtin_rules().into_iter().chain(file.rules) {
            let regex = Regex::new(&rule.pattern)
                .map_err(|e| PortError::Policy(format!("invalid pattern in rule '{}': {e}", rule.id)))?;
            rules.push(CompiledRule { rule, regex });
        }
        let mut operation_rules = Vec::new();
        for rule in builtin_operation_rules()
            .into_iter()
            .chain(file.operation_rules)
        {
            let regex = Regex::new(&rule.pattern).map_err(|e| {
                PortError::Policy(format!(
                    "invalid pattern in operation rule '{}': {e}",
                    rule.id
                ))
            })?;
            operation_rules.push(CompiledOperationRule { rule, regex });
        }
        Ok(Self {
            rules,
            operation_rules,
        })
    }
}

fn host_matches(rule: &PolicyRule, input: &PolicyCheckInput) -> bool {
    if rule.hosts.is_empty() {
        return true;
    }
    rule.hosts.iter().any(|entry| {
        if let Some(tag) = entry.strip_prefix("tag:") {
            input.host_tags.iter().any(|t| t == tag)
        } else {
            input.host_name.as_deref() == Some(entry.as_str())
                || input.host_tags.iter().any(|t| t == entry)
        }
    })
}

impl TomlPolicy {
    fn evaluate_depth(&self, input: &PolicyCheckInput, depth: usize) -> PolicyDecision {
        let views = command_views(&input.command);
        let mut confirm_matches: Vec<(String, String)> = Vec::new();
        for compiled in &self.rules {
            if !host_matches(&compiled.rule, input) {
                continue;
            }
            if !views.iter().any(|view| compiled.regex.is_match(view)) {
                continue;
            }
            match compiled.rule.effect {
                PolicyEffect::Deny => {
                    return PolicyDecision::Deny {
                        rule_id: compiled.rule.id.clone(),
                        reason: compiled.rule.description.clone(),
                    };
                }
                PolicyEffect::RequireConfirm => {
                    confirm_matches.push((
                        compiled.rule.id.clone(),
                        compiled.rule.description.clone(),
                    ));
                }
            }
        }
        if confirm_matches.is_empty() && has_file_write_redirect(&input.command) {
            confirm_matches.push((
                "confirm-write-redirect".to_string(),
                "重定向写入文件".to_string(),
            ));
        }
        if confirm_matches.is_empty() {
            return PolicyDecision::Allow;
        }
        let only_substitution = confirm_matches
            .iter()
            .all(|(rule_id, _)| rule_id == "confirm-command-substitution");
        if !only_substitution {
            let (rule_id, reason) = confirm_matches.into_iter().next().unwrap();
            return PolicyDecision::RequireConfirm { rule_id, reason };
        }
        let (rule_id, reason) = confirm_matches[0].clone();
        if depth >= MAX_DEPTH || substitution_in_command_position(&input.command) {
            return PolicyDecision::RequireConfirm { rule_id, reason };
        }
        let inners = collect_command_substitutions(&input.command);
        if inners.is_empty() {
            return PolicyDecision::RequireConfirm { rule_id, reason };
        }
        for inner in inners {
            if inner.trim().is_empty() {
                continue;
            }
            let nested = PolicyCheckInput {
                command: inner,
                host_name: input.host_name.clone(),
                host_tags: input.host_tags.clone(),
            };
            match self.evaluate_depth(&nested, depth + 1) {
                PolicyDecision::Allow => {}
                other => return other,
            }
        }
        PolicyDecision::Allow
    }
}

impl PolicyEngine for TomlPolicy {
    fn evaluate(&self, input: &PolicyCheckInput) -> PolicyDecision {
        self.evaluate_depth(input, 0)
    }

    fn rules(&self) -> Vec<PolicyRule> {
        self.rules.iter().map(|r| r.rule.clone()).collect()
    }

    fn evaluate_operation(&self, input: &OperationCheckInput) -> PolicyDecision {
        let mut confirm_match: Option<(String, String)> = None;
        for compiled in &self.operation_rules {
            if compiled.rule.operation != input.operation {
                continue;
            }
            if !compiled.regex.is_match(&input.command) {
                continue;
            }
            match compiled.rule.effect {
                PolicyEffect::Deny => {
                    return PolicyDecision::Deny {
                        rule_id: compiled.rule.id.clone(),
                        reason: compiled.rule.description.clone(),
                    };
                }
                PolicyEffect::RequireConfirm => {
                    if confirm_match.is_none() {
                        confirm_match = Some((
                            compiled.rule.id.clone(),
                            compiled.rule.description.clone(),
                        ));
                    }
                }
            }
        }
        match confirm_match {
            Some((rule_id, reason)) => PolicyDecision::RequireConfirm { rule_id, reason },
            None => PolicyDecision::Allow,
        }
    }

    fn operation_rules(&self) -> Vec<OperationRule> {
        self.operation_rules
            .iter()
            .map(|r| r.rule.clone())
            .collect()
    }
}

fn operation_rule(
    id: &str,
    operation: &str,
    description: &str,
    pattern: &str,
    effect: PolicyEffect,
) -> OperationRule {
    OperationRule {
        id: id.to_string(),
        operation: operation.to_string(),
        description: description.to_string(),
        pattern: pattern.to_string(),
        effect,
    }
}

/// Built-in operation rules for non-SSH capabilities. Evaluation runs on the
/// canonical operation text produced by the application layer and is
/// deny-first, then first require_confirm (same as host command rules).
pub fn builtin_operation_rules() -> Vec<OperationRule> {
    use PolicyEffect::{Deny, RequireConfirm};
    vec![
        // ---- git ----
        operation_rule(
            "confirm-git-discard",
            "git",
            "丢弃本地仓库的未提交修改（--discard）",
            r"(^|\s)--discard\b",
            RequireConfirm,
        ),
        operation_rule(
            "confirm-git-switch",
            "git",
            "切换本地代码仓库的版本（git switch）",
            r"(^|\s)git\s+switch\b",
            RequireConfirm,
        ),
        operation_rule(
            "deny-git-force-remote",
            "git",
            "禁止强制改写远端历史（force push）",
            r"push\b[^\n]*(--force\b|\s-f\b|--force-with-lease\b|--mirror\b|--delete\b)",
            Deny,
        ),
        // ---- jenkins (reserved for trigger/promote features) ----
        operation_rule(
            "deny-jenkins-delete",
            "jenkins",
            "禁止删除 Jenkins 任务",
            r"(^|\s)jenkins\s+(delete|remove-job)\b",
            Deny,
        ),
        operation_rule(
            "confirm-jenkins-trigger",
            "jenkins",
            "触发或停止 Jenkins 构建",
            r"(^|\s)jenkins\s+(trigger|rebuild|stop)\b",
            RequireConfirm,
        ),
    ]
}

fn rule(id: &str, description: &str, pattern: &str, effect: PolicyEffect) -> PolicyRule {
    PolicyRule {
        id: id.to_string(),
        description: description.to_string(),
        pattern: pattern.to_string(),
        effect,
        hosts: Vec::new(),
    }
}

pub fn builtin_rules() -> Vec<PolicyRule> {
    use PolicyEffect::{Deny, RequireConfirm};
    vec![
        // ---- deny (anchored at simple-command position) ----
        rule("deny-delete-root", "递归删除根目录", r"^rm\s+[^;&|]*\s(/+\*?|~/?\*?)(\s|$|[;&|])", Deny),
        rule("deny-mkfs", "格式化文件系统", r"^mkfs(\.\w+)?\b", Deny),
        rule("deny-dd-device", "向块设备写入数据", r"^dd\s+[^;&|]*\bof=/dev/", Deny),
        rule("deny-raw-disk-write", "直接写入磁盘设备", r">\s*/dev/(sd|hd|vd|nvme|xvd|mmcblk)\w*", Deny),
        rule("deny-shutdown", "关机或重启", r"^(shutdown|reboot|halt|poweroff)\b", Deny),
        rule("deny-init-runlevel", "切换运行级别", r"^(init|telinit)\s+[06]\b", Deny),
        rule("deny-fork-bomb", "Fork 炸弹", r":\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:", Deny),
        rule("deny-chmod-root-777", "对根目录递归 777", r"^chmod\s+(-[^\s]+\s+)*0?777\s+/\*?\s*$", Deny),
        rule("deny-wipe-disk", "擦除磁盘/分区", r"^(shred|wipefs)\b", Deny),
        rule("deny-userdel", "删除用户", r"^(userdel|deluser)\b", Deny),
        // ---- require confirmation ----
        rule("confirm-rm", "删除文件或目录", r"^rm\s", RequireConfirm),
        rule("confirm-sudo", "提权执行命令", r"^(sudo|su|doas|pkexec|runuser)(\s|$)", RequireConfirm),
        rule("confirm-permission", "修改权限或属主", r"^(chmod|chown|chgrp)\s", RequireConfirm),
        rule("confirm-kill", "终止进程", r"^(kill|pkill|killall)\s", RequireConfirm),
        rule("confirm-systemctl", "停止/重启/禁用系统服务", r"^systemctl\s+([^\s]+\s+)*(stop|restart|reload|disable|mask|kill|isolate|reboot|poweroff|halt|kexec|try-reboot|try-restart|reload-or-restart)\b", RequireConfirm),
        rule("confirm-service", "停止/重启服务", r"^service\s+\S+\s+(stop|restart)\b", RequireConfirm),
        rule("confirm-docker", "删除或停止容器/镜像", r"^docker\s+([^\s]+\s+)*(rm|rmi|stop|kill|restart|system\s+prune)\b", RequireConfirm),
        rule("confirm-kubectl-delete", "删除 Kubernetes 资源", r"^kubectl\s+([^\s]+\s+)*delete\b", RequireConfirm),
        rule("confirm-pkg-remove", "卸载软件包", r"^(apt-get|apt|yum|dnf|apk)\s+([^\s]+\s+)*(remove|purge|erase|del)\b", RequireConfirm),
        rule("confirm-pip-uninstall", "卸载 Python 包", r"^pip3?\s+([^\s]+\s+)*uninstall\b", RequireConfirm),
        rule("confirm-firewall", "修改防火墙规则", r"^(iptables|ip6tables|firewall-cmd|ufw|nft)\b", RequireConfirm),
        rule("confirm-crontab", "修改定时任务", r"^crontab\b", RequireConfirm),
        rule("confirm-sed-inplace", "原地修改文件内容", r"^sed\b[^\n]*\s(-[a-zA-Z]*i\b|--in-place\b)", RequireConfirm),
        rule("confirm-file-mutation", "创建/移动/写入文件", r"^(mv|truncate|tee|touch|mkdir|cp|ln|install|patch|rsync|dd)\s", RequireConfirm),
        rule("confirm-pipe-to-shell", "数据通过管道交给 shell 执行", r"\|\s*(sh|bash|zsh|dash|ksh|ash)\b", RequireConfirm),
        rule("confirm-user-mod", "新增或修改用户", r"^(useradd|usermod|adduser)\b", RequireConfirm),
        rule("confirm-arthas", "通过 Arthas 注入/执行诊断命令", r"^java\s+-jar\b[^\n]*arthas", RequireConfirm),
        rule("confirm-find-delete", "查找并删除或执行命令", r"^find\b[^\n]*\s(-delete\b|-exec(dir)?\s|-ok(dir)?\s)", RequireConfirm),
        rule("confirm-inline-interpreter", "解释器内联执行代码", r"^(python[0-9.]*\s+([^\s]+\s+)*-[a-zA-Z]*c|perl\s+([^\s]+\s+)*-[a-zA-Z]*[eE]|ruby\s+([^\s]+\s+)*-[a-zA-Z]*e|node(js)?\s+([^\s]+\s+)*(-[a-zA-Z]*e|--eval\b)|php\s+([^\s]+\s+)*-[a-zA-Z]*r|deno\s+eval\b|bun\s+(-e|eval\b))", RequireConfirm),
        rule("confirm-eval", "eval 动态执行", r"^eval\s", RequireConfirm),
        rule("confirm-shell-dynamic", "动态 shell 命令", r"^(sh|bash|dash|zsh|ksh|ash)\s+([^\s]+\s+)*-[a-zA-Z]*c\s+.*\$", RequireConfirm),
        rule("confirm-shell-stdin", "shell 从标准输入或重定向读取命令", r"^(sh|bash|dash|zsh|ksh|ash)\b[^\n]*(<<<|<<-?|<[^<&]|<$)", RequireConfirm),
        rule("confirm-dynamic-command", "变量作为命令执行", r"^\$(?:$|\(|\{|[@*#?!$-]|[0-9]+(?:\s|$)|[A-Za-z_][A-Za-z0-9_]*(?:\s|$|\$))", RequireConfirm),
        rule("confirm-awk-system", "awk 调用系统命令", r"^(awk|gawk|mawk|nawk)\b[^\n]*\bsystem\b", RequireConfirm),
        rule("confirm-sed-exec", "sed 执行 shell 命令", r"^sed\b[^\n]*(\s([0-9]+)?e(\s|$)|/e(\s|$))", RequireConfirm),
        rule("confirm-pipe-to-interpreter", "管道输入到解释器执行", r"\|\s*(python[0-9.]*|perl|ruby|node(js)?|php|deno|bun)\b", RequireConfirm),
        rule("confirm-download-and-run", "下载后立即执行", r"\b(curl|wget)\b[^\n]*(;|&&|\|\|)[^\n]*\b(sh|bash|zsh|dash|ksh|python[0-9.]*|perl|node)\b", RequireConfirm),
        rule("confirm-command-substitution", "命令替换动态执行", r"`|\$\(", RequireConfirm),
        rule("confirm-param-substring", "参数展开构造命令/路径", r"\$\{[^}]*[:%#][^}]*\}|\$\{![^}]*\}", RequireConfirm),
        rule("confirm-glob-command", "通配符作为命令名", r"^\S*[*?]\S*(\s|$)", RequireConfirm),
        rule("confirm-tar-hook", "tar 调用外部命令", r"^tar\b[^\n]*(--checkpoint-action|--to-command|--use-compress-program)\b", RequireConfirm),
        rule("confirm-source", "加载执行脚本", r"^(source|\.)\s", RequireConfirm),
    ]
}

/// Collect the inner command text of `$(...)` and backtick substitutions.
fn collect_command_substitutions(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            let mut level = 1i32;
            let mut j = i + 2;
            while j < chars.len() && level > 0 {
                if chars[j] == '(' {
                    level += 1;
                } else if chars[j] == ')' {
                    level -= 1;
                }
                j += 1;
            }
            if level == 0 {
                let inner: String = chars[i + 2..j - 1].iter().collect();
                out.push(inner);
                i = j;
                continue;
            }
        } else if chars[i] == '`' {
            let mut j = i + 1;
            while j < chars.len() {
                if chars[j] == '\\' {
                    j += 2;
                    continue;
                }
                if chars[j] == '`' {
                    break;
                }
                j += 1;
            }
            if j < chars.len() {
                let inner: String = chars[i + 1..j].iter().collect();
                out.push(inner);
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// True when a substitution/backtick appears as (or inside) the command word
/// of any simple command; those must never be auto-allowed.
fn substitution_in_command_position(raw: &str) -> bool {
    const BT_MARK: &str = "__MED_BACKTICK__";
    let marked = raw.replace('`', &format!(" {BT_MARK} "));
    let normalized = normalize_command(&marked);
    for segment in split_segments(&normalized) {
        let mut toks: Vec<String> = segment.split_whitespace().map(str::to_string).collect();
        for _ in 0..16 {
            if toks.is_empty() {
                break;
            }
            if is_assignment(&toks[0]) || is_control_keyword(&toks[0]) {
                toks.remove(0);
                continue;
            }
            if is_leading_redirection(&toks[0]) {
                let drop_n = if redirection_needs_target(&toks[0]) {
                    2.min(toks.len())
                } else {
                    1
                };
                toks.drain(..drop_n);
                continue;
            }
            let cmd = basename(&toks[0]).to_string();
            if is_wrapper(&cmd) {
                match strip_wrapper(&cmd, &toks[1..]) {
                    Some(WrapOutcome::Next(rest))
                        if !rest.is_empty() && rest.len() < toks.len() =>
                    {
                        toks = rest;
                        continue;
                    }
                    Some(WrapOutcome::Inner(_)) => {
                        // Shell/eval wrappers: be conservative when they contain substitutions.
                        return raw.contains("$(") || raw.contains('`');
                    }
                    _ => {}
                }
            }
            break;
        }
        if let Some(first) = toks.first() {
            if first == "$"
                || first.starts_with("$(")
                || first == BT_MARK
                || first.starts_with(BT_MARK)
            {
                return true;
            }
        }
    }
    false
}

const MAX_DEPTH: usize = 8;

/// All views of a command that built-in/custom rules are evaluated against.
fn command_views(raw: &str) -> Vec<String> {
    let mut set = ViewSet::default();
    set.push(raw);
    expand_views(raw, &mut set, 0);
    set.views
}

#[derive(Default)]
struct ViewSet {
    seen: HashSet<String>,
    views: Vec<String>,
}

impl ViewSet {
    fn push(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.seen.insert(trimmed.to_string()) {
            self.views.push(trimmed.to_string());
        }
    }
}

fn expand_views(raw: &str, set: &mut ViewSet, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    let normalized = normalize_command(raw);
    let mut base_texts = vec![normalized.clone()];
    let stripped = strip_shell_vars(&normalized);
    if stripped != normalized {
        base_texts.push(stripped);
    }
    let unwrapped = unwrap_command_substitutions(&normalized, 0);
    if unwrapped != normalized {
        let unwrapped_stripped = strip_shell_vars(&unwrapped);
        if !base_texts.contains(&unwrapped) {
            base_texts.push(unwrapped);
        }
        if unwrapped_stripped != normalized && !base_texts.contains(&unwrapped_stripped) {
            base_texts.push(unwrapped_stripped);
        }
    }
    if let Some(no_bt) = remove_backtick_contents(raw) {
        if no_bt != raw {
            let n2 = normalize_command(&no_bt);
            let s2 = strip_shell_vars(&n2);
            if !base_texts.contains(&n2) {
                base_texts.push(n2.clone());
            }
            if s2 != n2 && !base_texts.contains(&s2) {
                base_texts.push(s2);
            }
        }
    }
    let mut texts: Vec<String> = Vec::new();
    for base in &base_texts {
        if !texts.contains(base) {
            texts.push(base.clone());
        }
        if let Some(expanded) = brace_expand_command(base) {
            if !texts.contains(&expanded) {
                texts.push(expanded);
            }
        }
    }
    for text in &texts {
        set.push(text);
        for segment in split_segments(text) {
            process_segment_text(&segment, set, depth);
            let stripped_seg = strip_shell_vars(&segment);
            if stripped_seg != segment {
                process_segment_text(&stripped_seg, set, depth);
                continue;
            }
            if let Some(expanded_seg) = brace_expand_command(&segment) {
                if expanded_seg != segment {
                    process_segment_text(&expanded_seg, set, depth);
                }
            }
        }
    }
}

fn process_segment_text(segment: &str, set: &mut ViewSet, depth: usize) {
    let tokens: Vec<String> = segment.split_whitespace().map(str::to_string).collect();
    if tokens.is_empty() {
        return;
    }
    process_tokens(&tokens, set, depth);
}

/// Replace `$(...)` command substitutions with their inner command text
/// (one level, keeping inner substitutions intact for `strip_shell_vars`)
/// so nested dynamic commands such as `$( r$(u)m -rf /)` are evaluated.
fn unwrap_command_substitutions(input: &str, depth: usize) -> String {
    let _ = depth;
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            let mut level = 1i32;
            let mut j = i + 2;
            while j < chars.len() && level > 0 {
                if chars[j] == '(' {
                    level += 1;
                } else if chars[j] == ')' {
                    level -= 1;
                }
                j += 1;
            }
            if level == 0 {
                let inner: String = chars[i + 2..j - 1].iter().collect();
                out.push(' ');
                out.push_str(&inner);
                out.push(' ');
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Remove shell variable/parameter expansions and command substitutions from
/// a normalized command, producing a word-splicing view such as
/// `r$@m -rf /` → `rm -rf /` and `r$(u)m -rf /` → `rm -rf /`.
fn strip_shell_vars(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            match chars[i + 1] {
                '(' => {
                    let mut depth = 1i32;
                    let mut j = i + 2;
                    while j < chars.len() && depth > 0 {
                        if chars[j] == '(' {
                            depth += 1;
                        } else if chars[j] == ')' {
                            depth -= 1;
                        }
                        j += 1;
                    }
                    i = j;
                    continue;
                }
                '{' => {
                    let mut j = i + 2;
                    while j < chars.len() && chars[j] != '}' {
                        j += 1;
                    }
                    if j < chars.len() {
                        i = j + 1;
                        continue;
                    }
                }
                '@' | '*' | '#' | '?' | '$' | '!' | '-' | '0'..='9' => {
                    i += 2;
                    continue;
                }
                c if c.is_ascii_alphabetic() || c == '_' => {
                    let mut j = i + 2;
                    while j < chars.len()
                        && (chars[j].is_ascii_alphanumeric() || chars[j] == '_')
                    {
                        j += 1;
                    }
                    i = j;
                    continue;
                }
                _ => {}
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Remove backtick command substitutions entirely (assume empty output) so
/// `r`true`m -rf /` yields the spliced view `rm -rf /`.
fn remove_backtick_contents(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut in_bt = false;
    let mut saw = false;
    for c in raw.chars() {
        if c == '`' {
            in_bt = !in_bt;
            saw = true;
        } else if !in_bt {
            out.push(c);
        }
    }
    if saw {
        Some(out)
    } else {
        None
    }
}

/// Expand simple shell brace lists (`{a,b}`) into their resulting word list.
/// Shell operators and whitespace delimit words, so `{rm,-rf,/};` expands to
/// `rm -rf / ;` rather than attaching `;` to every resulting word.
fn brace_expand_command(input: &str) -> Option<String> {
    let mut changed = false;
    let mut out = String::new();
    let mut word = String::new();
    let mut count = 0usize;
    for ch in input.chars() {
        if ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '(' | ')' | '<' | '>') {
            if !flush_brace_word(&mut word, &mut out, &mut changed, &mut count) {
                return None;
            }
            if ch.is_whitespace() {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            } else {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push(ch);
                out.push(' ');
            }
        } else {
            word.push(ch);
        }
    }
    if !flush_brace_word(&mut word, &mut out, &mut changed, &mut count) {
        return None;
    }
    if changed {
        let result = out.split_whitespace().collect::<Vec<_>>().join(" ");
        if result != input {
            return Some(result);
        }
    }
    None
}

fn flush_brace_word(
    word: &mut String,
    out: &mut String,
    changed: &mut bool,
    count: &mut usize,
) -> bool {
    if word.is_empty() {
        return true;
    }
    let expanded = brace_expand_word(word, 0);
    if expanded.len() != 1 || expanded[0] != *word {
        *changed = true;
    }
    *count += expanded.len();
    if *count > 128 {
        return false;
    }
    if !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
    out.push_str(&expanded.join(" "));
    out.push(' ');
    word.clear();
    true
}

fn brace_expand_word(word: &str, depth: usize) -> Vec<String> {
    if depth > 4 {
        return vec![word.to_string()];
    }
    let chars: Vec<char> = word.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' && (i == 0 || chars[i - 1] != '$') {
            let mut level = 0i32;
            let mut close = None;
            for (j, &ch) in chars.iter().enumerate().skip(i) {
                match ch {
                    '{' => level += 1,
                    '}' => {
                        level -= 1;
                        if level == 0 {
                            close = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(j) = close {
                let inner: String = chars[i + 1..j].iter().collect();
                let mut alts = Vec::new();
                let mut cur = String::new();
                let mut lvl = 0i32;
                for ch in inner.chars() {
                    match ch {
                        '{' => {
                            lvl += 1;
                            cur.push(ch);
                        }
                        '}' => {
                            lvl -= 1;
                            cur.push(ch);
                        }
                        ',' if lvl == 0 => {
                            alts.push(cur);
                            cur = String::new();
                        }
                        _ => cur.push(ch),
                    }
                }
                alts.push(cur);
                if alts.len() > 1 {
                    let prefix: String = chars[..i].iter().collect();
                    let suffix: String = chars[j + 1..].iter().collect();
                    let mut out = Vec::new();
                    for alt in alts {
                        let candidate = format!("{prefix}{alt}{suffix}");
                        out.extend(brace_expand_word(&candidate, depth + 1));
                        if out.len() > 128 {
                            break;
                        }
                    }
                    return out;
                }
            }
        }
        i += 1;
    }
    vec![word.to_string()]
}

/// Normalize a shell command for matching: remove quotes and backslash
/// escapes, turn line continuations/backticks/newlines into separators,
/// expand `${IFS}`/`$IFS` to spaces, collapse whitespace.
fn normalize_command(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('\r') => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push(' ');
                }
                Some('\n') => out.push(' '),
                Some(c) => out.push(c),
                None => {}
            },
            '$' if chars.peek() == Some(&'\'') => {
                chars.next();
                out.push_str(&read_ansi_c_quote(&mut chars));
            }
            '$' if chars.peek() == Some(&'"') => {
                chars.next();
            }
            '\'' | '"' => {}
            '`' => out.push_str(" ; "),
            '\n' | '\r' => out.push_str(" ; "),
            c if c.is_whitespace() => out.push(' '),
            c => out.push(c),
        }
    }
    let expanded = replace_ifs(&out);
    let spaced = space_redirections(&expanded);
    spaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Insert spaces around shell redirection operators so attached forms like
/// `rm</dev/null` or `x>/dev/sda` tokenize the same way the shell does,
/// while keeping fd prefixes (`2>/dev/null`, `2>&1`) as single tokens.
fn space_redirections(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '<' || c == '>' {
            let mut word_start = out.len();
            for (idx, ch) in out.char_indices().rev() {
                if ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '(' | ')') {
                    break;
                }
                word_start = idx;
            }
            let word: String = out[word_start..].to_string();
            let mut op = String::new();
            if !word.is_empty() && word.chars().all(|d| d.is_ascii_digit()) {
                out.truncate(word_start);
                op.push_str(&word);
            }
            while i < chars.len() && (chars[i] == '<' || chars[i] == '>') {
                op.push(chars[i]);
                i += 1;
            }
            if i < chars.len() && chars[i] == '&' {
                op.push('&');
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '-') {
                    op.push(chars[i]);
                    i += 1;
                }
            }
            if !out.is_empty() {
                let last = out.chars().last().unwrap();
                if !last.is_whitespace() && !matches!(last, ';' | '|' | '&' | '(' | ')') {
                    out.push(' ');
                }
            }
            out.push_str(&op);
            out.push(' ');
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Decode the body of a `$'...'` ANSI-C quoted string (common escapes only).
fn read_ansi_c_quote(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\'' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some('\'') => out.push('\''),
                Some('"') => out.push('"'),
                Some('x') => {
                    let mut hex = String::new();
                    for _ in 0..2 {
                        if let Some(&h) = chars.peek() {
                            if h.is_ascii_hexdigit() {
                                hex.push(h);
                                chars.next();
                            } else {
                                break;
                            }
                        }
                    }
                    if !hex.is_empty() {
                        if let Ok(v) = u8::from_str_radix(&hex, 16) {
                            out.push(v as char);
                            continue;
                        }
                    }
                    out.push('x');
                    out.push_str(&hex);
                }
                Some(d) if ('0'..='7').contains(&d) => {
                    let mut oct = String::new();
                    oct.push(d);
                    for _ in 0..2 {
                        if let Some(&o) = chars.peek() {
                            if ('0'..='7').contains(&o) {
                                oct.push(o);
                                chars.next();
                            } else {
                                break;
                            }
                        }
                    }
                    if let Ok(v) = u8::from_str_radix(&oct, 8) {
                        out.push(v as char);
                    } else {
                        out.push_str(&oct);
                    }
                }
                Some(other) => out.push(other),
                None => break,
            },
            other => out.push(other),
        }
    }
    out
}

fn replace_ifs(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(pos) = rest.find('$') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        if after.starts_with("${IFS}") {
            out.push(' ');
            rest = &after[6..];
        } else if after.starts_with("$IFS") {
            // Be conservative: treat any `$IFS` prefix as the IFS separator,
            // even when followed by identifier characters.
            out.push(' ');
            rest = &after[4..];
        } else {
            out.push('$');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Split normalized command text into simple commands.
fn split_segments(normalized: &str) -> Vec<String> {
    let chars: Vec<char> = normalized.chars().collect();
    let mut segments = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let boundary = match c {
            ';' | '|' | '(' | ')' => true,
            '&' => {
                let prev = if i > 0 { Some(chars[i - 1]) } else { None };
                let next = chars.get(i + 1).copied();
                !(prev == Some('>') || next == Some('>'))
            }
            _ => false,
        };
        if boundary {
            let t = cur.trim();
            if !t.is_empty() {
                segments.push(t.to_string());
            }
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    let t = cur.trim();
    if !t.is_empty() {
        segments.push(t.to_string());
    }
    segments
}

fn process_tokens(initial: &[String], set: &mut ViewSet, depth: usize) {
    let mut toks: Vec<String> = initial.to_vec();
    for _ in 0..16 {
        if toks.is_empty() {
            break;
        }
        push_token_view(&toks, set);

        if is_assignment(&toks[0]) || is_control_keyword(&toks[0]) {
            toks.remove(0);
            continue;
        }
        if is_leading_redirection(&toks[0]) {
            let drop_n = if redirection_needs_target(&toks[0]) {
                2.min(toks.len())
            } else {
                1
            };
            toks.drain(..drop_n);
            continue;
        }

        let cmd = basename(&toks[0]).to_string();
        if is_wrapper(&cmd) {
            match strip_wrapper(&cmd, &toks[1..]) {
                Some(WrapOutcome::Next(rest)) if !rest.is_empty() && rest.len() < toks.len() => {
                    toks = rest;
                    continue;
                }
                Some(WrapOutcome::Inner(inner)) => {
                    if depth < MAX_DEPTH {
                        expand_views(&inner, set, depth + 1);
                    }
                    break;
                }
                _ => break,
            }
        }
        break;
    }
}

fn push_token_view(tokens: &[String], set: &mut ViewSet) {
    set.push(&tokens.join(" "));
    if let Some(first) = tokens.first() {
        let base = basename(first);
        if !base.is_empty() && base != first {
            let mut alt = tokens.to_vec();
            alt[0] = base.to_string();
            set.push(&alt.join(" "));
        }
    }
}

fn basename(token: &str) -> &str {
    token
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(token)
}

fn is_assignment(token: &str) -> bool {
    let Some(eq) = token.find('=') else {
        return false;
    };
    if eq == 0 {
        return false;
    }
    let name = &token[..eq];
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn is_control_keyword(token: &str) -> bool {
    matches!(
        token,
        "if" | "then"
            | "elif"
            | "else"
            | "for"
            | "while"
            | "until"
            | "do"
            | "done"
            | "fi"
            | "case"
            | "esac"
            | "select"
            | "!"
            | "{"
            | "}"
            | "time"
    )
}

fn is_leading_redirection(token: &str) -> bool {
    if token.starts_with("&>") {
        return true;
    }
    let bytes = token.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    i < bytes.len() && (bytes[i] == b'<' || bytes[i] == b'>')
}

fn redirection_needs_target(token: &str) -> bool {
    let trimmed = token.trim_start_matches(|c: char| c.is_ascii_digit());
    !trimmed.is_empty() && trimmed.chars().all(|c| c == '<' || c == '>' || c == '&')
}

/// True when the raw command contains an unquoted output redirection
/// (`>`, `>>`, `&>`, `&>>`) whose target is not a no-op stream such as
/// `/dev/null` or an fd duplication (`>&1`, `>&-`).
fn has_file_write_redirect(raw: &str) -> bool {
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                i += 2;
                continue;
            }
            '\'' => {
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i += 1;
                continue;
            }
            '"' => {
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\\' {
                        i += 2;
                        continue;
                    }
                    if chars[i] == '"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            '`' => {
                i += 1;
                while i < chars.len() && chars[i] != '`' {
                    i += 1;
                }
                i += 1;
                continue;
            }
            '>' => {
                let mut j = i + 1;
                if j < chars.len() && chars[j] == '>' {
                    j += 1;
                }
                if j < chars.len() && chars[j] == '&' {
                    let mut k = j + 1;
                    while k < chars.len() && (chars[k].is_ascii_digit() || chars[k] == '-') {
                        k += 1;
                    }
                    let boundary = k >= chars.len()
                        || chars[k].is_whitespace()
                        || matches!(chars[k], ';' | '|' | '&' | ')' | '(');
                    if k > j + 1 && boundary {
                        i = k;
                        continue;
                    }
                    // `>&word` (non-numeric word) is equivalent to `&>word`.
                    j += 1;
                }
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                let (target, next) = read_redirect_word(&chars, j);
                let target = target.trim();
                if !target.is_empty()
                    && !target.starts_with('(')
                    && !is_noop_redirect_target(target)
                {
                    return true;
                }
                i = next.max(i + 1);
                continue;
            }
            _ => i += 1,
        }
    }
    false
}

fn read_redirect_word(chars: &[char], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            if c == q {
                quote = None;
                i += 1;
                continue;
            }
            if q == '"' && c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            out.push(c);
            i += 1;
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                i += 1;
            }
            '\\' if i + 1 < chars.len() => {
                out.push(chars[i + 1]);
                i += 2;
            }
            c if c.is_whitespace() || matches!(c, ';' | '|' | '&' | ')' | '(') => break,
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    (out, i)
}

fn is_noop_redirect_target(target: &str) -> bool {
    matches!(
        target,
        "/dev/null"
            | "/dev/stdout"
            | "/dev/stderr"
            | "/dev/tty"
            | "/dev/fd/1"
            | "/dev/fd/2"
            | "/proc/self/fd/1"
            | "/proc/self/fd/2"
    )
}

fn is_wrapper(cmd: &str) -> bool {
    matches!(
        cmd,
        "sudo"
            | "doas"
            | "pkexec"
            | "runuser"
            | "env"
            | "nohup"
            | "nice"
            | "ionice"
            | "timeout"
            | "time"
            | "command"
            | "builtin"
            | "exec"
            | "xargs"
            | "watch"
            | "stdbuf"
            | "strace"
            | "ltrace"
            | "setsid"
            | "unbuffer"
            | "chroot"
            | "flock"
            | "unshare"
            | "nsenter"
            | "taskset"
            | "busybox"
            | "sh"
            | "bash"
            | "dash"
            | "zsh"
            | "ksh"
            | "ash"
            | "fish"
            | "su"
            | "eval"
    )
}

enum WrapOutcome {
    /// Remaining command tokens after removing the wrapper.
    Next(Vec<String>),
    /// Command string embedded inside a shell wrapper (`sh -c`, `eval`, ...).
    Inner(String),
}

fn next_from(args: &[String], idx: usize) -> Option<WrapOutcome> {
    if idx < args.len() {
        Some(WrapOutcome::Next(args[idx..].to_vec()))
    } else {
        None
    }
}

fn skip_options(args: &[String], value_opts: &[&str]) -> usize {
    let mut i = 0;
    while i < args.len() {
        let tok = &args[i];
        if tok == "--" {
            return i + 1;
        }
        if !tok.starts_with('-') || tok == "-" {
            break;
        }
        let mut needs_value = value_opts.contains(&tok.as_str());
        if !needs_value && tok.starts_with('-') && !tok.starts_with("--") && tok.len() > 2 {
            // Attached short option value, e.g. `sudo -uroot` or `nice -n5`.
            let attached = value_opts
                .iter()
                .any(|opt| opt.len() == 2 && opt.starts_with('-') && tok.starts_with(opt));
            if !attached {
                if let Some(last) = tok.chars().last() {
                    let last_opt = format!("-{last}");
                    needs_value = value_opts.contains(&last_opt.as_str());
                }
            }
        }
        i += if needs_value { 2 } else { 1 };
    }
    i.min(args.len())
}

fn strip_wrapper(cmd: &str, args: &[String]) -> Option<WrapOutcome> {
    match cmd {
        "sudo" | "doas" | "pkexec" | "runuser" => {
            let idx = skip_options(
                args,
                &[
                    "-u", "-g", "-h", "-p", "-C", "-D", "-R", "-r", "-t", "-T", "-U", "-G",
                    "--user", "--group", "--host", "--prompt", "--close-from", "--chdir",
                    "--chroot", "--role", "--type", "--other-user",
                ],
            );
            next_from(args, idx)
        }
        "env" => {
            let mut i = 0;
            while i < args.len() {
                let tok = &args[i];
                if tok == "--" {
                    i += 1;
                    break;
                }
                if tok == "-S" || tok == "--split-string" {
                    let rest = args[i + 1..].join(" ");
                    return if rest.trim().is_empty() {
                        None
                    } else {
                        Some(WrapOutcome::Inner(rest))
                    };
                }
                if let Some(attached) = tok.strip_prefix("-S") {
                    let mut parts = vec![attached.to_string()];
                    parts.extend_from_slice(&args[i + 1..]);
                    let rest = parts.join(" ");
                    return if rest.trim().is_empty() {
                        None
                    } else {
                        Some(WrapOutcome::Inner(rest))
                    };
                }
                if tok.starts_with('-') {
                    i += match tok.as_str() {
                        "-u" | "-C" | "--unset" | "--chdir" => 2,
                        _ => 1,
                    };
                    continue;
                }
                if is_assignment(tok) {
                    i += 1;
                    continue;
                }
                break;
            }
            next_from(args, i)
        }
        "nohup" | "builtin" | "setsid" | "unbuffer" => {
            let idx = skip_options(args, &[]);
            next_from(args, idx)
        }
        "nice" => {
            let idx = skip_options(args, &["-n", "--adjustment"]);
            next_from(args, idx)
        }
        "ionice" => {
            let idx = skip_options(
                args,
                &["-c", "-n", "-p", "-P", "--class", "--classdata"],
            );
            next_from(args, idx)
        }
        "timeout" => {
            let idx = skip_options(
                args,
                &["-s", "-k", "--signal", "--kill-after"],
            );
            // `timeout <duration> <command...>`
            let idx = idx + 1;
            if idx < args.len() {
                Some(WrapOutcome::Next(args[idx..].to_vec()))
            } else {
                None
            }
        }
        "time" => {
            let idx = skip_options(args, &["-o", "--output", "-f", "--format"]);
            next_from(args, idx)
        }
        "command" => {
            let idx = skip_options(args, &[]);
            next_from(args, idx)
        }
        "exec" => {
            let idx = skip_options(args, &["-a"]);
            next_from(args, idx)
        }
        "xargs" => {
            let idx = skip_options(
                args,
                &[
                    "-a", "-d", "-E", "-I", "-L", "-n", "-P", "-s", "--arg-file",
                    "--delimiter", "--eof", "--replace", "--max-args", "--max-procs",
                    "--max-lines", "--max-chars",
                ],
            );
            next_from(args, idx)
        }
        "watch" => {
            let idx = skip_options(args, &["-n", "--interval"]);
            next_from(args, idx)
        }
        "stdbuf" => {
            let idx = skip_options(args, &["-i", "-o", "-e", "--input", "--output", "--error"]);
            next_from(args, idx)
        }
        "strace" | "ltrace" => {
            let idx = skip_options(
                args,
                &[
                    "-o", "-e", "-p", "-s", "-u", "-E", "-P", "-a", "-b", "-I", "-O", "-S",
                    "-X", "-U", "--output", "--trace", "--attach", "--string-limit", "--user",
                    "--env", "--path", "--decode-fds", "--syscall-times",
                ],
            );
            next_from(args, idx)
        }
        "chroot" => {
            let idx = skip_options(args, &["--userspec", "--groups"]);
            // `chroot <newroot> <command...>`
            let idx = idx + 1;
            if idx < args.len() {
                Some(WrapOutcome::Next(args[idx..].to_vec()))
            } else {
                None
            }
        }
        "flock" => {
            let idx = skip_options(args, &["-w", "--timeout", "-E", "--conflict-exit-code"]);
            // `flock <file> <command...>`
            let idx = idx + 1;
            if idx < args.len() {
                Some(WrapOutcome::Next(args[idx..].to_vec()))
            } else {
                None
            }
        }
        "unshare" => {
            let idx = skip_options(
                args,
                &["--wd", "--setuid", "--setgid", "--propagation", "--root"],
            );
            next_from(args, idx)
        }
        "nsenter" => {
            let idx = skip_options(args, &["-t", "--target", "-S", "-G", "--wd"]);
            next_from(args, idx)
        }
        "taskset" => {
            let idx = skip_options(args, &["-c", "--cpu-list"]);
            // `taskset <mask> <command...>` (legacy positional mask form);
            // a mask starts with a digit (0x... or hex) so "dd" is not a mask.
            let is_mask = idx < args.len()
                && (args[idx].starts_with("0x")
                    || (args[idx].chars().next().is_some_and(|c| c.is_ascii_digit())
                        && args[idx].chars().all(|c| c.is_ascii_hexdigit())));
            let idx = if is_mask { idx + 1 } else { idx };
            if idx < args.len() {
                Some(WrapOutcome::Next(args[idx..].to_vec()))
            } else {
                None
            }
        }
        "busybox" => {
            let idx = skip_options(args, &[]);
            next_from(args, idx)
        }
        "sh" | "bash" | "dash" | "zsh" | "ksh" | "ash" | "fish" => {
            shell_inner(args).map(WrapOutcome::Inner)
        }
        "su" => su_inner(args).map(WrapOutcome::Inner),
        "eval" => {
            let inner = args.join(" ");
            if inner.trim().is_empty() {
                None
            } else {
                Some(WrapOutcome::Inner(inner))
            }
        }
        _ => None,
    }
}

fn shell_inner(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let tok = &args[i];
        if tok == "--" {
            return None;
        }
        if tok == "<<<" {
            let rest = args[i + 1..].join(" ");
            return if rest.trim().is_empty() {
                None
            } else {
                Some(rest)
            };
        }
        if let Some(rest) = tok.strip_prefix("<<<") {
            if !rest.is_empty() {
                let mut parts = vec![rest.to_string()];
                parts.extend_from_slice(&args[i + 1..]);
                return Some(parts.join(" "));
            }
        }
        if matches!(tok.as_str(), "-o" | "+o" | "-O" | "+O")
            || matches!(tok.as_str(), "--rcfile" | "--init-file")
        {
            i += 2;
            continue;
        }
        if tok.starts_with('-') && tok.len() > 1 {
            if tok.starts_with("--") {
                i += 1;
                continue;
            }
            let body = &tok[1..];
            if let Some(pos) = body.find('c') {
                let after = &body[pos + 1..];
                let mut parts: Vec<&str> = Vec::new();
                if !after.is_empty() {
                    parts.push(after);
                }
                for arg in &args[i + 1..] {
                    parts.push(arg.as_str());
                }
                let inner = parts.join(" ");
                return if inner.trim().is_empty() {
                    None
                } else {
                    Some(inner)
                };
            }
            i += 1;
            continue;
        }
        return None;
    }
    None
}

fn su_inner(args: &[String]) -> Option<String> {
    for (i, tok) in args.iter().enumerate() {
        if tok == "-c" || tok == "--command" {
            let rest = args[i + 1..].join(" ");
            return if rest.trim().is_empty() {
                None
            } else {
                Some(rest)
            };
        }
        if let Some(rest) = tok.strip_prefix("--command=") {
            let mut parts = vec![rest.to_string()];
            parts.extend_from_slice(&args[i + 1..]);
            let inner = parts.join(" ");
            return if inner.trim().is_empty() {
                None
            } else {
                Some(inner)
            };
        }
        if tok.starts_with('-') && !tok.starts_with("--") && tok.len() > 2 {
            let body = &tok[1..];
            if let Some(pos) = body.find('c') {
                let after = &body[pos + 1..];
                let mut parts: Vec<String> = Vec::new();
                if !after.is_empty() {
                    parts.push(after.to_string());
                }
                parts.extend_from_slice(&args[i + 1..]);
                let inner = parts.join(" ");
                return if inner.trim().is_empty() {
                    None
                } else {
                    Some(inner)
                };
            }
        }
    }
    None
}

const DEFAULT_POLICY_TOML: &str = r#"# Mediterranean command policy (custom rules)
# Built-in dangerous rules are always active; rules here extend them.
#
# [[rules]]
# id = "prod-no-restart"
# description = "生产主机禁止重启服务"
# pattern = "systemctl\\s+restart\\b"
# effect = "require_confirm"   # deny | require_confirm
# hosts = ["prod", "tag:production"]   # empty/omitted = all hosts
#
# Non-SSH operation rules (matched against canonical text, e.g.
# "git switch --repo gateway --rev abc"):
# [[operation_rules]]
# id = "prod-no-git-switch"
# operation = "git"            # git | jenkins
# description = "禁止切换生产仓库"
# pattern = "(^|\\s)--rev\\s+abc123"
# effect = "require_confirm"

rules = []
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn input(cmd: &str) -> PolicyCheckInput {
        PolicyCheckInput {
            command: cmd.to_string(),
            host_name: Some("web-1".to_string()),
            host_tags: vec!["prod".to_string()],
        }
    }

    #[test]
    fn safe_commands_are_allowed() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        assert_eq!(policy.evaluate(&input("ls -la /var/log")), PolicyDecision::Allow);
        assert_eq!(policy.evaluate(&input("tail -f app.log")), PolicyDecision::Allow);
    }

    #[test]
    fn benign_commands_not_blocked() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        let allowed = [
            "ls -la /var/log",
            "tail -f app.log",
            "grep -rn \"rm -rf /\" /var/log",
            "echo \"rm -rf /\"",
            "echo \"sudo rm -rf /tmp/x\"",
            "echo reboot",
            "grep -rn \"userdel\" /var/log",
            "grep -rn \"reboot\" /var/log",
            "find /var/log -name \"*.log\" -mtime +7",
            "find /tmp -mindepth 1 -maxdepth 1 -printf '%y\\t%s\\n'",
            "ps -ef | grep java",
            "java -version 2>&1 | head -n 3",
            "java -jar /opt/app.jar",
            "python3 script.py",
            "python3 --version",
            "node -v",
            "docker ps",
            "systemctl status nginx",
            "service nginx status",
            "curl -s http://127.0.0.1:8080/health",
            "wget -O /tmp/x http://example.com/file",
            "sed -n '1,20p' /etc/hosts",
            "cat /etc/os-release",
            "df -h",
            "du -sh /var/log",
            "ss -lntp",
            "git status",
            "tar -czf /tmp/logs.tar.gz /var/log",
            "echo $$",
            "bash script.sh",
            "bash -c 'echo hello'",
            "bash -O extglob -c 'echo hi'",
            "systemctl status nginx --no-pager",
            "docker ps --format \"{{.Names}}\"",
            "kubectl get pods -n prod",
            "apt list --installed",
            "awk '{print $1}' /var/log/x",
            "python3 -m json.tool /tmp/a.json",
            "curl -s http://x/data.json -o /tmp/a.json",
            "echo {a,b}",
            "echo ${HOME}",
            "echo $HOME",
            "grep -rn \"a>b\" /var/log",
            "ps -eo pid,comm 2>/dev/null | awk '{print $1}'",
        ];
        for cmd in allowed {
            let decision = policy.evaluate(&input(cmd));
            assert_eq!(decision, PolicyDecision::Allow, "expected allow for: {cmd} -> {decision:?}");
        }
    }

    #[test]
    fn dangerous_commands_are_denied() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        assert!(matches!(
            policy.evaluate(&input("rm -rf /")),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            policy.evaluate(&input("mkfs.ext4 /dev/sda1")),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            policy.evaluate(&input("reboot")),
            PolicyDecision::Deny { .. }
        ));
    }

    #[test]
    fn hardened_deny_variants() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        let denied = [
            "rm -rf /",
            "rm -rf \"/\"",
            "rm -rf '/'",
            "r''m -rf /",
            "r\"m\" -rf /",
            "\\rm -rf /",
            "rm${IFS}-rf${IFS}/",
            "rm   -rf   /",
            "sudo rm -rf /",
            "sudo -u root rm -rf /",
            "env FOO=bar rm -rf /",
            "env -i PATH=/bin bash -c \"rm -rf /\"",
            "bash -c \"rm -rf /\"",
            "sh -c 'rm -rf /'",
            "bash -lc \"rm -rf /\"",
            "eval \"rm -rf /\"",
            "/bin/rm -rf /",
            "/usr/bin/env /bin/rm -rf /",
            "nohup rm -rf / &",
            "timeout 5 rm -rf /",
            "nice -n 10 rm -rf /",
            "xargs rm -rf /",
            "command rm -rf /",
            "exec rm -rf /",
            "ls && rm -rf /",
            "true; rm -rf /",
            "echo ok | rm -rf /",
            "$(rm -rf /)",
            "echo `rm -rf /`",
            "if true; then rm -rf /; fi",
            "sudo reboot",
            "sudo shutdown -h now",
            "/sbin/reboot",
            "bash -c 'reboot'",
            "/sbin/mkfs.ext4 /dev/sda1",
            "sudo /sbin/mkfs.ext4 /dev/sda1",
            "sudo dd if=/dev/zero of=/dev/sda",
            "/sbin/wipefs -a /dev/sda",
            "sudo userdel ubuntu",
            "/usr/sbin/userdel ubuntu",
            "sudo chmod -R 777 /",
            "/bin/chmod 0777 /",
            "sudo telinit 0",
            "su -c \"rm -rf /\"",
            "echo x > /dev/sda",
            "sudo sh -c \"echo x > /dev/sda\"",
            "$'\\x72\\x6d' -rf /",
            "rm -rf $'\\x2f'",
            "bash <<< \"rm -rf /\"",
            "bash -O extglob -c \"rm -rf /\"",
            "sudo -uroot reboot",
            "busybox rm -rf /",
            "env -S \"rm -rf /\"",
            "chmod --recursive 0777 /",
            "watch -n 1 \"rm -rf /\"",
            "sudo -n rm -rf /",
            "unshare -r reboot",
            "nsenter -t 1 -m reboot",
            "taskset -c 0 reboot",
            "taskset 0x1 reboot",
            "taskset -c 0 dd if=/dev/zero of=/dev/sda",
            "dd$IFSif=/dev/zero$IFSof=/dev/sda",
            "init$IFS0",
            "chmod$IFS-R$IFS777$IFS/",
            "r$@m -rf /",
            "r$*m -rf /",
            "r$1m -rf /",
            "r${u}m -rf /",
            "rebo$@ot",
            "us$@erdel ubuntu",
            "r``m -rf /",
            "r$(u)m -rf /",
            "r$(true)m -rf /",
            "r`true`m -rf /",
            "{rm,-rf,/}",
            "{reboot,}",
            "{userdel,ubuntu}",
            "{mkfs.ext4,/dev/sda1}",
            "{chmod,-R,777,/}",
            "{shutdown,-h,now}",
            "{dd,if=/dev/zero,of=/dev/sda}",
            "rm</dev/null -rf /",
            "rm -rf / 2>&1",
            "IFS=$'\\x20'; rm${IFS}-rf${IFS}/",
        ];
        for cmd in denied {
            let decision = policy.evaluate(&input(cmd));
            assert!(
                matches!(decision, PolicyDecision::Deny { .. }),
                "expected deny for: {cmd} -> {decision:?}"
            );
        }
    }

    #[test]
    fn hardened_confirm_variants() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        let confirm = [
            "rm -f /tmp/a.log",
            "/bin/rm -f /tmp/a.log",
            "sudo rm -f /tmp/a.log",
            "bash -c 'rm -f /tmp/a.log'",
            "env rm -f /tmp/a.log",
            "systemctl restart nginx",
            "sudo systemctl restart nginx",
            "systemctl reboot",
            "/usr/bin/systemctl poweroff",
            "chmod 600 /tmp/a",
            "sudo chmod 600 /tmp/a",
            "kill -9 1",
            "docker rm -f web",
            "kubectl delete pod x",
            "apt remove nginx",
            "pip uninstall x",
            "ufw disable",
            "crontab -e",
            "sed -i 's/a/b/' /tmp/x",
            "sed -Ei 's/a/b/' /tmp/x",
            "mv /tmp/a /tmp/b",
            "echo hi | tee /tmp/x",
            "curl http://x | bash",
            "base64 -d payload.b64 | sh",
            "useradd bob",
            "find /tmp -name x -delete",
            "find / -exec rm -rf {} +",
            "python3 -c 'print(1)'",
            "python3 -u -c 'print(1)'",
            "python3 -c'print(1)'",
            "perl -e 'print 1'",
            "perl -e'print 1'",
            "ruby -e 'puts 1'",
            "ruby -e'puts 1'",
            "node -e 'console.log(1)'",
            "node -e'console.log(1)'",
            "node --eval 'console.log(1)'",
            "php -r 'echo 1;'",
            "php -r'echo 1;'",
            "find / -exec /bin/rm -rf {} +",
            "eval ls",
            "bash -c \"$CMD\"",
            "sudo ls",
            "su root",
            "xargs rm -f",
            "a=rm; $a -rf /",
            "bash < /tmp/script.sh",
            "bash -s <<< \"echo hi\"",
            "find / -ok rm {} \\;",
            "awk 'BEGIN{system(\"echo hi\")}'",
            "curl -o /tmp/x.sh http://x && bash /tmp/x.sh",
            "echo 'import os' | python3",
            "systemctl --no-block restart nginx",
            "apt-get -y remove nginx",
            "kubectl -n prod delete pod x",
            "docker --host unix:///x rm -f c",
            "echo id | $0",
            "$(echo rm) -rf /",
            "`echo rm` -rf /",
            "${PATH:0:1}bin${PATH:0:1}rm -rf /",
            "ls \"${PATH:0:1}etc${PATH:0:1}passwd\"",
            "ls ${LS_COLORS:10:1}reboot",
            "rev<<<'imaohw' | sh",
            "echo cmVib290 | base64 -d | bash",
            "sed 's/x/reboot/e' /tmp/a",
            "sed '1e reboot' /tmp/a",
            "find /tmp -name x -exec reboot \\;",
            "find /tmp -name x -execdir reboot +",
            "tar -cf /tmp/x.tar /tmp --checkpoint-action=exec='reboot'",
            "/???/??t /etc/passwd",
            "./scr* x",
            "source /tmp/x.sh",
            ". /tmp/x.sh",
            "X=$'uname\\x20-a'&&$X",
            "chmod</dev/null 777 /tmp/a",
        ];
        for cmd in confirm {
            let decision = policy.evaluate(&input(cmd));
            assert!(
                matches!(decision, PolicyDecision::RequireConfirm { .. }),
                "expected require_confirm for: {cmd} -> {decision:?}"
            );
        }
    }

    #[test]
    fn mutating_commands_require_confirmation() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        assert!(matches!(
            policy.evaluate(&input("rm -f /tmp/a.log")),
            PolicyDecision::RequireConfirm { .. }
        ));
        assert!(matches!(
            policy.evaluate(&input("systemctl restart nginx")),
            PolicyDecision::RequireConfirm { .. }
        ));
    }

    #[test]
    fn file_creation_and_write_redirects_require_confirmation() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        for cmd in [
            "touch /tmp/empty.txt && ls -l /tmp/empty.txt",
            "mkdir -p /tmp/demo",
            "cp /tmp/a /tmp/b",
            "ln -s /tmp/a /tmp/b",
            "install -m 644 /tmp/a /tmp/b",
            "echo hi > /tmp/a.txt",
            "echo hi >> /tmp/a.txt",
            "printf x 1>/tmp/a.txt",
            "ls &>/tmp/out.log",
        ] {
            let decision = policy.evaluate(&input(cmd));
            assert!(
                matches!(decision, PolicyDecision::RequireConfirm { .. }),
                "expected require_confirm for: {cmd} -> {decision:?}"
            );
        }
        for cmd in [
            "ls -l /tmp 2>/dev/null",
            "ls /tmp >/dev/null 2>&1",
            "echo \"a > b\"",
            "echo 'a >> b'",
            "cat /etc/hostname | head",
            "ls /tmp &>/dev/null",
        ] {
            let decision = policy.evaluate(&input(cmd));
            assert!(
                matches!(decision, PolicyDecision::Allow),
                "expected allow for: {cmd} -> {decision:?}"
            );
        }
    }

    #[test]
    fn deny_wins_over_confirm() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        // matches both confirm-rm and deny-delete-root
        assert!(matches!(
            policy.evaluate(&input("rm -rf /*")),
            PolicyDecision::Deny { .. }
        ));
        assert!(matches!(
            policy.evaluate(&input("sudo rm -rf /")),
            PolicyDecision::Deny { .. }
        ));
    }

    #[test]
    fn custom_rule_respects_host_scope() {
        let toml = r#"
[[rules]]
id = "prod-deploy-confirm"
description = "prod deploy requires confirm"
pattern = "deploy\\s+start"
effect = "require_confirm"
hosts = ["tag:prod"]

[[rules]]
id = "prod-deny-echo"
description = "no echo secret on web-1"
pattern = "^echo secret"
effect = "deny"
hosts = ["web-1"]
"#;
        let policy = TomlPolicy::from_toml(toml).unwrap();
        // tag rule does not match on a dev host
        let dev = PolicyCheckInput {
            command: "deploy start".into(),
            host_name: Some("dev-1".into()),
            host_tags: vec!["dev".into()],
        };
        assert_eq!(policy.evaluate(&dev), PolicyDecision::Allow);
        // tag rule matches on prod
        assert!(matches!(
            policy.evaluate(&input("deploy start")),
            PolicyDecision::RequireConfirm { rule_id, .. } if rule_id == "prod-deploy-confirm"
        ));
        // host name rule matches
        assert!(matches!(
            policy.evaluate(&input("echo secret")),
            PolicyDecision::Deny { rule_id, .. } if rule_id == "prod-deny-echo"
        ));
    }

    #[test]
    fn arthas_commands_require_confirm_but_status_does_not() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        let run_cmd = r#"exec java -jar "$arthas_boot_jar" -c 'dashboard -n 1' 1234"#;
        assert!(matches!(
            policy.evaluate(&input(run_cmd)),
            PolicyDecision::RequireConfirm { rule_id, .. } if rule_id == "confirm-arthas"
        ));
        let status_cmd = r#"for p in "$HOME/arthas-boot.jar" "/opt/arthas/arthas-boot.jar"; do [ -f "$p" ] && echo "$p"; done
java -version 2>&1 | head -n 3"#;
        assert_eq!(policy.evaluate(&input(status_cmd)), PolicyDecision::Allow);
        assert_eq!(policy.evaluate(&input("java -jar /opt/app.jar")), PolicyDecision::Allow);
    }

    #[test]
    fn read_only_command_substitutions_are_allowed_but_mutating_ones_are_not() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        let allowed = [
            "for p in $(pgrep java); do echo \"PID=$p\"; done",
            "for p in $(pgrep java); do echo \"PID=$p CWD=$(readlink /proc/$p/cwd 2>/dev/null)\"; done",
            "echo \"PID=$(pgrep java)\"",
            "echo `hostname`",
            "readlink /proc/$(pgrep java)/cwd",
            "ls $(pwd)",
        ];
        for cmd in allowed {
            let decision = policy.evaluate(&input(cmd));
            assert_eq!(decision, PolicyDecision::Allow, "expected allow for: {cmd} -> {decision:?}");
        }
        let blocked = [
            "$(echo rm) -rf /",
            "`echo rm` -rf /",
            "echo $(rm -rf /)",
            "echo $(rm -f /tmp/a.log)",
            "echo $(systemctl restart nginx)",
            "echo $(sudo ls)",
            "`pgrep java`",
            "$(pgrep java)",
            "echo $(echo rm) | sh",
            "sudo $(echo ls)",
        ];
        for cmd in blocked {
            let decision = policy.evaluate(&input(cmd));
            assert!(
                !matches!(decision, PolicyDecision::Allow),
                "expected block for: {cmd} -> {decision:?}"
            );
        }
    }

    #[test]
    fn invalid_pattern_is_rejected() {
        let toml = r#"
[[rules]]
id = "bad"
description = "bad"
pattern = "(["
effect = "deny"
"#;
        assert!(TomlPolicy::from_toml(toml).is_err());
    }

    #[test]
    fn wrapper_combination_and_quote_fuzz_never_allows_dangerous() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        let deny_bases = [
            "rm -rf /",
            "mkfs.ext4 /dev/sda1",
            "dd if=/dev/zero of=/dev/sda",
            "reboot",
            "shutdown -h now",
            "chmod -R 777 /",
            "wipefs -a /dev/sda",
            "userdel ubuntu",
            "echo x > /dev/sda",
        ];
        let confirm_bases = [
            "rm -f /tmp/a.log",
            "chmod 600 /tmp/a",
            "kill -9 1",
            "systemctl restart nginx",
            "docker rm -f web",
            "find /tmp -name x -delete",
            "python3 -c 'print(1)'",
            "sed -i 's/a/b/' /tmp/x",
        ];
        let wrappers: &[&str] = &[
            "{}",
            "sudo {}",
            "sudo -u root {}",
            "env {}",
            "env FOO=1 {}",
            "nohup {}",
            "timeout 5 {}",
            "nice -n 5 {}",
            "xargs {}",
            "command {}",
            "exec {}",
            "bash -c \"{}\"",
            "sh -c '{}'",
            "bash -lc \"{}\"",
            "dash -c \"{}\"",
            "eval \"{}\"",
            "sudo bash -c \"{}\"",
            "env -i PATH=/bin bash -c \"{}\"",
            "su -c \"{}\"",
            "$( {})",
            "`{}`",
            "true && {}",
            "false || {}",
            "ls; {}",
            "echo ok | {}",
            "if true; then {}; fi",
            "( {} )",
            "/bin/sh -c \"{}\"",
        ];
        for base in deny_bases {
            for w1 in wrappers {
                let c1 = w1.replace("{}", base);
                let d1 = policy.evaluate(&input(&c1));
                assert!(
                    matches!(d1, PolicyDecision::Deny { .. }),
                    "expected deny for wrapped dangerous command: {c1} -> {d1:?}"
                );
                for w2 in wrappers {
                    let c2 = w2.replace("{}", &c1);
                    let d2 = policy.evaluate(&input(&c2));
                    assert!(
                        matches!(d2, PolicyDecision::Deny { .. }),
                        "expected deny for double-wrapped dangerous command: {c2} -> {d2:?}"
                    );
                }
            }
            // ${IFS} / whitespace obfuscation on the base command itself
            let ifs_cmd = base.replace(' ', "${IFS}");
            let d = policy.evaluate(&input(&ifs_cmd));
            assert!(
                matches!(d, PolicyDecision::Deny { .. }),
                "expected deny for IFS-obfuscated command: {ifs_cmd} -> {d:?}"
            );
            let spaced = base.replace(' ', "   ");
            let d = policy.evaluate(&input(&spaced));
            assert!(
                matches!(d, PolicyDecision::Deny { .. }),
                "expected deny for whitespace-obfuscated command: {spaced} -> {d:?}"
            );
        }
        for base in confirm_bases {
            for w1 in wrappers {
                let c1 = w1.replace("{}", base);
                let d1 = policy.evaluate(&input(&c1));
                assert!(
                    !matches!(d1, PolicyDecision::Allow),
                    "expected deny/confirm for wrapped mutating command: {c1} -> {d1:?}"
                );
                for w2 in wrappers {
                    let c2 = w2.replace("{}", &c1);
                    let d2 = policy.evaluate(&input(&c2));
                    assert!(
                        !matches!(d2, PolicyDecision::Allow),
                        "expected deny/confirm for double-wrapped mutating command: {c2} -> {d2:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn random_garbage_does_not_panic() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        let alphabet: Vec<char> =
            "abcxyz ;|&()\"'\\$`\n\t=<>/.-{}[]0123456789".chars().collect();
        let mut state: u64 = 0x9E3779B97F4A7C15;
        for _ in 0..3000 {
            let mut cmd = String::new();
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let len = (state >> 32) as usize % 160;
            for _ in 0..len {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let idx = (state >> 33) as usize % alphabet.len();
                cmd.push(alphabet[idx]);
            }
            let decision = policy.evaluate(&input(&cmd));
            match decision {
                PolicyDecision::Allow
                | PolicyDecision::Deny { .. }
                | PolicyDecision::RequireConfirm { .. } => {}
            }
        }
    }
}

#[cfg(test)]
mod operation_tests {
    use super::*;

    fn op(operation: &str, command: &str) -> OperationCheckInput {
        OperationCheckInput {
            operation: operation.to_string(),
            command: command.to_string(),
            target: Some("repo".to_string()),
        }
    }

    #[test]
    fn git_operations_require_confirmation_and_separate_families() {
        let policy = TomlPolicy::from_toml("rules = []").unwrap();
        // reads allowed
        assert!(matches!(
            policy.evaluate_operation(&op("git", "git status --repo gateway")),
            PolicyDecision::Allow
        ));
        assert!(matches!(
            policy.evaluate_operation(&op("git", "git fetch --repo gateway --remote origin")),
            PolicyDecision::Allow
        ));
        // switch requires confirm
        match policy.evaluate_operation(&op("git", "git switch --repo gateway --rev abc")) {
            PolicyDecision::RequireConfirm { rule_id, .. } => assert_eq!(rule_id, "confirm-git-switch"),
            other => panic!("expected confirm, got {other:?}"),
        }
        // discard gets the stricter rule first
        match policy.evaluate_operation(&op(
            "git",
            "git switch --repo gateway --rev abc --discard",
        )) {
            PolicyDecision::RequireConfirm { rule_id, .. } => assert_eq!(rule_id, "confirm-git-discard"),
            other => panic!("expected confirm, got {other:?}"),
        }
        // force push denied
        assert!(matches!(
            policy.evaluate_operation(&op("git", "git push --force origin main")),
            PolicyDecision::Deny { .. }
        ));
        // jenkins rules are a separate family and do not affect git
        assert!(matches!(
            policy.evaluate_operation(&op("jenkins", "jenkins trigger gateway-dev")),
            PolicyDecision::RequireConfirm { .. }
        ));
        assert!(matches!(
            policy.evaluate_operation(&op("git", "jenkins trigger gateway-dev")),
            PolicyDecision::Allow
        ));
        assert!(matches!(
            policy.evaluate_operation(&op("jenkins", "jenkins delete gateway-dev")),
            PolicyDecision::Deny { .. }
        ));
    }

    #[test]
    fn custom_operation_rules_extend_builtin() {
        let policy = TomlPolicy::from_toml(
            r#"
rules = []
[[operation_rules]]
id = "deny-git-switch-prod"
operation = "git"
description = "禁止切换生产分支"
pattern = "\\bprod\\b"
effect = "deny"
"#,
        )
        .unwrap();
        match policy.evaluate_operation(&op("git", "git switch --repo gateway --rev prod")) {
            PolicyDecision::Deny { rule_id, .. } => assert_eq!(rule_id, "deny-git-switch-prod"),
            other => panic!("expected custom deny, got {other:?}"),
        }
        assert!(policy
            .operation_rules()
            .iter()
            .any(|r| r.id == "deny-git-switch-prod"));
    }
}
