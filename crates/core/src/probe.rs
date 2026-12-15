//! `probe`：受预算约束的只读传输与匿名客户端工厂。
//!
//! 不提供裸 URL 接口；只接收已准入的一次性请求描述。默认空许可下本模块不会
//! 被在线运行调用；测试与 selftest 使用本地 mock / 合成传输。

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tokio::sync::{mpsc, watch, Semaphore};

use tokio::time::Instant;

use crate::contracts::{Attempt, AttemptFamily, HttpExchange, RedirectHop, TransportLedgerEntry};
use crate::forensics::{detect_local_qos, ObservationPoint, ProbeProtocol};
use crate::targets::{Budget, HARD_LIMITS};

/// 盒装 future，便于以 `dyn Transport` 注入离线实现。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 一次传输请求（已绑定目标与运行）。
#[derive(Debug, Clone)]
pub struct FetchRequest {
    pub target_id: String,
    pub url: String,
    pub host: String,
    pub method: String,
    pub family: AttemptFamily,
    pub protocol: crate::forensics::ProbeProtocol,
    pub timeout_ms: u64,
    pub max_body_bytes: u64,
    pub max_redirects: u32,
}

impl FetchRequest {
    /// 去重键：传输+族+协议+方法+URL（不含请求体；本工具只发空体 GET）。
    pub fn dedupe_key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}",
            match self.family {
                AttemptFamily::V4 => "v4",
                AttemptFamily::V6 => "v6",
                AttemptFamily::Auto => "auto",
                AttemptFamily::Unknown => "unknown",
            },
            self.protocol.as_str(),
            self.method,
            self.url,
            self.max_redirects,
            self.timeout_ms,
            self.max_body_bytes
        )
    }
}

/// 传输错误类别（不含原始错误文本）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportErrorKind {
    Timeout,
    Resolve,
    Connect,
    Tls,
    /// wasm32 离线环境无原生 TCP/DNS 能力：非网络传输失败，绝不归类为 `TRANSPORT_OTHER` / `LOCAL_PATH_ERROR`。
    WasmOffline,
    Other,
}

impl TransportErrorKind {
    /// 对应 reason 码。
    pub fn reason(self) -> &'static str {
        match self {
            TransportErrorKind::Timeout => crate::contracts::reason::TRANSPORT_TIMEOUT,
            TransportErrorKind::Resolve => crate::contracts::reason::TRANSPORT_RESOLVE,
            TransportErrorKind::Connect => crate::contracts::reason::TRANSPORT_CONNECT,
            TransportErrorKind::Tls => crate::contracts::reason::TRANSPORT_TLS,
            TransportErrorKind::WasmOffline => crate::contracts::reason::SCOPE_WASM_OFFLINE,
            TransportErrorKind::Other => crate::contracts::reason::TRANSPORT_OTHER,
        }
    }
}

/// 脱敏传输错误。
#[derive(Debug, Clone)]
pub struct TransportError {
    pub kind: TransportErrorKind,
    pub stage: &'static str,
}

/// 一次逻辑探测的样本（可能含主请求与一次受控回落）。
#[derive(Debug, Clone)]
pub struct FetchOutcome {
    pub destination: crate::destination::Destination,
    pub status: Option<u16>,
    pub content_type: Option<String>,
    pub location: Option<String>,
    pub body: Vec<u8>,
    pub complete: bool,
    pub truncated: bool,
    pub attempts: Vec<Attempt>,
    pub request_count: u64,
    pub error: Option<TransportError>,
    /// 主尝试实际地址族（由传输层在拿到对端后填写）。
    pub observed_family: Option<crate::contracts::ObservedFamily>,
    /// beta2 B2：有序跳转链（仅在发生重定向时记录；含拦截原因，已脱敏）。
    pub redirect_hops: Vec<RedirectHop>,
}

impl FetchOutcome {
    /// 无 HTTP 的失败样本。
    pub fn failure(error: TransportError, attempts: Vec<Attempt>, request_count: u64) -> Self {
        FetchOutcome {
            destination: Default::default(),
            status: None,
            content_type: None,
            location: None,
            body: Vec::new(),
            complete: false,
            truncated: false,
            attempts,
            request_count,
            error: Some(error),
            observed_family: None,
            redirect_hops: Vec::new(),
        }
    }

    /// 是否收到 HTTP 首跳。
    pub fn http_received(&self) -> bool {
        self.status.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopCause {
    Cancelled,
    Timeout,
    Http(usize),
    Failed,
}

/// All workers publish their starts and the first stop through the same lock.
/// The watch channel wakes workers waiting on a slot, a permit, or a response.
struct DispatchGate {
    stopped: watch::Sender<Option<(StopCause, Instant)>>,
    cancel: watch::Receiver<bool>,
    deadline: Instant,
}

impl DispatchGate {
    fn enter(&self, cause: Option<StopCause>, on_start: impl FnOnce()) -> bool {
        let mut started = false;
        self.stopped.send_if_modified(|state| {
            if state.is_some() {
                return false;
            }
            let now = Instant::now();
            let cause = if *self.cancel.borrow() {
                Some(StopCause::Cancelled)
            } else if now >= self.deadline {
                Some(StopCause::Timeout)
            } else {
                cause
            };
            if let Some(reason) = cause {
                *state = Some((reason, now));
                true
            } else {
                on_start();
                started = true;
                false
            }
        });
        started
    }

    fn stop(&self, cause: StopCause) {
        self.enter(Some(cause), || {});
    }
}

// Close before a panicking worker releases its permits. JoinError is still
// collected below, without copying the panic payload into the event stream.
struct WorkerGuard<'a>(&'a DispatchGate);
impl Drop for WorkerGuard<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.stop(StopCause::Failed);
        }
    }
}

/// Lives outside the fetch future so dropping it cannot erase partial progress.
/// No URL, address, body or credentials are retained.
pub struct TransportProgress {
    start: Instant,
    entry: Mutex<TransportLedgerEntry>,
    batch: Option<(Arc<DispatchGate>, usize)>,
    dispatched: OnceLock<Instant>,
}

impl TransportProgress {
    fn new(owner: String, start: Instant) -> Self {
        Self {
            start,
            batch: None,
            dispatched: OnceLock::new(),
            entry: Mutex::new(TransportLedgerEntry {
                owner,
                dns_lookups: 0,
                exchanges: Vec::new(),
            }),
        }
    }

    pub fn resolving(&self) {
        self.entry.lock().unwrap().dns_lookups += 1;
    }

    pub fn submitted(&self, family: AttemptFamily, hop: u32) {
        self.entry.lock().unwrap().exchanges.push(HttpExchange {
            family,
            hop,
            submitted_ms: self.start.elapsed().as_millis() as u64,
            headers_ms: None,
            status: None,
        });
    }

    /// Recheck at each real submission, including redirects and address-family
    /// fallback. A worker may have been resolving when a peer stopped the run.
    #[cfg(not(target_arch = "wasm32"))]
    fn submit_if_open(&self, family: AttemptFamily, hop: u32) -> bool {
        let record = || self.submitted(family, hop);
        if let Some((gate, _)) = &self.batch {
            gate.enter(None, record)
        } else {
            record();
            true
        }
    }

    pub fn headers(&self, status: u16) {
        let headers_ms = self.start.elapsed().as_millis() as u64;
        if matches!(status, 403 | 429) {
            if let Some((gate, index)) = &self.batch {
                gate.stop(StopCause::Http(*index));
            }
        }
        if let Some(exchange) = self.entry.lock().unwrap().exchanges.last_mut() {
            exchange.headers_ms = Some(headers_ms);
            exchange.status = Some(status);
        }
    }

    fn timing(&self, end: Instant) -> TransferTiming {
        let dispatched = self.dispatched.get().copied().unwrap_or(end);
        TransferTiming {
            queue_ms: dispatched.saturating_duration_since(self.start).as_millis() as u64,
            transfer_ms: end.saturating_duration_since(dispatched).as_millis() as u64,
        }
    }

    /// A later cancellation/deadline can interrupt the triggering body. Recover
    /// only observed headers, never a synthetic body or unobserved HTTP status.
    fn interrupted_http_stop(&self) -> Option<FetchOutcome> {
        let entry = self.entry.lock().unwrap();
        let status = entry
            .exchanges
            .last()?
            .status
            .filter(|s| matches!(s, 403 | 429))?;
        let attempts = entry
            .exchanges
            .iter()
            .filter_map(|hop| {
                Some(Attempt {
                    family: hop.family,
                    phase: "HTTP_RESPONSE".into(),
                    connect_ms: None,
                    first_byte_ms: Some(hop.headers_ms?.saturating_sub(hop.submitted_ms)),
                    http_status: Some(hop.status?),
                    fallback: entry.exchanges[0].family != hop.family,
                    request_sent: true,
                })
            })
            .collect();
        Some(FetchOutcome {
            destination: Default::default(),
            status: Some(status),
            content_type: None,
            location: None,
            body: Vec::new(),
            complete: false,
            truncated: true,
            attempts,
            request_count: entry.submissions(),
            error: None,
            observed_family: None,
            redirect_hops: Vec::new(),
        })
    }
}

/// 传输端口：在线实现与离线实现分离。
pub trait Transport: Send + Sync {
    /// 仅无网络能力的测试替身可显式启用合成准入；真实传输保持默认拒绝。
    fn allows_synthetic_admission(&self) -> bool {
        false
    }
    /// The transport supplies a known binding. Never infer proxy protocols from hostnames.
    fn binding(&self, _target_id: &str) -> (ProbeProtocol, Option<String>) {
        (ProbeProtocol::TcpHttp, None)
    }
    /// 执行一次逻辑探测；实现方必须自行保证不跟跳、上限读取与空 Cookie。
    fn fetch<'a>(&'a self, request: FetchRequest) -> BoxFuture<'a, FetchOutcome>;

    /// Legacy transports expose final counts only. Never infer a submission from a start.
    fn fetch_tracked<'a>(
        &'a self,
        request: FetchRequest,
        _progress: &'a TransportProgress,
    ) -> BoxFuture<'a, FetchOutcome> {
        self.fetch(request)
    }
}

/// 匿名 HTTP 传输（reqwest + rustls；无 cookie store）。
#[cfg(not(target_arch = "wasm32"))]
pub struct HttpTransport {
    address_book: crate::destination::AddressBook,
    expected_peer_country: Option<String>,
    proxy_binding: Option<(ProbeProtocol, Option<String>)>,
    proxy: Option<String>,
    /// 逐 host 路径（`Some(proxy)` = 经该代理；`None` = 直连）。由自动探测/PAC 写入。
    routes: HashMap<String, Option<String>>,
    /// beta2 B3：按精确目标 URL 的路径（优先于 `routes`，覆盖 PAC 同主机不同路径）。
    url_routes: HashMap<String, Option<String>>,
    local_address: Option<std::net::IpAddr>,
    user_agent: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl HttpTransport {
    /// 新建匿名传输；`proxy` 只接受用户显式给定的无凭据 URI。
    pub fn new(
        proxy: Option<String>,
        local_address: Option<std::net::IpAddr>,
    ) -> Result<Self, String> {
        if let Some(uri) = &proxy {
            let rest = uri
                .strip_prefix("socks5h://")
                .or_else(|| uri.strip_prefix("socks5://"))
                .or_else(|| uri.strip_prefix("http://"))
                .or_else(|| uri.strip_prefix("https://"))
                .ok_or_else(|| "代理 URI 只接受 http/https/socks5/socks5h".to_string())?;
            if rest.contains('@') {
                return Err("不接受带凭据的代理 URI".to_string());
            }
            if rest.is_empty()
                || rest.contains(['/', '?', '#', '\\'])
                || uri.chars().any(char::is_whitespace)
                || reqwest::Url::parse(uri)
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_owned))
                    .is_none()
            {
                return Err("代理 URI 不接受路径或查询".to_string());
            }
        }
        Ok(HttpTransport {
            address_book: Default::default(),
            expected_peer_country: None,
            proxy_binding: None,
            proxy,
            routes: HashMap::new(),
            url_routes: HashMap::new(),
            local_address,
            user_agent: "Parallaxe-Research/0 (signed-out; public page only)".to_string(),
        })
    }

    /// 注入逐 host 路径（自动探测/PAC 的结果）；不存在的 host 使用默认 `proxy`。
    pub fn with_routes(mut self, routes: HashMap<String, Option<String>>) -> Self {
        self.routes = routes;
        self
    }

    /// beta2 B3：注入按精确 URL 的分流结果（优先于 `routes`）。
    pub fn with_url_routes(mut self, url_routes: HashMap<String, Option<String>>) -> Self {
        self.url_routes = url_routes;
        self
    }

    /// 当前请求实际使用的代理：精确 URL 路由优先，其次逐 host 结论，其次默认代理。
    fn proxy_for(&self, url: &str, host: &str) -> Option<&str> {
        if let Some(route) = self.url_routes.get(url) {
            return route.as_deref();
        }
        match self.routes.get(&host.to_ascii_lowercase()) {
            Some(route) => route.as_deref(),
            None => self.proxy.as_deref(),
        }
    }

    /// Attach an independently confirmed upstream protocol to an existing explicit proxy.
    /// This does not open a session or change the proxy. Direct HTTP always stays TCP.
    pub fn with_confirmed_proxy_binding(
        mut self,
        protocol: ProbeProtocol,
        provider: Option<String>,
    ) -> Result<Self, String> {
        if self.proxy.is_none() {
            return Err("缺少显式代理，不能声明上游协议".into());
        }
        self.proxy_binding = Some((protocol, provider));
        Ok(self)
    }

    pub fn with_address_context(
        mut self,
        book: crate::destination::AddressBook,
        expected: Option<String>,
    ) -> Self {
        self.address_book = book;
        self.expected_peer_country = expected;
        self
    }

    fn build_client(
        &self,
        request: &FetchRequest,
        peers: &[std::net::SocketAddr],
    ) -> Result<reqwest::Client, String> {
        // 编译特性不含 SOCKS；允许离线描述，但不可将其当 HTTP 代理或静默直连。
        let route = self.proxy_for(&request.url, &request.host);
        if route.is_some_and(|uri| uri.starts_with("socks5")) {
            return Err("本构建不支持 SOCKS 传输".into());
        }
        // 统一使用诚实研究型 UA；不伪造浏览器身份，符合项目"不伪造 UA/指纹"红线。
        let mut builder = reqwest::Client::builder()
            .user_agent(self.user_agent.clone())
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .http2_adaptive_window(true)
            .pool_max_idle_per_host(0);
        if let Some(proxy) = route {
            let proxy = reqwest::Proxy::all(proxy).map_err(|_| "代理 URI 无法解析".to_string())?;
            builder = builder.proxy(proxy);
        }
        if let Some(address) = self.local_address {
            builder = builder.local_address(address);
        }
        if !peers.is_empty() {
            builder = builder.resolve_to_addrs(&request.host, peers);
        }
        builder
            .build()
            .map_err(|_| "匿名客户端构建失败".to_string())
    }

    async fn attempt(
        &self,
        request: &FetchRequest,
        family: AttemptFamily,
        fallback: bool,
        deadline: Instant,
        progress: &TransportProgress,
    ) -> FetchOutcome {
        let started = Instant::now();
        let fail = |kind, stage: &'static str| {
            FetchOutcome::failure(
                TransportError { kind, stage },
                vec![Attempt {
                    family,
                    phase: stage.to_string(),
                    connect_ms: None,
                    first_byte_ms: None,
                    http_status: None,
                    fallback,
                    request_sent: false,
                }],
                0,
            )
        };
        let Ok(url) = reqwest::Url::parse(&request.url) else {
            return fail(TransportErrorKind::Other, "POLICY");
        };
        let route = self.proxy_for(&request.url, &request.host);
        // HTTP 仅供字面回环地址的本机测试；发行目录始终是 HTTPS。
        let local_test = route.is_none()
            && url.scheme() == "http"
            && request
                .host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if request.method != "GET"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.host_str() != Some(&request.host)
            || (!local_test && (url.scheme() != "https" || is_private_destination(&request.host)))
        {
            return fail(TransportErrorKind::Other, "POLICY");
        }
        let mut peers = Vec::new();
        if route.is_none() {
            let Some(port) = url.port_or_known_default() else {
                return fail(TransportErrorKind::Other, "POLICY");
            };
            progress.resolving();
            match tokio::time::timeout_at(
                deadline,
                tokio::net::lookup_host((request.host.as_str(), port)),
            )
            .await
            {
                Ok(Ok(resolved)) => {
                    for peer in resolved {
                        if !local_test && is_private_ip(peer.ip()) {
                            return fail(TransportErrorKind::Other, "POLICY");
                        }
                        if match family {
                            AttemptFamily::V4 => peer.is_ipv4(),
                            AttemptFamily::V6 => peer.is_ipv6(),
                            _ => true,
                        } {
                            peers.push(peer);
                        }
                    }
                }
                Ok(Err(_)) => return fail(TransportErrorKind::Resolve, "RESOLVE"),
                Err(_) => return fail(TransportErrorKind::Timeout, "RESOLVE"),
            }
            if peers.is_empty() {
                return fail(TransportErrorKind::Resolve, "RESOLVE");
            }
            // 自动族优先 IPv4，避免“IPv6 假死”把首包拖到超时（历史 Gmail 11s 卡顿）。
            if family == AttemptFamily::Auto {
                peers.sort_by_key(|peer| peer.is_ipv6());
            }
        }
        let observed = |peer| {
            crate::destination::Destination::observe(
                peers.iter().map(|p| p.ip()).collect(),
                peer,
                route.is_some(),
                &self.address_book,
                self.expected_peer_country.as_deref(),
            )
        };
        let client = match self.build_client(request, &peers) {
            Ok(client) => client,
            Err(_) => {
                return FetchOutcome::failure(
                    TransportError {
                        kind: TransportErrorKind::Other,
                        stage: "CLIENT",
                    },
                    vec![Attempt {
                        family,
                        phase: "CLIENT".to_string(),
                        connect_ms: None,
                        first_byte_ms: None,
                        http_status: None,
                        fallback,
                        request_sent: false,
                    }],
                    0,
                )
            }
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return fail(TransportErrorKind::Timeout, "HTTP");
        }
        // 受控同域跳转：只有目标注册行显式声明 max_redirects > 0 才跟随。
        // 首跳的 Location 与对端保留用于判定，body/status 取最后一跳；全程无 Cookie、不登录。
        let mut current_url = url.to_string();
        let mut current_host = request.host.to_ascii_lowercase();
        let mut first_location: Option<String> = None;
        let mut first_peer: Option<std::net::IpAddr> = None;
        let mut attempts: Vec<Attempt> = Vec::new();
        let mut redirect_hops: Vec<RedirectHop> = Vec::new();
        let mut request_count = 0u64;
        let mut final_status = 0u16;
        let mut final_content_type: Option<String> = None;
        let mut final_body = Vec::new();
        let mut final_truncated = false;
        let mut first_byte_ms: Option<u64> = None;
        let max_hops = request.max_redirects.min(HARD_LIMITS.max_redirects);
        // beta2 B1：跳转主机校验用的原主机与目标 ID（async 块内借 request 会冲突）。
        let redirect_origin_id = request.target_id.clone();
        let redirect_origin_host = request.host.clone();
        let hop_result: Result<(), TransportError> = async {
            for hop in 0..=max_hops {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(TransportError {
                        kind: TransportErrorKind::Timeout,
                        stage: "HTTP",
                    });
                }
                if !progress.submit_if_open(family, hop) {
                    return Err(TransportError {
                        kind: TransportErrorKind::Other,
                        stage: "STOPPED",
                    });
                }
                let mut response = client
                    .get(&current_url)
                    .timeout(remaining)
                    .header(reqwest::header::COOKIE, "")
                    .send()
                    .await
                    .map_err(|error| TransportError {
                        kind: if error.is_timeout() {
                            TransportErrorKind::Timeout
                        } else if error.is_connect() {
                            TransportErrorKind::Connect
                        } else {
                            TransportErrorKind::Other
                        },
                        stage: "HTTP",
                    })?;
                if hop == 0 {
                    first_peer = response.remote_addr().map(|a| a.ip());
                    first_byte_ms = Some(started.elapsed().as_millis() as u64);
                }
                request_count += 1;
                let status = response.status().as_u16();
                progress.headers(status);
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .map(|value| value.to_string());
                if hop == 0 {
                    first_location = location.clone();
                }
                final_content_type = response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .map(|value| value.to_string());
                let mut body = Vec::new();
                let mut truncated = false;
                let limit = request.max_body_bytes.min(HARD_LIMITS.max_body_bytes) as usize;
                loop {
                    match response.chunk().await {
                        Ok(Some(chunk)) => {
                            if chunk.len() > limit.saturating_sub(body.len()) {
                                let room = limit.saturating_sub(body.len());
                                body.extend_from_slice(&chunk[..room]);
                                truncated = true;
                                break;
                            }
                            body.extend_from_slice(&chunk);
                        }
                        Ok(None) => break,
                        Err(_) => {
                            truncated = true;
                            break;
                        }
                    }
                }
                attempts.push(Attempt {
                    family,
                    phase: "HTTP_RESPONSE".to_string(),
                    connect_ms: None,
                    first_byte_ms,
                    http_status: Some(status),
                    fallback,
                    request_sent: true,
                });
                let is_redirect = (300..400).contains(&status);
                final_status = status;
                final_body = body;
                final_truncated = truncated;
                if is_redirect {
                    // beta2 B1 + B2：逐跳校验目的主机、协议与直连解析地址，并记录脱敏跳转链。
                    let mut loc_host: Option<String> = None;
                    let mut loc_path: Option<String> = None;
                    let mut next_target: Option<(String, String)> = None;
                    let mut blocked_reason: Option<String> = None;
                    if let Some(loc) = location.as_deref() {
                        match reqwest::Url::parse(loc).or_else(|_| {
                            reqwest::Url::parse(&current_url).and_then(|base| base.join(loc))
                        }) {
                            Ok(joined) => {
                                loc_host = joined.host_str().map(|h| h.to_ascii_lowercase());
                                loc_path = Some(joined.path().to_string());
                                if joined.scheme() != "https" {
                                    blocked_reason = Some("REDIRECT_NON_HTTPS".to_string());
                                } else if !joined.username().is_empty()
                                    || joined.password().is_some()
                                {
                                    blocked_reason = Some("REDIRECT_CREDENTIALS".to_string());
                                } else if let Some(next_host) = loc_host.clone() {
                                    if is_private_destination(&next_host) {
                                        blocked_reason = Some("REDIRECT_PRIVATE_HOST".to_string());
                                    } else if !redirect_host_allowed(
                                        &redirect_origin_id,
                                        &redirect_origin_host,
                                        &next_host,
                                    ) {
                                        blocked_reason = Some("REDIRECT_OUT_OF_SCOPE".to_string());
                                    } else if hop >= max_hops {
                                        blocked_reason = Some("REDIRECT_LIMIT_REACHED".to_string());
                                    } else {
                                        // 直连且跨主机跳转时，复核新主机的 DNS 解析不落入内网/保留地址。
                                        let mut dns_ok = true;
                                        if route.is_none() && next_host != current_host {
                                            if let Some(port) = joined.port_or_known_default() {
                                                progress.resolving();
                                                match tokio::time::timeout_at(
                                                    deadline,
                                                    tokio::net::lookup_host((
                                                        next_host.as_str(),
                                                        port,
                                                    )),
                                                )
                                                .await
                                                {
                                                    Ok(Ok(addrs)) => {
                                                        if addrs
                                                            .into_iter()
                                                            .any(|addr| is_private_ip(addr.ip()))
                                                        {
                                                            dns_ok = false;
                                                            blocked_reason = Some(
                                                                "REDIRECT_PRIVATE_HOST".to_string(),
                                                            );
                                                        }
                                                    }
                                                    _ => {
                                                        dns_ok = false;
                                                        blocked_reason = Some(
                                                            "REDIRECT_RESOLVE_FAILED".to_string(),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        if dns_ok {
                                            next_target = Some((joined.to_string(), next_host));
                                        }
                                    }
                                } else {
                                    blocked_reason = Some("REDIRECT_INVALID_LOCATION".to_string());
                                }
                            }
                            Err(_) => {
                                blocked_reason = Some("REDIRECT_INVALID_LOCATION".to_string());
                            }
                        }
                    } else {
                        blocked_reason = Some("REDIRECT_MISSING_LOCATION".to_string());
                    }
                    redirect_hops.push(RedirectHop {
                        hop,
                        status,
                        host: current_host.clone(),
                        location_host: loc_host,
                        location_path: loc_path,
                        blocked_reason,
                    });
                    if let Some((next_url, next_host)) = next_target {
                        current_url = next_url;
                        current_host = next_host;
                        continue;
                    }
                    return Ok(());
                } else if hop > 0 {
                    redirect_hops.push(RedirectHop {
                        hop,
                        status,
                        host: current_host.clone(),
                        location_host: None,
                        location_path: None,
                        blocked_reason: None,
                    });
                }
                return Ok(());
            }
            Ok(())
        }
        .await;
        if let Err(error) = hop_result {
            let mut outcome = FetchOutcome::failure(error, attempts, request_count);
            outcome.destination = observed(first_peer);
            outcome.redirect_hops = redirect_hops;
            return outcome;
        }
        let complete = !final_truncated;
        FetchOutcome {
            destination: observed(first_peer),
            status: Some(final_status),
            content_type: final_content_type,
            location: first_location,
            body: final_body,
            complete,
            truncated: final_truncated,
            attempts,
            request_count,
            error: None,
            observed_family: first_peer.filter(|_| route.is_none()).map(|address| {
                if address.is_ipv6() {
                    crate::contracts::ObservedFamily::V6
                } else {
                    crate::contracts::ObservedFamily::V4
                }
            }),
            redirect_hops,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Transport for HttpTransport {
    fn binding(&self, _target_id: &str) -> (ProbeProtocol, Option<String>) {
        self.proxy_binding
            .clone()
            .unwrap_or((ProbeProtocol::TcpHttp, None))
    }

    fn fetch<'a>(&'a self, request: FetchRequest) -> BoxFuture<'a, FetchOutcome> {
        Box::pin(async move {
            let progress = TransportProgress::new(request.target_id.clone(), Instant::now());
            self.fetch_tracked(request, &progress).await
        })
    }

    fn fetch_tracked<'a>(
        &'a self,
        request: FetchRequest,
        progress: &'a TransportProgress,
    ) -> BoxFuture<'a, FetchOutcome> {
        Box::pin(async move {
            // 跳转目标按声明的跳数追加预算：每跳额外一个单请求超时，避免首跳
            // 慢（如直连 302 卡 10s）吃光预算导致后续跳无法进行。上限受 HARD_LIMITS 约束。
            let base_timeout = request.timeout_ms.min(HARD_LIMITS.max_request_timeout_ms);
            let redirect_budget = u64::from(request.max_redirects)
                .saturating_mul(base_timeout)
                .min(
                    HARD_LIMITS
                        .max_request_timeout_ms
                        .saturating_sub(base_timeout),
                );
            let deadline = Instant::now()
                + Duration::from_millis(base_timeout.saturating_add(redirect_budget));
            // IPv6/自动族：最多等 8s 就切 IPv4，避免“IPv6 假死”吃满整个单请求预算。
            let primary_deadline = if self.proxy_for(&request.url, &request.host).is_none()
                && request.family != AttemptFamily::V4
            {
                deadline
                    .min(Instant::now() + Duration::from_millis(HARD_LIMITS.v6_fallback_after_ms))
            } else {
                deadline
            };
            let primary = self
                .attempt(&request, request.family, false, primary_deadline, progress)
                .await;
            // 无法证明代理后端地址族；TLS/策略拒绝等也不作为改族重试理由。
            let failed = primary.error.as_ref().is_some_and(|error| {
                matches!(
                    error.kind,
                    TransportErrorKind::Resolve
                        | TransportErrorKind::Connect
                        | TransportErrorKind::Timeout
                ) || error.stage == "TCP"
            });
            let can_retry = self.proxy_for(&request.url, &request.host).is_none()
                && matches!(request.family, AttemptFamily::V6 | AttemptFamily::Auto)
                && failed
                && deadline.saturating_duration_since(Instant::now()) > Duration::from_millis(50);
            if can_retry {
                let mut fallback = self
                    .attempt(&request, AttemptFamily::V4, true, deadline, progress)
                    .await;
                let mut attempts = primary.attempts;
                attempts.append(&mut fallback.attempts);
                fallback.attempts = attempts;
                fallback.request_count += primary.request_count;
                fallback
            } else {
                primary
            }
        })
    }
}

/// wasm 端传输降级：浏览器 fetch 需要 GUI 侧的异步桥接；本 crate 只返回
/// 明确的离线解释失败，绝不改判定语义（避免把“未实现”伪装成网络错误）。
#[cfg(target_arch = "wasm32")]
pub struct WasmTransport;

#[cfg(target_arch = "wasm32")]
impl Transport for WasmTransport {
    fn fetch<'a>(&'a self, request: FetchRequest) -> BoxFuture<'a, FetchOutcome> {
        Box::pin(async move {
            FetchOutcome::failure(
                TransportError {
                    kind: TransportErrorKind::WasmOffline,
                    stage: "WASM_OFFLINE",
                },
                vec![Attempt {
                    family: request.family,
                    phase: "WASM_OFFLINE".to_string(),
                    connect_ms: None,
                    first_byte_ms: None,
                    http_status: None,
                    fallback: false,
                    request_sent: false,
                }],
                0,
            )
        })
    }
}

/// One handle per batch. A caller may observe the pause and explicitly resume before the run deadline.
#[derive(Debug, Clone)]
pub struct QosControl(Arc<QosState>);
#[derive(Debug)]
struct QosState {
    samples: std::sync::Mutex<Vec<ObservationPoint>>,
    paused: watch::Sender<bool>,
}
impl Default for QosControl {
    fn default() -> Self {
        Self(Arc::new(QosState {
            samples: Default::default(),
            paused: watch::channel(false).0,
        }))
    }
}
impl QosControl {
    pub fn subscribe(&self) -> watch::Receiver<bool> {
        self.0.paused.subscribe()
    }
    pub fn resume(&self) -> bool {
        let mut samples = self.0.samples.lock().unwrap();
        if !*self.0.paused.borrow() {
            return false;
        }
        samples.clear();
        self.0.paused.send_replace(false);
        true
    }
    /// Record a measured control on the same local network and run. Never supply a guessed protocol.
    pub fn observe(&self, point: ObservationPoint) -> Vec<String> {
        let mut samples = self.0.samples.lock().unwrap();
        if *self.0.paused.borrow() {
            return vec![];
        }
        if samples.len() == 64 {
            samples.remove(0);
        }
        samples.push(point);
        let finding = detect_local_qos(&samples);
        if finding.suspect_local_qos {
            self.0.paused.send_replace(true);
        }
        finding.markers
    }
}
#[derive(Clone, Copy, Default)]
pub(crate) struct TransferTiming {
    pub queue_ms: u64,
    pub transfer_ms: u64,
}

/// beta2 C1：批执行实时进度事件（只在任务真正获得并发槽开始执行与完成时发出）。
pub(crate) enum BatchEvent {
    Started {
        targets: Vec<String>,
    },
    Finished {
        targets: Vec<(String, bool)>,
        outcome: Box<FetchOutcome>,
        markers: Vec<String>,
        observed_at: time::OffsetDateTime,
        timing: TransferTiming,
    },
}

pub(crate) struct BatchOutcome {
    pub items: Vec<(String, FetchOutcome, Vec<String>)>,
    pub stop: Option<(StopCause, Instant)>,
    pub worker_failed: bool,
    pub interrupted: HashMap<String, TransferTiming>,
    pub transport_ledger: Vec<TransportLedgerEntry>,
}

/// 并发执行一组已准入请求；全局 ≤6、单主机 ≤2（受 profile 进一步收紧）。
pub async fn run_batch(
    transport: Arc<dyn Transport>,
    requests: Vec<FetchRequest>,
    budget: Budget,
    cancel: watch::Receiver<bool>,
) -> Vec<(String, FetchOutcome)> {
    let requests = requests
        .into_iter()
        .map(|request| {
            let (_, airport) = transport.binding(&request.target_id);
            (request, airport)
        })
        .collect();
    run_batch_checked(
        transport,
        requests,
        budget,
        cancel,
        QosControl::default(),
        None,
    )
    .await
    .items
    .into_iter()
    .map(|(id, out, _)| (id, out))
    .collect()
}

pub(crate) async fn run_batch_checked(
    transport: Arc<dyn Transport>,
    requests: Vec<(FetchRequest, Option<String>)>,
    budget: Budget,
    cancel: watch::Receiver<bool>,
    qos: QosControl,
    progress_tx: Option<mpsc::UnboundedSender<BatchEvent>>,
) -> BatchOutcome {
    let global_limit = budget.max_concurrency.min(HARD_LIMITS.max_concurrency);
    let per_host = budget.per_host.min(HARD_LIMITS.per_host).min(global_limit);
    // beta2 B5：TCP 并发上限（`budget.tcp_concurrency`）实际约束执行端，与预览口径一致。
    let tcp_limit = budget
        .tcp_concurrency
        .min(HARD_LIMITS.max_tcp_concurrency)
        .min(global_limit);
    if per_host == 0 || tcp_limit == 0 {
        return BatchOutcome {
            items: Vec::new(),
            stop: Some((StopCause::Failed, Instant::now())),
            worker_failed: true,
            interrupted: HashMap::new(),
            transport_ledger: Vec::new(),
        };
    }
    // run_timeout_ms = 0 表示"不限时"：只受单请求 request_timeout_ms 与 QoS 节奏约束。
    // 其它值仍受 HARD_LIMITS 上限守护，避免失控。
    let run_budget = if budget.run_timeout_ms == 0 {
        Duration::from_secs(24 * 60 * 60) // 实际不超时上限（24h），仅防止 Duration 溢出
    } else {
        Duration::from_millis(budget.run_timeout_ms.min(HARD_LIMITS.max_run_timeout_ms))
    };
    let start = Instant::now();
    let deadline = start + run_budget;
    let global = Arc::new(Semaphore::new(global_limit as usize));
    let tcp_slot = Arc::new(Semaphore::new(tcp_limit as usize));
    let udp_slot = Arc::new(Semaphore::new(
        budget
            .udp_quic_concurrency
            .clamp(1, HARD_LIMITS.max_udp_quic_concurrency) as usize,
    ));
    let gate = Arc::new(DispatchGate {
        stopped: watch::channel(None).0,
        cancel: cancel.clone(),
        deadline,
    });
    let mut hosts = HashMap::new();
    let mut order = Vec::new();
    let mut seen = HashMap::new();
    let mut owner_requests = Vec::new();
    let mut airports = Vec::new();
    let mut group_members: HashMap<usize, Vec<(String, bool)>> = HashMap::new();
    for (request, airport) in requests {
        let key = (request.dedupe_key(), airport.clone());
        let next = seen.len();
        let index = *seen.entry(key).or_insert(next);
        let owner = index == next;
        order.push((request.target_id.clone(), index, owner));
        group_members
            .entry(index)
            .or_default()
            .push((request.target_id.clone(), owner));
        if owner {
            owner_requests.push(request);
            airports.push(airport);
        }
    }

    let mut tasks = tokio::task::JoinSet::new();
    // Schedule only distinct physical requests. Followers never consume a slot.
    let slots = crate::schedule::plan_slots(&owner_requests, &budget);
    let mut progress_records = Vec::new();
    for ((request, airport), slot) in owner_requests.into_iter().zip(airports).zip(slots) {
        let index = slot.index;
        let offset_ms = slot.offset_ms;
        let host = Arc::clone(
            hosts
                .entry(request.host.to_ascii_lowercase())
                .or_insert_with(|| Arc::new(Semaphore::new(per_host as usize))),
        );
        let global = Arc::clone(&global);
        let tcp_slot = Arc::clone(&tcp_slot);
        let udp_slot = Arc::clone(&udp_slot);
        let transport = Arc::clone(&transport);
        let mut cancel = cancel.clone();
        let gate = Arc::clone(&gate);
        let mut stopped = gate.stopped.subscribe();
        let qos = qos.clone();
        let progress_tx = progress_tx.clone();
        let members = group_members.get(&index).cloned().unwrap_or_default();
        let mut progress = TransportProgress::new(request.target_id.clone(), start);
        progress.batch = Some((Arc::clone(&gate), index));
        let progress = Arc::new(progress);
        progress_records.push(Arc::clone(&progress));
        tasks.spawn(async move {
            // 发送时刻由统一调度器分配；任务本身不 sleep 决定间隔。
            let slot = start + Duration::from_millis(offset_ms);
            tokio::select! {
                biased;
                Ok(_) = cancel.wait_for(|flag| *flag) => {
                    gate.stop(StopCause::Cancelled);
                    (index, None)
                },
                _ = tokio::time::sleep_until(deadline) => {
                    gate.stop(StopCause::Timeout);
                    (index, None)
                },
                // The trigger may finish its bounded body, even after all peers stop.
                _ = stopped.wait_for(|s| s.is_some_and(|(cause, _)| cause != StopCause::Http(index))) => (index, None),
                outcome = async {
                    tokio::time::sleep_until(slot).await;
                    let protocol = request.protocol;
                    let udp = protocol == ProbeProtocol::UdpQuic;
                    let _proto = if udp {
                        udp_slot.acquire().await.ok()?
                    } else {
                        tcp_slot.acquire().await.ok()?
                    };
                    let mut pause = qos.subscribe();
                    loop {
                        if udp { pause.wait_for(|paused| !paused).await.ok()?; }
                        let _host = host.acquire().await.ok()?;
                        let _global = global.acquire().await.ok()?;
                        if udp && *pause.borrow() { continue; }
                        let _guard = WorkerGuard(&gate);
                        if !gate.enter(None, || {
                            progress.dispatched.get_or_init(Instant::now);
                            if let Some(tx) = &progress_tx {
                                let _ = tx.send(BatchEvent::Started {
                                    targets: members.iter().map(|(id, _)| id.clone()).collect(),
                                });
                            }
                        }) {
                            return None;
                        }
                        let outcome = transport.fetch_tracked(request, &progress).await;
                        if gate.stopped.borrow().is_some_and(|(cause, _)| cause != StopCause::Http(index)) {
                            return None;
                        }
                        let timing = progress.timing(Instant::now());
                        let observed_at = time::OffsetDateTime::now_utc();
                        // Untracked transports expose status only on completion.
                        if matches!(outcome.status, Some(403 | 429)) {
                            gate.stop(StopCause::Http(index));
                        }
                        let markers = qos.observe(ObservationPoint {
                            protocol,
                            node_label: String::new(),
                            airport: airport.unwrap_or_default(),
                            success: outcome.http_received(),
                            timed_out: outcome.error.as_ref().is_some_and(|e| e.kind == TransportErrorKind::Timeout),
                            first_byte_ms: outcome.attempts.first().and_then(|a| a.first_byte_ms),
                        });
                        if let Some(tx) = &progress_tx {
                            let _ = tx.send(BatchEvent::Finished {
                                targets: members,
                                outcome: Box::new(outcome.clone()),
                                markers: markers.clone(),
                                timing,
                                observed_at,
                            });
                        }
                        break Some((outcome, markers));
                    }
                } => (index, outcome),
            }
        });
    }
    let mut completed = HashMap::new();
    let mut worker_failed = false;
    while let Some(item) = tasks.join_next().await {
        match item {
            Ok((index, Some(outcome))) => {
                completed.insert(index, outcome);
            }
            Ok((_, None)) => {}
            Err(_) => {
                worker_failed = true;
                gate.stop(StopCause::Failed);
            }
        }
    }
    let stop = *gate.stopped.borrow();
    if let Some((StopCause::Http(index), _)) = stop {
        if let std::collections::hash_map::Entry::Vacant(slot) = completed.entry(index) {
            let progress = &progress_records[index];
            if let Some(outcome) = progress.interrupted_http_stop() {
                if let Some(tx) = &progress_tx {
                    let _ = tx.send(BatchEvent::Finished {
                        targets: group_members.remove(&index).unwrap_or_default(),
                        outcome: Box::new(outcome.clone()),
                        markers: Vec::new(),
                        observed_at: time::OffsetDateTime::now_utc(),
                        timing: progress.timing(Instant::now()),
                    });
                }
                slot.insert((outcome, Vec::new()));
            }
        }
    }
    let mut interrupted = HashMap::new();
    if let Some((_, at)) = stop {
        for (id, index, _) in &order {
            if !completed.contains_key(index) {
                interrupted.insert(id.clone(), progress_records[*index].timing(at));
            }
        }
    }
    let transport_ledger = progress_records
        .into_iter()
        .filter_map(|progress| {
            let entry = progress.entry.lock().unwrap();
            (entry.dns_lookups > 0 || !entry.exchanges.is_empty()).then(|| entry.clone())
        })
        .collect();
    // 逆序分发：消费者保留同一样本，只由所有者记账；唯一请求直接移动大正文。
    let mut results = Vec::new();
    for (target, index, owner) in order.into_iter().rev() {
        let outcome = if owner {
            completed.remove(&index)
        } else {
            completed.get(&index).cloned().map(|mut outcome| {
                outcome.0.request_count = 0;
                outcome
            })
        };
        if let Some((outcome, markers)) = outcome {
            results.push((target, outcome, markers));
        }
    }
    results.reverse();
    BatchOutcome {
        items: results,
        stop,
        worker_failed,
        interrupted,
        transport_ledger,
    }
}

/// 判断 URL 是否为本机/私有目的地（准入层拒绝，不做 SSRF）。
pub fn is_private_destination(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower
            .trim_matches(['[', ']'])
            .parse()
            .is_ok_and(is_private_ip)
}

/// beta2 B1：跳转目的主机是否仍在允许范围。
///
/// - 本机/私有地址一律拒绝（SSRF 边界）；
/// - 内置 Google 目标：允许 google.com / youtube.com 及官方登录/静态资源域族；
/// - 自定义/对照目标：只允许原主机本身或其子域（不得借跳转扩大到第三方）。
pub fn redirect_host_allowed(target_id: &str, original_host: &str, next_host: &str) -> bool {
    if is_private_destination(next_host) {
        return false;
    }
    let next = next_host.trim_end_matches('.').to_ascii_lowercase();
    let orig = original_host.trim_end_matches('.').to_ascii_lowercase();
    if next == orig || next.ends_with(&format!(".{orig}")) {
        return true;
    }
    if target_id.starts_with("google.") {
        return [
            "google.com",
            "googleusercontent.com",
            "gstatic.com",
            "googleapis.com",
            "youtube.com",
            "youtu.be",
        ]
        .iter()
        .any(|suffix| next == *suffix || next.ends_with(&format!(".{suffix}")));
    }
    false
}

fn is_private_ip(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || octets[0] == 0
                || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
                || v4.is_broadcast()
                || v4.is_multicast()
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|ip| is_private_ip(ip.into()))
        }
    }
}
