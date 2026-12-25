//! Embedded topic guides (`mediterranean guide [topic]`).
//!
//! Guides are compiled into the binary so they always match the CLI version.

pub struct GuideTopic {
    pub name: &'static str,
    pub summary: &'static str,
}

const TOPICS: &[GuideTopic] = &[
    GuideTopic {
        name: "overview",
        summary: "能力发现、JSON 信封、退出码与安全模型",
    },
    GuideTopic {
        name: "exec",
        summary: "远程命令执行：预演、超时、输出截断、策略与审批流程",
    },
    GuideTopic {
        name: "hosts",
        summary: "主机管理、凭据安全输入、known_hosts 主机密钥信任",
    },
    GuideTopic {
        name: "modules",
        summary: "内置巡检模块（system-overview/log-view/files/arthas/runtime-snapshot）",
    },
    GuideTopic {
        name: "cloud",
        summary: "阿里云/华为云/腾讯云账号、实例同步与成本查询",
    },
    GuideTopic {
        name: "registry",
        summary: "Nacos 注册配置中心数据源、同步、服务/实例/配置查询",
    },
    GuideTopic {
        name: "alerts",
        summary: "通知渠道、告警规则、测试与历史",
    },
    GuideTopic {
        name: "approvals",
        summary: "非交互调用的高风险人工审批流程（approval_id / --approval）",
    },
    GuideTopic {
        name: "agent",
        summary: "AI 接入：agent install/setup/check/print/bootstrap 与其生成物",
    },
    GuideTopic {
        name: "jenkins",
        summary: "Jenkins 服务器、任务同步、最近构建与最后成功发布 commit",
    },
    GuideTopic {
        name: "git",
        summary: "本地仓库登记、状态/fetch/log、切换到发布 commit 与审批规则",
    },
];

const CONTENTS: &[(&str, &str)] = &[
    ("overview", include_str!("../templates/guide/overview.md")),
    ("exec", include_str!("../templates/guide/exec.md")),
    ("hosts", include_str!("../templates/guide/hosts.md")),
    ("modules", include_str!("../templates/guide/modules.md")),
    ("cloud", include_str!("../templates/guide/cloud.md")),
    ("registry", include_str!("../templates/guide/registry.md")),
    ("alerts", include_str!("../templates/guide/alerts.md")),
    ("approvals", include_str!("../templates/guide/approvals.md")),
    ("agent", include_str!("../templates/guide/agent.md")),
    ("jenkins", include_str!("../templates/guide/jenkins.md")),
    ("git", include_str!("../templates/guide/git.md")),
];

pub fn topics() -> &'static [GuideTopic] {
    TOPICS
}

pub fn content(topic: &str) -> Option<&'static str> {
    CONTENTS
        .iter()
        .find(|(name, _)| *name == topic)
        .map(|(_, body)| *body)
}

pub fn topic_names() -> Vec<&'static str> {
    TOPICS.iter().map(|topic| topic.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_has_content() {
        for topic in topics() {
            assert!(
                content(topic.name).is_some(),
                "missing guide content for {}",
                topic.name
            );
        }
        assert!(content("nope").is_none());
    }
}
