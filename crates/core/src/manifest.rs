//! RunManifest（beta2）：把「选集 → 准入 → 预算 → 网络准备 → 执行 → 报告」绑定到同一份快照。
//!
//! 设计约束（对应审阅 A1/A2/A3/A4/C2/C3）：
//! - 预检是**纯本地**的：不消费一次性许可、不发任何网络请求；
//! - 网络准备只能接触已获准目标的主机，不能从全选集收集；
//! - 预算确认与准入使用同一份获准计数口径；
//! - 清单带 run_id，取消与终态都按 run_id 隔离。
//!
//! 本模块只描述结构与纯函数判定，不含 I/O。

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::targets::{ConfigError, Registry, Selection};
use crate::CheckOptions;

/// 一次运行的本地准入快照（预检阶段产生，执行阶段复用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunManifest {
    pub schema: &'static str,
    /// 本轮 ID；取消、事件与终态都按它隔离。
    pub run_id: Option<String>,
    /// 选集来源与稳定 ID（目录顺序）。
    pub profile: Option<String>,
    pub selected_ids: Vec<String>,
    pub implicit_default: bool,
    /// 获准执行的目标 ID（目录顺序）。
    pub admitted_ids: Vec<String>,
    /// 未获准目标及原因码。
    pub skipped: Vec<(String, String)>,
    /// 网络准备只允许接触这些主机（从获准目标解析，去重排序）。
    pub prepared_hosts: Vec<String>,
    /// 网络准备精确目标清单 `(host, url)`（从获准目标解析，供 PAC 按精确 URL 求值）。
    #[serde(default)]
    pub prepared_urls: Vec<(String, String)>,
    /// 与获准目标顺序一致的规则摘要，用于确认时重新核对。
    #[serde(default)]
    pub rule_digests: Vec<String>,
    /// 获准数是否超过安全预算、是否需要显式确认。
    pub admission_count: usize,
    #[serde(default)]
    pub budget: crate::targets::Budget,
    pub budget_confirmed: bool,
    /// 一次性许可快照摘要（不消费）。
    pub session_grant_id: Option<String>,
}

impl RunManifest {
    pub const SCHEMA: &'static str = "parallaxe.run-manifest/v1";
}

/// 预检结果：清单本身 + 是否需要预算确认。
#[derive(Debug, Clone)]
pub struct Preflight {
    pub manifest: RunManifest,
    pub requires_confirmation: bool,
}

/// 纯本地预检：展开选集、判定准入、计算获准主机与预算，不发任何网络请求。
///
/// `now` 由调用方传入（通常是当前时间），便于测试确定性。
/// 一次性许可只读取快照，不消费——真正的运行在 `run_check_streaming` 内再 take。
pub fn preflight(
    registry: &Registry,
    options: &CheckOptions,
    now: time::OffsetDateTime,
) -> Result<Preflight, ConfigError> {
    let grant = registry.active_session_grant_for_run(options.run_id.as_deref(), now);
    evaluate(registry, options, now, grant.as_ref(), None)
}

/// Preflight and execution use the same policy. Only the execution caller consumes a grant.
pub(crate) fn evaluate(
    registry: &Registry,
    options: &CheckOptions,
    now: time::OffsetDateTime,
    grant_snapshot: Option<&crate::targets::SessionGrant>,
    synthetic: Option<&std::collections::HashSet<String>>,
) -> Result<Preflight, ConfigError> {
    let selection: Selection = registry.select(
        options.profile.as_deref(),
        &options.groups,
        &options.targets,
        options.full,
    )?;

    let budget = crate::runtime::effective_budget(selection.budget, options)?;
    Registry::build_expectation(options.expect.as_deref())?;
    let (path, _) = crate::runtime::path_for(options)?;
    let interface_unsupported = path.bind_status == crate::contracts::BindStatus::Unsupported;
    let grant_id = grant_snapshot.map(|g| g.grant_id.clone());
    let is_full_profile = options.full || options.profile.as_deref() == Some("full");
    let admission_time = crate::state::format_time(now);

    let mut admitted_ids = Vec::new();
    let mut skipped = Vec::new();
    if interface_unsupported {
        for id in &selection.ids {
            skipped.push((
                id.clone(),
                crate::contracts::reason::UNSUPPORTED_CAPABILITY.to_string(),
            ));
        }
    } else {
        for id in &selection.ids {
            let target = registry
                .get(id)
                .ok_or_else(|| ConfigError::field("selection", format!("未知目标 {id}")))?;
            let base = registry.admission(target, selection.implicit_default, &admission_time);
            let admitted = if base.admitted || synthetic.is_some_and(|ids| ids.contains(id)) {
                crate::targets::Admission {
                    admitted: true,
                    ..base
                }
            } else if let Some(grant) = grant_snapshot {
                let sess = registry.check_session_grant_admission(
                    grant,
                    target,
                    selection.implicit_default,
                    is_full_profile,
                );
                if sess.admitted {
                    sess
                } else {
                    base
                }
            } else {
                base
            };
            if admitted.admitted {
                if options.offline_only {
                    skipped.push((
                        id.clone(),
                        crate::contracts::reason::AGENT_OFFLINE_ONLY.to_string(),
                    ));
                } else {
                    admitted_ids.push(id.clone());
                }
            } else {
                skipped.push((
                    id.clone(),
                    admitted.reason.unwrap_or("NO_ADMISSION").to_string(),
                ));
            }
        }
    }

    // 主机只从获准目标收集，去重排序保证稳定输出；同时保留精确 (host, url) 清单供 PAC 求值。
    let mut rule_digests = Vec::with_capacity(admitted_ids.len());
    let mut hosts: BTreeSet<String> = BTreeSet::new();
    let mut prepared_urls: Vec<(String, String)> = Vec::new();
    let mut seen_urls: BTreeSet<String> = BTreeSet::new();
    for id in &admitted_ids {
        if let Some(target) = registry.get(id) {
            rule_digests.push(crate::targets::compute_rules_digest(
                &registry.rules_for(target),
            ));
            let host = target.host().to_ascii_lowercase();
            hosts.insert(host.clone());
            if seen_urls.insert(target.raw.url.clone()) {
                prepared_urls.push((host, target.raw.url.clone()));
            }
        }
    }
    let prepared_hosts: Vec<String> = hosts.into_iter().collect();

    let admission_count = admitted_ids.len();
    let requires_confirmation =
        admission_count > crate::runtime::SAFE_NEW_CONNECTION_BUDGET && !options.confirm_budget;

    Ok(Preflight {
        manifest: RunManifest {
            schema: RunManifest::SCHEMA,
            run_id: options.run_id.clone(),
            profile: selection.profile,
            selected_ids: selection.ids,
            implicit_default: selection.implicit_default,
            admitted_ids,
            skipped,
            prepared_hosts,
            prepared_urls,
            rule_digests,
            admission_count,
            budget,
            budget_confirmed: options.confirm_budget,
            session_grant_id: grant_id,
        },
        requires_confirmation,
    })
}

/// 供 prepare_network 使用：只准备获准主机（避免全选集探测）。
pub fn admitted_hosts(manifest: &RunManifest) -> Vec<String> {
    manifest.prepared_hosts.clone()
}
