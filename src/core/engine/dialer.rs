use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;
use url::Url;

use crate::core::crypto::utils::sha256_hex_lower;
use crate::core::network::connectivity::{ConnectivityClient, ConnectivityStatus};
use crate::core::network::http::{DialerHttpClient, HttpError};
use crate::core::network::ip_renew::{
    current_ipv4_for_index, find_adapter_for_renew, release_and_renew_dhcp,
    run_elevated_renew_helper,
};
use crate::core::network::net_info::{normalize_mac, query_active_snapshot, AdapterSnapshot};
use crate::core::network::portal::PortalClient;
use crate::core::network::sms::SmsClient;
use crate::core::protocol::constants;
use crate::core::protocol::ip_renew::{
    classify_ip_renew, cooldown_remaining_secs, IP_RENEW_COOLDOWN_SECS,
};
use crate::core::protocol::link_health::{
    external_online_message, is_link_unreachable_error, link_unreachable_message,
    PORTAL_LOGGED_RETRY_SECS,
};
use crate::core::protocol::session::SessionManager;
use crate::core::protocol::state::DialerState;
use crate::core::protocol::xml::{
    build_heartbeat_payload, build_login_payload, build_term_payload, build_ticket_payload,
    extract_tag, summarize_login_failure,
};
use crate::data::storage::{
    clear_active_session, clear_history, load_session, save_session, PersistedSession,
    MAX_HISTORY, MAX_SESSION_AGE_MS,
};
use crate::platform::system_events::{NotifyKind, SystemEvent, SystemEventMonitor};

use super::config::DialerConfig;
use super::log_store::LogStore;
use super::status::{
    DiagnosticProbeResult, DialerPhase, DialerSnapshot, HeartbeatRecord, SessionMetadata,
};

enum EngineCommand {
    Start(DialerConfig),
    Stop,
    UpdateConfig(DialerConfig),
    ReauthNow,
    SendKeepNow,
    ForceTermNow,
    ProbeNow,
    ChangeIpNow,
    ClearHistory,
    NetworkChanged,
    SystemResume,
    SystemSuspend,
    Shutdown,
}

#[derive(Default)]
struct WakeSignal {
    flag: Mutex<bool>,
    cv: Condvar,
}

impl WakeSignal {
    fn wake(&self) {
        if let Ok(mut f) = self.flag.lock() {
            *f = true;
            self.cv.notify_all();
        }
    }

    fn wait_timeout(&self, dur: Duration) {
        if let Ok(mut f) = self.flag.lock() {
            if *f {
                *f = false;
                return;
            }
            let (mut f2, _) = self.cv.wait_timeout(f, dur).unwrap_or_else(|e| e.into_inner());
            *f2 = false;
        }
    }
}

pub struct DialerEngine {
    cmd_tx: mpsc::Sender<EngineCommand>,
    snapshot: Arc<RwLock<DialerSnapshot>>,
    #[allow(dead_code)]
    pub log_store: LogStore,
    wake: Arc<WakeSignal>,
    sms_tx: Arc<Mutex<Option<mpsc::Sender<String>>>>,
    shutdown_flag: Arc<AtomicBool>,
    #[allow(dead_code)] // kept alive for the lifetime of the engine
    sys_monitor: Arc<SystemEventMonitor>,
    done_rx: Mutex<Option<mpsc::Receiver<()>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl DialerEngine {
    pub fn new(log_store: LogStore, initial_config: DialerConfig) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let snapshot = Arc::new(RwLock::new(DialerSnapshot::default()));
        let wake = Arc::new(WakeSignal::default());
        let sms_tx = Arc::new(Mutex::new(None));
        let shutdown_flag = Arc::new(AtomicBool::new(false));

        let worker_snapshot = snapshot.clone();
        let worker_log = log_store.clone();
        let worker_wake = wake.clone();
        let worker_sms = sms_tx.clone();
        let worker_shutdown = shutdown_flag.clone();

        let event_tx = cmd_tx.clone();
        let event_wake = wake.clone();
        let sys_monitor = Arc::new(SystemEventMonitor::start(move |ev| {
            let cmd = match ev {
                SystemEvent::NetworkChanged => EngineCommand::NetworkChanged,
                SystemEvent::SystemResume => EngineCommand::SystemResume,
                SystemEvent::SystemSuspend => EngineCommand::SystemSuspend,
            };
            let _ = event_tx.send(cmd);
            event_wake.wake();
        }));
        let worker_monitor = sys_monitor.clone();

        let handle = thread::Builder::new()
            .name("esurfing-engine".into())
            .spawn(move || {
                let mut runner = EngineRunner::new(
                    initial_config,
                    cmd_rx,
                    worker_snapshot,
                    worker_log,
                    worker_wake,
                    worker_sms,
                    worker_shutdown,
                    worker_monitor,
                );
                runner.run();
                let _ = done_tx.send(());
            })
            .expect("spawn dialer engine thread");

        Self {
            cmd_tx,
            snapshot,
            log_store,
            wake,
            sms_tx,
            shutdown_flag,
            sys_monitor,
            done_rx: Mutex::new(Some(done_rx)),
            worker: Mutex::new(Some(handle)),
        }
    }

    pub fn snapshot(&self) -> DialerSnapshot {
        self.snapshot.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn start(&self, config: DialerConfig) {
        let _ = self.cmd_tx.send(EngineCommand::Start(config));
        self.wake.wake();
    }

    pub fn stop(&self) {
        self.submit_sms_code(String::new());
        let _ = self.cmd_tx.send(EngineCommand::Stop);
        self.wake.wake();
    }

    pub fn update_config(&self, config: DialerConfig) {
        let _ = self.cmd_tx.send(EngineCommand::UpdateConfig(config));
        self.wake.wake();
    }

    pub fn trigger_reauth_now(&self) {
        let _ = self.cmd_tx.send(EngineCommand::ReauthNow);
        self.wake.wake();
    }

    pub fn send_keep_now(&self) {
        let _ = self.cmd_tx.send(EngineCommand::SendKeepNow);
        self.wake.wake();
    }

    pub fn force_term_now(&self) {
        let _ = self.cmd_tx.send(EngineCommand::ForceTermNow);
        self.wake.wake();
    }

    pub fn probe_now(&self) {
        let _ = self.cmd_tx.send(EngineCommand::ProbeNow);
        self.wake.wake();
    }

    pub fn change_ip_now(&self) {
        let _ = self.cmd_tx.send(EngineCommand::ChangeIpNow);
        self.wake.wake();
    }

    pub fn clear_heartbeat_history(&self) {
        let _ = self.cmd_tx.send(EngineCommand::ClearHistory);
        self.wake.wake();
    }

    pub fn submit_sms_code(&self, code: String) {
        if let Ok(mut guard) = self.sms_tx.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(code.trim().to_string());
            }
        }
        if let Ok(mut snap) = self.snapshot.write() {
            snap.pending_sms_verification = false;
        }
        self.wake.wake();
    }

    pub fn shutdown_and_join(&self) {
        self.shutdown_with_timeout(Duration::from_secs(4));
    }

    pub fn shutdown_with_timeout(&self, max_wait: Duration) {
        let first = !self.shutdown_flag.swap(true, Ordering::SeqCst);
        if first {
            self.submit_sms_code(String::new());
            let _ = self.cmd_tx.send(EngineCommand::Shutdown);
            self.wake.wake();
        }
        let rx = self.done_rx.lock().ok().and_then(|mut g| g.take());
        if let Some(rx) = rx {
            if rx.recv_timeout(max_wait).is_ok() {
                if let Ok(mut guard) = self.worker.lock() {
                    if let Some(handle) = guard.take() {
                        let _ = handle.join();
                    }
                }
            }
        }
    }
}

impl Drop for DialerEngine {
    fn drop(&mut self) {
        self.shutdown_and_join();
    }
}

struct EngineRunner {
    config: DialerConfig,
    running: bool,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    snapshot: Arc<RwLock<DialerSnapshot>>,
    log_store: LogStore,
    wake: Arc<WakeSignal>,
    sms_tx: Arc<Mutex<Option<mpsc::Sender<String>>>>,
    shutdown_flag: Arc<AtomicBool>,
    sys_monitor: Arc<SystemEventMonitor>,
    had_reauth_event: bool,

    state: Arc<RwLock<DialerState>>,
    session: SessionManager,

    keep_url: String,
    term_url: String,
    keep_retry_sec: u32,
    last_keep_at_ms: i64,
    connected_since_ms: i64,
    keep_success_count: u32,
    retry_count: u32,
    next_keep_trigger: String,

    portal_logged: bool,
    /// Wall-clock ms of the last standalone-portal success (or last direct
    /// internet proof). 0 when `portal_logged` is off.
    portal_logged_at_ms: i64,
    standalone_portal_probed: bool,
    external_online_adapter: Option<String>,
    last_external_recheck_ms: i64,
    last_kick_probe_at_ms: i64,
    /// Consecutive link-unreachable probe cycles (drives exponential backoff).
    link_unreachable_count: u32,

    bound_adapter: Option<String>,
    bound_ipv4: Option<String>,
    bound_http: Option<DialerHttpClient>,

    last_adapter: AdapterSnapshot,
    last_adapter_poll: Instant,
    last_loop_wall_ms: i64,
    heartbeat_history: Vec<HeartbeatRecord>,
}

impl EngineRunner {
    #[allow(clippy::too_many_arguments)]
    fn new(
        config: DialerConfig,
        cmd_rx: mpsc::Receiver<EngineCommand>,
        snapshot: Arc<RwLock<DialerSnapshot>>,
        log_store: LogStore,
        wake: Arc<WakeSignal>,
        sms_tx: Arc<Mutex<Option<mpsc::Sender<String>>>>,
        shutdown_flag: Arc<AtomicBool>,
        sys_monitor: Arc<SystemEventMonitor>,
    ) -> Self {
        let mut runner = Self {
            config,
            running: false,
            cmd_rx,
            snapshot,
            log_store,
            wake,
            sms_tx,
            shutdown_flag,
            sys_monitor,
            had_reauth_event: false,
            state: Arc::new(RwLock::new(DialerState::default())),
            session: SessionManager::new(),
            keep_url: String::new(),
            term_url: String::new(),
            keep_retry_sec: 0,
            last_keep_at_ms: 0,
            connected_since_ms: 0,
            keep_success_count: 0,
            retry_count: 0,
            next_keep_trigger: "自动".to_string(),
            portal_logged: false,
            portal_logged_at_ms: 0,
            standalone_portal_probed: false,
            external_online_adapter: None,
            last_external_recheck_ms: 0,
            last_kick_probe_at_ms: 0,
            link_unreachable_count: 0,
            bound_adapter: None,
            bound_ipv4: None,
            bound_http: None,
            last_adapter: AdapterSnapshot::default(),
            last_adapter_poll: Instant::now() - Duration::from_secs(10),
            last_loop_wall_ms: Utc::now().timestamp_millis(),
            heartbeat_history: Vec::new(),
        };
        runner.preload_history();
        runner.poll_adapter(true);
        runner
    }

    fn run(&mut self) {
        loop {
            if self.drain_commands() {
                break;
            }
            if self.shutdown_flag.load(Ordering::SeqCst) {
                break;
            }

            // Detect Windows sleep/hibernate resume via wall-clock jump.
            let now_wall_ms = Utc::now().timestamp_millis();
            let wall_delta = (now_wall_ms - self.last_loop_wall_ms).abs();
            self.last_loop_wall_ms = now_wall_ms;
            if wall_delta > 20_000 {
                self.log_store.info(format!(
                    "检测到系统休眠唤醒（间隔 {}s），刷新网卡状态并重置连接池",
                    wall_delta / 1000
                ));
                self.handle_system_resume();
            } else if self.last_adapter_poll.elapsed() >= Duration::from_secs(2) {
                self.poll_adapter(false);
            }

            if !self.running {
                self.wake.wait_timeout(Duration::from_millis(1500));
                continue;
            }

            let sleep_dur = self.step_running();
            self.wake.wait_timeout(sleep_dur);
        }
        self.stop_internal(true);
    }

    fn drain_commands(&mut self) -> bool {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                EngineCommand::Start(cfg) => self.start_internal(cfg),
                EngineCommand::Stop => self.stop_internal(false),
                EngineCommand::UpdateConfig(cfg) => {
                    let adapter_changed = cfg.preferred_adapter != self.config.preferred_adapter;
                    self.config = cfg;
                    self.sync_preferred_mac(
                        self.last_adapter.mac.as_deref(),
                        Some(&self.config.portal_mac),
                    );
                    let label = self.account_label();
                    self.update_snap(|s| s.active_account_label = label);
                    if adapter_changed {
                        self.poll_adapter(true);
                    }
                    self.log_store.info(format!(
                        "已更新运行配置，账号={}",
                        self.account_label()
                    ));
                }
                EngineCommand::ReauthNow => {
                    self.external_online_adapter = None;
                    self.standalone_portal_probed = false;
                    self.clear_portal_latch();
                    self.link_unreachable_count = 0;
                    self.state.write().unwrap().logged = false;
                    self.retry_count = 0;
                    self.log_store.info("手动触发重新探测与认证");
                }
                EngineCommand::SendKeepNow => self.send_keep_manual(),
                EngineCommand::ForceTermNow => self.force_term_manual(),
                EngineCommand::ProbeNow => self.run_diagnostic_probe(),
                EngineCommand::ChangeIpNow => self.change_ip_manual(),
                EngineCommand::ClearHistory => {
                    self.heartbeat_history.clear();
                    clear_history();
                    self.update_snap(|s| s.heartbeat_history.clear());
                }
                EngineCommand::NetworkChanged => {
                    self.log_store.debug("收到系统网卡变更通知，立即刷新状态");
                    self.poll_adapter(true);
                }
                EngineCommand::SystemResume => {
                    self.log_store
                        .info("收到系统电源唤醒广播，刷新网卡状态并重置连接池");
                    self.last_loop_wall_ms = Utc::now().timestamp_millis();
                    self.handle_system_resume();
                }
                EngineCommand::SystemSuspend => {
                    self.log_store.debug("收到系统休眠广播");
                    self.last_loop_wall_ms = Utc::now().timestamp_millis();
                }
                EngineCommand::Shutdown => {
                    return true;
                }
            }
        }
        false
    }

    fn handle_system_resume(&mut self) {
        self.release_http_client();
        self.poll_adapter(true);
        if self.running && self.state.read().unwrap().logged && self.session.is_initialized {
            self.last_keep_at_ms = 0;
            self.next_keep_trigger = "唤醒核验".to_string();
            self.last_kick_probe_at_ms = 0;
        }
    }

    fn notify_user(&self, title: &str, body: &str, kind: NotifyKind) {
        if self.config.notifications_enabled {
            self.sys_monitor.notify(title, body, kind);
        }
    }

    fn start_internal(&mut self, cfg: DialerConfig) {
        self.config = cfg;
        if self.running {
            let label = self.account_label();
            self.update_snap(|s| s.active_account_label = label);
            self.log_store.info(format!(
                "已更新运行配置，账号={}",
                self.account_label()
            ));
            return;
        }

        self.poll_adapter(true);
        self.clear_portal_latch();
        self.standalone_portal_probed = false;
        self.external_online_adapter = None;
        self.last_external_recheck_ms = 0;
        self.retry_count = 0;
        self.link_unreachable_count = 0;

        let restored = self.try_restore_session();
        if !restored {
            {
                let mut g = self.state.write().unwrap();
                g.init_random_identity(&self.config.user_agent);
            }
            let mac = self.last_adapter.mac.clone();
            let cfg_mac = self.config.portal_mac.clone();
            self.sync_preferred_mac(mac.as_deref(), Some(&cfg_mac));
            self.keep_success_count = 0;
        }

        self.running = true;
        let label = self.account_label();
        let meta = self.build_session_metadata();
        let history = self.heartbeat_history.clone();
        let keep_interval = if restored { self.keep_retry_sec } else { 0 };
        let keep_count = self.keep_success_count;
        let last_keep = self.last_keep_at_ms;
        let connected_since = if restored {
            self.connected_since_ms
        } else {
            0
        };

        self.update_snap(|s| {
            s.running = true;
            s.phase = if restored {
                DialerPhase::Online
            } else {
                DialerPhase::WaitingNetwork
            };
            s.detail_message = if restored {
                "正在恢复上次保活会话并验证心跳".into()
            } else {
                "正在检测校园网连接".into()
            };
            s.active_account_label = label;
            s.keep_interval_sec = keep_interval;
            s.next_keep_remaining_sec = 0;
            s.keep_success_count = keep_count;
            s.last_keep_at_ms = last_keep;
            s.connected_since_ms = connected_since;
            s.session = meta;
            s.heartbeat_history = history;
        });

        if restored {
            self.log_store
                .info("认证引擎已启动并恢复上次 CCTP 会话（将立即发送 KEEP 心跳验证）");
        } else {
            self.log_store
                .info("认证引擎已启动（绑定当前网卡源 IPv4，直连校园网不走代理）");
        }
    }

    fn stop_internal(&mut self, is_shutdown: bool) {
        if !self.running && !self.session.is_initialized {
            if !is_shutdown {
                self.update_snap(|s| {
                    s.running = false;
                    s.phase = DialerPhase::Stopped;
                    s.detail_message = "服务已停止".into();
                });
            }
            return;
        }
        self.running = false;
        self.had_reauth_event = false;
        if self.session.is_initialized && !self.term_url.is_empty() {
            if let Err(e) = self.send_term() {
                self.log_store.warn(format!("下线 TERM 失败: {e}"));
            } else {
                self.log_store.info("下线 TERM 已发送");
            }
        }
        self.reset_authorization_session();
        clear_active_session(true);
        self.state.write().unwrap().logged = false;
        self.release_http_client();
        let meta = self.build_session_metadata();
        self.update_snap(|s| {
            s.running = false;
            s.phase = DialerPhase::Stopped;
            s.detail_message = "服务已停止".into();
            s.keep_interval_sec = 0;
            s.next_keep_remaining_sec = 0;
            s.connected_since_ms = 0;
            s.pending_sms_verification = false;
            s.session = meta;
        });
        if !is_shutdown {
            self.log_store.info("认证引擎已停止");
        }
    }

    fn poll_adapter(&mut self, force: bool) {
        self.last_adapter_poll = Instant::now();
        let next = query_active_snapshot(&self.config.preferred_adapter);
        if !force && next == self.last_adapter {
            return;
        }

        let prev_ip = self.state.read().unwrap().user_ip.clone();
        let logged = self.state.read().unwrap().logged;
        let ip_changed = self.config.reauth_on_ip_change
            && logged
            && !prev_ip.is_empty()
            && next
                .ipv4
                .as_deref()
                .map(|ip| !ip.is_empty() && ip != prev_ip)
                .unwrap_or(false);

        if next.connected {
            if let Some(ref m) = next.mac {
                let cfg_mac = self.config.portal_mac.clone();
                self.sync_preferred_mac(Some(m), Some(&cfg_mac));
            }
        }

        if !next.connected {
            if logged || self.bound_adapter.is_some() {
                self.log_store.info("网络已断开，暂停认证并释放连接");
            }
            self.state.write().unwrap().logged = false;
            self.retry_count = 0;
            self.external_online_adapter = None;
            self.standalone_portal_probed = false;
            self.clear_portal_latch();
            self.link_unreachable_count = 0;
            self.release_http_client();
        } else if ip_changed {
            self.log_store.warn(format!(
                "检测到本机 IPv4 变更 ({prev_ip} -> {})，重置登录态以重新认证",
                next.ipv4.as_deref().unwrap_or("-")
            ));
            self.had_reauth_event = true;
            self.state.write().unwrap().logged = false;
            self.external_online_adapter = None;
            self.standalone_portal_probed = false;
            self.link_unreachable_count = 0;
            self.release_http_client();
        } else if next.ipv4 != self.last_adapter.ipv4 {
            // IPv4 changed while not logged (e.g. DHCP renew): drop any client
            // still bound to the previous address so probes never fail with
            // "address not available".
            self.link_unreachable_count = 0;
            self.release_http_client();
        } else if let Some(ref bound_name) = self.bound_adapter {
            if !next.adapter_name.eq_ignore_ascii_case(bound_name) {
                self.log_store.info("检测到活动网卡切换，重新绑定底层通道");
                self.state.write().unwrap().logged = false;
                self.external_online_adapter = None;
                self.standalone_portal_probed = false;
                self.clear_portal_latch();
                self.link_unreachable_count = 0;
                self.release_http_client();
            }
        }

        let snap_clone = next.clone();
        self.last_adapter = next;
        let running = self.running;
        let locked_adapter = self.config.preferred_adapter.trim().to_string();
        self.update_snap(|s| {
            s.adapter_connected = snap_clone.connected;
            s.is_wifi = snap_clone.is_wifi;
            s.adapter_name = snap_clone.adapter_name;
            s.adapter_description = snap_clone.adapter_description;
            s.ssid = snap_clone.ssid;
            s.ipv4 = snap_clone.ipv4;
            s.mac = snap_clone.mac;
            s.gateway_ip = snap_clone.gateway_ip;
            s.dns_servers = snap_clone.dns_servers;
            s.link_speed_mbps = snap_clone.link_speed_mbps;
            s.signal_quality = snap_clone.signal_quality;
            s.rssi_dbm = snap_clone.rssi_dbm;
            s.secondary_connected = snap_clone.secondary_connected;
            if !running {
                s.detail_message = if snap_clone.connected {
                    format!(
                        "已就绪（{}），点击连接即可自动认证",
                        s.ssid.as_deref().unwrap_or(&s.adapter_name)
                    )
                } else if !locked_adapter.is_empty() {
                    format!("已锁定网卡（{locked_adapter}）当前未连接")
                } else {
                    "未检测到可用网络适配器".into()
                };
            } else if !snap_clone.connected {
                s.phase = DialerPhase::WaitingNetwork;
                s.detail_message = if !locked_adapter.is_empty() {
                    format!("已锁定网卡（{locked_adapter}）未连接，等待恢复")
                } else {
                    "未检测到可用网络连接，等待接入".into()
                };
                s.next_keep_remaining_sec = 0;
                s.retry_count = 0;
            }
        });
    }

    fn step_running(&mut self) -> Duration {
        // Refresh the adapter snapshot right before probing so an IP change
        // applied between poll ticks is never used as a stale bind IP.
        self.poll_adapter(false);
        let adapter = self.last_adapter.clone();
        if !adapter.connected || adapter.ipv4.as_deref().unwrap_or("").is_empty() {
            self.retry_count = 0;
            let locked_adapter = self.config.preferred_adapter.trim().to_string();
            self.update_snap(|s| {
                s.phase = DialerPhase::WaitingNetwork;
                s.detail_message = if !locked_adapter.is_empty() {
                    format!("已锁定网卡（{locked_adapter}）未连接，等待恢复")
                } else {
                    "正在等待可用网络连接与 IPv4 地址".into()
                };
                s.next_keep_remaining_sec = 0;
                s.retry_count = 0;
            });
            return Duration::from_secs(2);
        }

        // Optional SSID whitelist (applies when connected over Wi-Fi)
        if self.config.ssid_filter_enabled && !self.config.allowed_ssids.is_empty() && adapter.is_wifi {
            if let Some(ref ssid) = adapter.ssid {
                if !self.config.allowed_ssids.contains(ssid) {
                    let msg = format!("当前 Wi-Fi ({ssid}) 不在白名单中");
                    self.update_snap(|s| {
                        s.phase = DialerPhase::SsidSkipped;
                        s.detail_message = msg;
                    });
                    return Duration::from_secs(2);
                }
            }
        }

        // Step 3: Active session -> KEEP heartbeat + kick-off check
        let is_logged = self.state.read().unwrap().logged;
        if is_logged && self.session.is_initialized {
            let client = match self.ensure_http_client(&adapter.adapter_name, adapter.ipv4.as_deref())
            {
                Ok(c) => c,
                Err(e) => {
                    self.log_store.error(format!("创建 HTTP 客户端失败: {e}"));
                    return Duration::from_secs(3);
                }
            };
            let now_ms = Utc::now().timestamp_millis();
            let kick_interval_ms = 30_000i64;
            if self.keep_retry_sec > 45 && (now_ms - self.last_kick_probe_at_ms) >= kick_interval_ms {
                self.last_kick_probe_at_ms = now_ms;
                if self.check_kicked_offline(&client) {
                    return Duration::from_millis(200);
                }
            }
            return self.maybe_heartbeat();
        }

        // Step 4: If already verified online externally, re-check every 25s
        if self.external_online_adapter.as_deref() == Some(&adapter.adapter_name)
            && !self.session.is_initialized
        {
            let now_ms = Utc::now().timestamp_millis();
            let interval_ms = 25_000i64;
            let elapsed = now_ms - self.last_external_recheck_ms;
            if elapsed < interval_ms {
                let rem_sec = ((interval_ms - elapsed + 999) / 1000).max(1) as u32;
                let msg = external_online_message(self.portal_logged, Some(rem_sec));
                self.update_snap(|s| {
                    s.phase = DialerPhase::ExternalOnline;
                    s.detail_message = msg;
                });
                return Duration::from_secs(1);
            }
            self.last_external_recheck_ms = now_ms;
            self.external_online_adapter = None;
        }

        // Safety latch: a successful standalone-portal login followed by
        // neither CCTP progress nor direct internet access must not loop forever.
        if self.portal_logged && !self.session.is_initialized {
            let now_ms = Utc::now().timestamp_millis();
            if self.portal_logged_at_ms > 0
                && now_ms - self.portal_logged_at_ms >= PORTAL_LOGGED_RETRY_SECS * 1000
            {
                self.log_store.warn(format!(
                    "网页 Portal 登录已超过 {PORTAL_LOGGED_RETRY_SECS}s 仍未进入 CCTP 认证或直连公网，重置 Portal 登录状态并重试"
                ));
                self.clear_portal_latch();
                self.standalone_portal_probed = false;
            }
        }

        // Step 5: Optional standalone H3C Portal pre-probe
        if !self.standalone_portal_probed
            && self.config.portal_auto_login
            && !self.config.portal_url.trim().is_empty()
        {
            self.standalone_portal_probed = true;
            if let Ok(client) = self.ensure_http_client(&adapter.adapter_name, adapter.ipv4.as_deref()) {
                let conn = ConnectivityClient::new(
                    self.state.clone(),
                    &client,
                    self.config.captive_url.clone(),
                );
                let required = conn
                    .detect_standalone_portal(&self.config.portal_url)
                    .unwrap_or(false);
                if required {
                    self.handle_standalone_portal(&adapter);
                    return Duration::from_secs(1);
                }
            }
        }

        // Step 6: Captive 204 probe
        let via = adapter.ipv4.as_deref().unwrap_or("default").to_string();
        self.update_snap(|s| {
            s.phase = DialerPhase::Probing;
            s.detail_message = format!("正在通过 {} ({via}) 探测校园网", adapter.adapter_name);
        });

        let client = match self.ensure_http_client(&adapter.adapter_name, adapter.ipv4.as_deref()) {
            Ok(c) => c,
            Err(e) => {
                self.log_store.error(format!("初始化 HTTP 客户端失败: {e}"));
                return Duration::from_secs(3);
            }
        };

        let conn = ConnectivityClient::new(
            self.state.clone(),
            &client,
            self.config.captive_url.clone(),
        );
        let mut probe_error: Option<String> = None;
        let mut status = match conn.detect_connectivity(None) {
            Ok(s) => s,
            Err(e) => {
                self.log_store.error(format!("连通性探测失败: {e}"));
                probe_error = Some(e);
                ConnectivityStatus::RequestError
            }
        };

        if status == ConnectivityStatus::RequestError {
            for alt_url in [
                "http://connectivitycheck.platform.hicloud.com/generate_204",
                "http://189.cn",
            ] {
                if let Ok(alt) = conn.probe_portal_discovery(alt_url) {
                    if matches!(
                        alt,
                        ConnectivityStatus::RequireAuthorization
                            | ConnectivityStatus::RequirePortalLogin
                    ) {
                        status = alt;
                        break;
                    }
                }
            }
        }

        match status {
            ConnectivityStatus::Success => {
                self.link_unreachable_count = 0;
                if self.portal_logged && self.portal_logged_at_ms > 0 {
                    // Direct internet access proves the post-portal upstream is open
                    // right now; keep the latch alive without re-logging in.
                    self.portal_logged_at_ms = Utc::now().timestamp_millis();
                }
                if !self.session.is_initialized {
                    self.external_online_adapter = Some(adapter.adapter_name.clone());
                    self.last_external_recheck_ms = Utc::now().timestamp_millis();
                    self.log_store.info(format!(
                        "网卡 {} ({via}) 204 探测已连通公网，每 25 秒持续巡检",
                        adapter.adapter_name
                    ));
                    let msg = external_online_message(self.portal_logged, None);
                    self.update_snap(|s| {
                        s.phase = DialerPhase::ExternalOnline;
                        s.detail_message = msg;
                    });
                } else if self.should_reauthorize() {
                    self.begin_authorization(&adapter);
                }
                Duration::from_secs(1)
            }
            ConnectivityStatus::RequireAuthorization => {
                self.external_online_adapter = None;
                self.link_unreachable_count = 0;
                if !self.config.has_credentials() {
                    self.update_snap(|s| {
                        s.phase = DialerPhase::ErrorBackoff;
                        s.detail_message = "检测到天翼校园网，请先在账号页填写账号和密码".into();
                    });
                    return Duration::from_secs(3);
                }
                self.begin_authorization(&adapter);
                if self.state.read().unwrap().logged {
                    return Duration::from_millis(500);
                }
                let backoff_ms = auth_retry_delay_ms(self.retry_count);
                let rc = self.retry_count;
                self.had_reauth_event = true;
                if rc == 3 {
                    self.notify_user(
                        "ESurfingDialer · 认证持续失败",
                        "连续 3 次校园网认证失败，请检查账号或网络状态",
                        NotifyKind::Error,
                    );
                }
                self.update_snap(|s| {
                    s.phase = DialerPhase::ErrorBackoff;
                    s.detail_message = format!(
                        "认证未完成，{} 秒后自动重试（第 {rc} 次）",
                        backoff_ms / 1000
                    );
                    s.retry_count = rc;
                });
                Duration::from_millis(backoff_ms)
            }
            ConnectivityStatus::RequirePortalLogin => {
                self.external_online_adapter = None;
                self.link_unreachable_count = 0;
                self.state.write().unwrap().logged = false;
                self.clear_portal_latch();
                self.handle_standalone_portal(&adapter);
                if self.config.portal_auto_login {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(10)
                }
            }
            ConnectivityStatus::RequestError => {
                // Link-level unreachability (stale DHCP lease, gateway gone) is
                // not an authentication problem: report it and back off instead
                // of retrying the portal every few seconds.
                if probe_error
                    .as_deref()
                    .map(is_link_unreachable_error)
                    .unwrap_or(false)
                {
                    self.link_unreachable_count = self.link_unreachable_count.saturating_add(1);
                    let backoff_sec = link_unreachable_backoff_sec(self.link_unreachable_count);
                    let ip = adapter.ipv4.as_deref().unwrap_or("");
                    let msg = format!(
                        "{}（{}s 后重试）",
                        link_unreachable_message(&adapter.adapter_name, ip),
                        backoff_sec
                    );
                    self.update_snap(|s| {
                        s.phase = DialerPhase::LinkUnreachable;
                        s.detail_message = msg;
                    });
                    return Duration::from_secs(backoff_sec as u64);
                }
                self.link_unreachable_count = 0;
                if self.config.portal_auto_login
                    && !self.config.portal_url.trim().is_empty()
                    && !self.portal_logged
                {
                    self.log_store.info(format!(
                        "204 探测遇到跳转，尝试直接通过网页 Portal ({}) 登录",
                        self.config.portal_url
                    ));
                    self.handle_standalone_portal(&adapter);
                    Duration::from_secs(3)
                } else if self.portal_logged {
                    self.update_snap(|s| {
                        s.phase = DialerPhase::ErrorBackoff;
                        s.detail_message = "网页 Portal 已登录但上游尚未放行，稍后重试".into();
                    });
                    Duration::from_secs(5)
                } else {
                    self.update_snap(|s| {
                        s.phase = DialerPhase::ErrorBackoff;
                        s.detail_message = "校园网探测暂未返回认证配置，5 秒后自动重试".into();
                    });
                    Duration::from_secs(5)
                }
            }
        }
    }

    fn should_reauthorize(&self) -> bool {
        let logged = self.state.read().unwrap().logged;
        self.session.is_initialized && !logged && (!self.keep_url.is_empty() || !self.term_url.is_empty())
    }

    fn begin_authorization(&mut self, adapter: &AdapterSnapshot) {
        self.update_snap(|s| {
            s.phase = DialerPhase::Authenticating;
            s.detail_message = "正在初始化会话并认证".into();
        });

        let was_logged = self.state.read().unwrap().logged;
        if (was_logged || !self.keep_url.is_empty() || !self.term_url.is_empty())
            && self.session.is_initialized
            && !self.term_url.is_empty()
        {
            if let Err(e) = self.send_term() {
                self.log_store.warn(format!("重认证前 TERM 失败: {e}"));
            }
        }

        self.reset_authorization_session();
        {
            let mut g = self.state.write().unwrap();
            g.logged = false;
            g.rotate_client_id();
        }
        // A new CCTP attempt supersedes any earlier standalone-portal latch.
        self.clear_portal_latch();
        self.log_store.info("已轮换新 Client-ID，开始 CCTP 完整认证");

        self.authorize(adapter);
    }

    fn authorize(&mut self, adapter: &AdapterSnapshot) {
        let cfg_mac = self.config.portal_mac.clone();
        self.sync_preferred_mac(adapter.mac.as_deref(), Some(&cfg_mac));

        let client = match self.ensure_http_client(&adapter.adapter_name, adapter.ipv4.as_deref()) {
            Ok(c) => c,
            Err(e) => {
                self.log_store.error(format!("HTTP 客户端初始化失败: {e}"));
                self.retry_count += 1;
                return;
            }
        };

        // Step 1: SMS verification if needed
        let mut sms_code = self.config.sms_code.trim().to_string();
        if sms_code.is_empty() {
            let sms_client = SmsClient::new(self.state.clone(), &client);
            if sms_client.check_verify_code_status(&self.config.user)
                && sms_client.get_verify_code(&self.config.user)
            {
                self.log_store
                    .info("本次登录需要短信验证码，已请求下发，等待用户输入");
                self.notify_user(
                    "ESurfingDialer · 需要短信验证码",
                    "运营商已下发验证码，请打开主窗口输入以完成认证",
                    NotifyKind::Info,
                );
                let (tx, rx) = mpsc::channel();
                if let Ok(mut guard) = self.sms_tx.lock() {
                    *guard = Some(tx);
                }
                self.update_snap(|s| {
                    s.phase = DialerPhase::WaitingSms;
                    s.detail_message = "请输入手机收到的短信验证码".into();
                    s.pending_sms_verification = true;
                });
                sms_code = rx.recv_timeout(Duration::from_secs(180)).unwrap_or_default();
                if let Ok(mut guard) = self.sms_tx.lock() {
                    *guard = None;
                }
                self.update_snap(|s| s.pending_sms_verification = false);
                if sms_code.is_empty() || !self.running {
                    self.log_store.warn("短信验证码输入超时或已取消");
                    self.retry_count += 1;
                    return;
                }
            }
        }

        // Step 2: Session init (fixed ZSM or dynamic ZSM v2 + legacy UA fallback)
        if let Err(e) = self.init_session(&client) {
            self.log_store.error(format!("会话初始化失败: {e}"));
            self.retry_count += 1;
            return;
        }

        {
            let g = self.state.read().unwrap();
            self.log_store.info(format!(
                "会话协商成功: algo={} ({}), userIP={}, acIP={}",
                self.session.algorithm_name(),
                if self.session.is_dynamic {
                    "动态ZSM v2"
                } else {
                    "固定ZSM"
                },
                g.user_ip,
                g.ac_ip
            ));
        }

        // Step 3: Get ticket
        let ticket = match self.get_ticket(&client) {
            Ok(t) => t,
            Err(e) => {
                self.log_store.error(format!("获取 Ticket 失败: {e}"));
                self.retry_count += 1;
                return;
            }
        };
        if ticket.trim().is_empty() {
            self.log_store.error("获取 Ticket 失败：响应中缺少 <ticket>");
            self.retry_count += 1;
            return;
        }
        self.state.write().unwrap().ticket = ticket;

        // Step 4: Login with strict keep-url validation
        if let Err(e) = self.login(&client, &sms_code) {
            self.log_store.error(format!("登录失败: {e}"));
            self.retry_count += 1;
            return;
        }

        let now_ms = Utc::now().timestamp_millis();
        self.retry_count = 0;
        self.link_unreachable_count = 0;
        self.last_keep_at_ms = now_ms;
        self.last_kick_probe_at_ms = now_ms;
        self.connected_since_ms = now_ms;
        self.next_keep_trigger = "自动".to_string();
        self.state.write().unwrap().logged = true;
        self.persist_active_session();

        let keep_sec = self.keep_retry_sec;
        let meta = self.build_session_metadata();
        let history = self.heartbeat_history.clone();
        self.log_store
            .info(format!("认证成功！keep-retry={keep_sec}s，会话已加密保存"));
        if self.had_reauth_event {
            self.had_reauth_event = false;
            self.notify_user(
                "ESurfingDialer · 已自动重连",
                &format!("校园网已重新认证上线（周期 {keep_sec}s 保活中）"),
                NotifyKind::Info,
            );
        }
        self.update_snap(|s| {
            s.phase = DialerPhase::Online;
            s.detail_message = format!("已认证 · 按 {keep_sec}s 周期保活");
            s.keep_interval_sec = keep_sec;
            s.next_keep_remaining_sec = keep_sec;
            s.last_keep_at_ms = now_ms;
            s.connected_since_ms = now_ms;
            s.retry_count = 0;
            s.session = meta;
            s.heartbeat_history = history;
        });
    }

    fn init_session(&mut self, client: &DialerHttpClient) -> Result<(), String> {
        let (ticket_url, payload, current_ua) = {
            let g = self.state.read().unwrap();
            (g.ticket_url.clone(), g.algo_id.clone(), g.user_agent.clone())
        };
        match client.post_cctp(&ticket_url, &payload, &[]) {
            Ok(resp) => {
                let primary_err = {
                    let mut g = self.state.write().unwrap();
                    self.session.initialize(&resp.body, &mut g)
                };
                if primary_err.is_ok() {
                    return Ok(());
                }
                let legacy_ua = self.config.legacy_user_agent.clone();
                if legacy_ua.trim().is_empty() || legacy_ua == current_ua {
                    return primary_err;
                }
                self.log_store.warn(format!(
                    "当前 UA ({current_ua}) 解析 ZSM 失败，尝试回退旧版 UA ({legacy_ua})"
                ));
                self.state.write().unwrap().user_agent = legacy_ua.clone();
                match client.post_cctp(&ticket_url, &payload, &[]) {
                    Ok(legacy_resp) => {
                        let res = {
                            let mut g = self.state.write().unwrap();
                            self.session.initialize(&legacy_resp.body, &mut g)
                        };
                        if res.is_ok() {
                            self.log_store
                                .info(format!("已通过回退 UA ({legacy_ua}) 完成会话初始化"));
                            Ok(())
                        } else {
                            self.state.write().unwrap().user_agent = current_ua;
                            res
                        }
                    }
                    Err(HttpError::DynamicZsmModule(dyn_resp)) => {
                        let res = {
                            let mut g = self.state.write().unwrap();
                            self.session
                                .initialize_dynamic_module(&dyn_resp.body, &mut g)
                        };
                        if res.is_ok() {
                            self.log_store
                                .info("已通过回退 UA 完成动态 ZSM v2 初始化");
                            Ok(())
                        } else {
                            self.state.write().unwrap().user_agent = current_ua;
                            res
                        }
                    }
                    Err(HttpError::Message(m)) => {
                        self.state.write().unwrap().user_agent = current_ua;
                        Err(m)
                    }
                }
            }
            Err(HttpError::DynamicZsmModule(dyn_resp)) => {
                let mut g = self.state.write().unwrap();
                self.session
                    .initialize_dynamic_module(&dyn_resp.body, &mut g)
            }
            Err(HttpError::Message(m)) => Err(m),
        }
    }

    fn get_ticket(&self, client: &DialerHttpClient) -> Result<String, String> {
        let (ticket_url, xml) = {
            let g = self.state.read().unwrap();
            (g.ticket_url.clone(), build_ticket_payload(&g))
        };
        let enc = self.session.encrypt(&xml)?;
        let resp = client
            .post_cctp(&ticket_url, &enc, &[])
            .map_err(|e| e.to_string())?;
        let dec = self.session.decrypt(&String::from_utf8_lossy(&resp.body))?;
        Ok(extract_tag(&dec, "ticket"))
    }

    fn login(&mut self, client: &DialerHttpClient, sms_code: &str) -> Result<(), String> {
        let (auth_url, xml) = {
            let g = self.state.read().unwrap();
            (
                g.auth_url.clone(),
                build_login_payload(&g, &self.config.user, &self.config.password, sms_code),
            )
        };
        let enc = self.session.encrypt(&xml)?;
        let resp = client
            .post_cctp(&auth_url, &enc, &[])
            .map_err(|e| e.to_string())?;
        let dec = self.session.decrypt(&String::from_utf8_lossy(&resp.body))?;

        let parsed_keep = extract_tag(&dec, "keep-url");
        let parsed_term = extract_tag(&dec, "term-url");
        let parsed_retry = extract_tag(&dec, "keep-retry");

        if parsed_keep.is_empty() {
            self.keep_url.clear();
            self.term_url.clear();
            self.keep_retry_sec = 0;
            return Err(summarize_login_failure(&dec));
        }

        self.keep_url = parsed_keep;
        self.term_url = parsed_term;
        self.keep_retry_sec = parsed_retry
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&v| v > 0)
            .unwrap_or(60);
        Ok(())
    }

    fn check_kicked_offline(&mut self, client: &DialerHttpClient) -> bool {
        let conn = ConnectivityClient::new(
            self.state.clone(),
            client,
            self.config.captive_url.clone(),
        );
        let status = conn
            .detect_connectivity(None)
            .unwrap_or(ConnectivityStatus::RequestError);
        match status {
            ConnectivityStatus::RequireAuthorization
            | ConnectivityStatus::RequirePortalLogin => {
                self.log_store
                    .warn("检测到当前设备已被其他设备踢下线（网关要求重新认证），立即自动重连");
                self.had_reauth_event = true;
                self.notify_user(
                    "ESurfingDialer · 检测到被踢下线",
                    "当前设备已被其他终端下线，正在自动重新认证...",
                    NotifyKind::Warning,
                );
                self.state.write().unwrap().logged = false;
                self.clear_portal_latch();
                self.standalone_portal_probed = false;
                self.external_online_adapter = None;
                clear_active_session(true);
                self.update_snap(|s| {
                    s.phase = DialerPhase::Probing;
                    s.detail_message = "检测到被踢下线，正在自动重新认证".into();
                    s.next_keep_remaining_sec = 0;
                });
                true
            }
            _ => false,
        }
    }

    fn maybe_heartbeat(&mut self) -> Duration {
        if self.keep_url.is_empty() || self.keep_retry_sec == 0 {
            self.state.write().unwrap().logged = false;
            return Duration::from_millis(200);
        }
        let now_ms = Utc::now().timestamp_millis();
        let elapsed_ms = (now_ms - self.last_keep_at_ms).max(0);
        let interval_ms = (self.keep_retry_sec as i64) * 1000;
        let remaining_ms = (interval_ms - elapsed_ms).max(0);
        if remaining_ms > 0 {
            let rem_sec = ((remaining_ms + 999) / 1000) as u32;
            let meta = self.build_session_metadata();
            let keep_sec = self.keep_retry_sec;
            let keep_count = self.keep_success_count;
            let since = self.connected_since_ms;
            self.update_snap(|s| {
                s.phase = DialerPhase::Online;
                s.keep_interval_sec = keep_sec;
                s.next_keep_remaining_sec = rem_sec.max(1);
                s.keep_success_count = keep_count;
                s.connected_since_ms = since;
                s.session = meta;
            });
            return Duration::from_millis((remaining_ms as u64).min(1000));
        }

        let trigger = std::mem::replace(&mut self.next_keep_trigger, "自动".to_string());
        let t0 = Instant::now();
        match self.send_heartbeat() {
            Ok(()) => {
                let now = Utc::now().timestamp_millis();
                let latency = t0.elapsed().as_millis() as u64;
                self.last_keep_at_ms = now;
                self.keep_success_count += 1;
                let detail = {
                    let ip = self.state.read().unwrap().user_ip.clone();
                    if ip.is_empty() {
                        self.last_adapter.adapter_name.clone()
                    } else {
                        ip
                    }
                };
                self.record_heartbeat(
                    self.keep_success_count,
                    now,
                    true,
                    latency,
                    self.keep_retry_sec,
                    &trigger,
                    &detail,
                );
                self.persist_active_session();
                self.log_store.info(format!(
                    "KEEP 保活成功 (#{}, {trigger}, {latency}ms)，下次间隔={}s",
                    self.keep_success_count, self.keep_retry_sec
                ));
                let keep_sec = self.keep_retry_sec;
                let keep_count = self.keep_success_count;
                let since = self.connected_since_ms;
                let meta = self.build_session_metadata();
                let history = self.heartbeat_history.clone();
                self.update_snap(|s| {
                    s.phase = DialerPhase::Online;
                    s.detail_message = format!("已认证 · 按 {keep_sec}s 周期保活");
                    s.keep_interval_sec = keep_sec;
                    s.next_keep_remaining_sec = keep_sec;
                    s.keep_success_count = keep_count;
                    s.last_keep_at_ms = now;
                    s.connected_since_ms = since;
                    s.session = meta;
                    s.heartbeat_history = history;
                });
                Duration::from_secs(1)
            }
            Err(e) => {
                let now = Utc::now().timestamp_millis();
                let latency = t0.elapsed().as_millis() as u64;
                let short_err: String = e.chars().take(60).collect();
                self.record_heartbeat(
                    self.keep_success_count,
                    now,
                    false,
                    latency,
                    0,
                    &trigger,
                    &short_err,
                );
                self.log_store
                    .error(format!("KEEP 保活失败 ({trigger})，清除登录态并重连: {e}"));
                self.had_reauth_event = true;
                self.notify_user(
                    "ESurfingDialer · 心跳中断",
                    "保活心跳失败，正在自动重新认证...",
                    NotifyKind::Warning,
                );
                self.state.write().unwrap().logged = false;
                clear_active_session(true);
                let history = self.heartbeat_history.clone();
                self.update_snap(|s| {
                    s.phase = DialerPhase::Probing;
                    s.detail_message = "心跳失败，正在重新认证".into();
                    s.next_keep_remaining_sec = 0;
                    s.heartbeat_history = history;
                });
                Duration::from_millis(300)
            }
        }
    }

    fn send_heartbeat(&mut self) -> Result<(), String> {
        let client = self
            .bound_http
            .as_ref()
            .ok_or_else(|| "HTTP client unavailable".to_string())?;
        let xml = {
            let g = self.state.read().unwrap();
            build_heartbeat_payload(&g)
        };
        let enc = self.session.encrypt(&xml)?;
        let resp = client
            .post_cctp(&self.keep_url, &enc, &[])
            .map_err(|e| e.to_string())?;
        let dec = self.session.decrypt(&String::from_utf8_lossy(&resp.body))?;
        if let Ok(interval) = extract_tag(&dec, "interval").trim().parse::<u32>() {
            if interval > 0 {
                self.keep_retry_sec = interval;
            }
        }
        Ok(())
    }

    fn send_term(&self) -> Result<(), String> {
        let Some(client) = self.bound_http.as_ref() else {
            return Ok(());
        };
        if self.term_url.is_empty() || !self.session.is_initialized {
            return Ok(());
        }
        let xml = {
            let g = self.state.read().unwrap();
            build_term_payload(&g)
        };
        let enc = self.session.encrypt(&xml)?;
        let _ = client
            .post_cctp_fast(&self.term_url, &enc)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn send_keep_manual(&mut self) {
        if !self.session.is_initialized || self.keep_url.is_empty() {
            self.log_store.warn("手动 KEEP 跳过：当前没有活跃认证会话");
            return;
        }
        let t0 = Instant::now();
        match self.send_heartbeat() {
            Ok(()) => {
                let now = Utc::now().timestamp_millis();
                let latency = t0.elapsed().as_millis() as u64;
                self.last_keep_at_ms = now;
                self.keep_success_count += 1;
                let detail = self.state.read().unwrap().user_ip.clone();
                self.record_heartbeat(
                    self.keep_success_count,
                    now,
                    true,
                    latency,
                    self.keep_retry_sec,
                    "手动",
                    &detail,
                );
                self.persist_active_session();
                self.log_store.info(format!(
                    "手动 KEEP 成功 ({latency}ms)，下次间隔={}s",
                    self.keep_retry_sec
                ));
            }
            Err(e) => {
                let now = Utc::now().timestamp_millis();
                let latency = t0.elapsed().as_millis() as u64;
                let short_err: String = e.chars().take(60).collect();
                self.record_heartbeat(
                    self.keep_success_count,
                    now,
                    false,
                    latency,
                    0,
                    "手动",
                    &short_err,
                );
                self.log_store.error(format!("手动 KEEP 失败: {e}"));
                self.state.write().unwrap().logged = false;
                clear_active_session(true);
            }
        }
        let logged = self.state.read().unwrap().logged;
        let keep_sec = self.keep_retry_sec;
        let keep_count = self.keep_success_count;
        let last_keep = self.last_keep_at_ms;
        let history = self.heartbeat_history.clone();
        self.update_snap(|s| {
            s.keep_interval_sec = keep_sec;
            s.next_keep_remaining_sec = if logged { keep_sec } else { 0 };
            s.keep_success_count = keep_count;
            s.last_keep_at_ms = last_keep;
            s.heartbeat_history = history;
        });
    }

    fn force_term_manual(&mut self) {
        if !self.session.is_initialized || self.term_url.is_empty() {
            self.log_store.warn("手动 TERM 跳过：当前无 TERM 地址");
            return;
        }
        match self.send_term() {
            Ok(()) => self.log_store.info("手动 TERM 下线请求已发送"),
            Err(e) => self.log_store.warn(format!("手动 TERM 异常: {e}")),
        }
        self.reset_authorization_session();
        clear_active_session(true);
        self.state.write().unwrap().logged = false;
        self.external_online_adapter = None;
        self.standalone_portal_probed = false;
        let meta = self.build_session_metadata();
        self.update_snap(|s| {
            s.phase = DialerPhase::Probing;
            s.detail_message = "已手动下线".into();
            s.keep_interval_sec = 0;
            s.next_keep_remaining_sec = 0;
            s.session = meta;
        });
    }

    /// Release + renew the active adapter's DHCP lease to obtain a new campus
    /// IPv4. Blocking (runs on the engine thread); the UI shows progress from
    /// `snapshot.ip_renew_running` / `ip_renew_message`. When the campus DHCP
    /// server hands out a different address, the normal IP-change path resets
    /// the login state and re-authenticates automatically.
    fn change_ip_manual(&mut self) {
        if self.snapshot.read().map(|s| s.ip_renew_running).unwrap_or(false) {
            return;
        }
        let now_ms = Utc::now().timestamp_millis();
        let last_ms = self.snapshot.read().map(|s| s.ip_renew_at_ms).unwrap_or(0);
        let remaining = cooldown_remaining_secs(last_ms / 1000, now_ms / 1000);
        if remaining > 0 {
            let msg = format!(
                "更换 IP 过于频繁：请 {remaining}s 后再试（冷却 {IP_RENEW_COOLDOWN_SECS}s，避免校园网判定异常）"
            );
            self.log_store.warn(&msg);
            self.update_snap(|s| {
                s.ip_renew_message = msg.clone();
                s.ip_renew_at_ms = now_ms;
            });
            return;
        }
        self.update_snap(|s| {
            s.ip_renew_running = true;
            s.ip_renew_message = "正在释放 DHCP 租约并重新获取 IP...".into();
            s.ip_renew_at_ms = now_ms;
        });
        self.log_store.info("开始更换公网 IP：释放并重新获取 DHCP 租约");

        let finish = |runner: &mut Self, msg: String, ok: bool| {
            if ok {
                runner.log_store.info(&msg);
            } else {
                runner.log_store.warn(&msg);
            }
            runner.update_snap(|s| {
                s.ip_renew_running = false;
                s.ip_renew_message = msg;
            });
        };

        let info = match find_adapter_for_renew(&self.config.preferred_adapter) {
            Ok(i) => i,
            Err(e) => {
                finish(self, format!("更换 IP 失败：{e}"), false);
                return;
            }
        };
        let old_ip = self
            .last_adapter
            .ipv4
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| current_ipv4_for_index(info.if_index))
            .unwrap_or_default();

        // Release + renew. Without elevation this usually returns ERROR_ACCESS_DENIED;
        // fall back to the elevated `--renew-dhcp` helper (UAC prompt).
        let mut result = release_and_renew_dhcp(info.if_index);
        if let Err(ref e) = result {
            if e.contains("权限不足") {
                self.log_store.info("当前权限不足，请求以管理员身份重新获取 DHCP 租约");
                result = match run_elevated_renew_helper(&self.config.preferred_adapter) {
                    Ok(0) => Ok(()),
                    Ok(_) => Err("管理员提权进程执行失败".to_string()),
                    Err(e2) => Err(e2),
                };
            }
        }
        if let Err(e) = result {
            finish(self, format!("更换 IP 失败：{e}"), false);
            return;
        }

        // Wait for the interface to come back with an IPv4 (up to 12s).
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut new_ip = String::new();
        while Instant::now() < deadline {
            self.poll_adapter(true);
            let cur = current_ipv4_for_index(info.if_index);
            if let Some(ip) = cur.filter(|s| !s.is_empty()) {
                new_ip = ip;
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }
        self.poll_adapter(true);
        if new_ip.is_empty() {
            finish(
                self,
                format!("更换 IP 失败：12s 内未重新获得 IPv4（{}）", info.friendly_name),
                false,
            );
            return;
        }
        let outcome = classify_ip_renew(&old_ip, &new_ip);
        finish(self, outcome.message(), true);
    }

    fn run_diagnostic_probe(&mut self) {
        self.poll_adapter(true);
        let adapter = self.last_adapter.clone();
        if !adapter.connected {
            self.log_store.warn("诊断探测跳过：当前未连接网络");
            self.update_snap(|s| {
                s.diagnostic_probe = DiagnosticProbeResult {
                    running: false,
                    timestamp_ms: Utc::now().timestamp_millis(),
                    captive_status_label: "未连接网络".into(),
                    summary: "请先连接校园网后再执行体检".into(),
                    ..Default::default()
                };
            });
            return;
        }

        self.update_snap(|s| {
            s.diagnostic_probe.running = true;
            s.diagnostic_probe.summary = "正在测量 DNS、网关与公网 204 延迟...".into();
        });

        let client = match self.ensure_http_client(&adapter.adapter_name, adapter.ipv4.as_deref()) {
            Ok(c) => c,
            Err(e) => {
                self.update_snap(|s| {
                    s.diagnostic_probe.running = false;
                    s.diagnostic_probe.summary = format!("初始化 HTTP 客户端失败: {e}");
                });
                return;
            }
        };

        // 1. DNS latency
        let dns_host = Url::parse(&self.config.captive_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "connect.rom.miui.com".to_string());
        let dns_ms = {
            let t0 = Instant::now();
            (dns_host.as_str(), 80u16)
                .to_socket_addrs()
                .ok()
                .map(|_| (t0.elapsed().as_millis() as u64).max(1))
        };

        // 2. Gateway / Portal TCP RTT
        let (ac_ip, portal_host_port) = {
            let g = self.state.read().unwrap();
            let p = Url::parse(&self.config.portal_url).ok().and_then(|u| {
                let h = u.host_str()?.to_string();
                let port = u.port_or_known_default().unwrap_or(80);
                Some((h, port))
            });
            (g.ac_ip.clone(), p)
        };
        let (gw_host, gw_port) = if !ac_ip.is_empty() {
            (ac_ip, 80u16)
        } else if !adapter.gateway_ip.is_empty() {
            (adapter.gateway_ip.clone(), 80u16)
        } else if let Some((h, p)) = portal_host_port {
            (h, p)
        } else {
            (String::new(), 80u16)
        };
        let gw_ms = if !gw_host.is_empty() {
            let t0 = Instant::now();
            (gw_host.as_str(), gw_port)
                .to_socket_addrs()
                .ok()
                .and_then(|mut it| it.next())
                .and_then(|addr: SocketAddr| {
                    TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()
                })
                .map(|_| (t0.elapsed().as_millis() as u64).max(1))
        } else {
            None
        };

        // 3. 3x 204 probe
        let conn = ConnectivityClient::new(
            self.state.clone(),
            &client,
            self.config.captive_url.clone(),
        );
        let mut rtts = Vec::new();
        let mut last_status = ConnectivityStatus::RequestError;
        for _ in 0..3 {
            let t0 = Instant::now();
            let st = conn
                .detect_connectivity(None)
                .unwrap_or(ConnectivityStatus::RequestError);
            let dt = (t0.elapsed().as_millis() as u64).max(1);
            last_status = st;
            if st != ConnectivityStatus::RequestError {
                rtts.push(dt);
            }
        }
        let avg_rtt = if !rtts.is_empty() {
            Some(rtts.iter().sum::<u64>() / rtts.len() as u64)
        } else {
            None
        };
        let jitter = if rtts.len() >= 2 {
            Some(rtts.iter().max().unwrap() - rtts.iter().min().unwrap())
        } else {
            None
        };
        let status_label = match last_status {
            ConnectivityStatus::Success => "公网直连正常",
            ConnectivityStatus::RequireAuthorization => "待天翼 CCTP 认证",
            ConnectivityStatus::RequirePortalLogin => "待 H3C 网页认证",
            ConnectivityStatus::RequestError => "探测超时/受限",
        };
        let mut summary = status_label.to_string();
        if let Some(a) = avg_rtt {
            summary.push_str(&format!(" · 公网 {a}ms"));
        }
        if let Some(j) = jitter {
            summary.push_str(&format!(" (抖动 {j}ms)"));
        }
        if let Some(d) = dns_ms {
            summary.push_str(&format!(" · DNS {d}ms"));
        }
        if let Some(g) = gw_ms {
            summary.push_str(&format!(" · 网关 {g}ms"));
        }

        self.log_store.info(format!(
            "网络体检完成: {summary} (adapter={}, IP={})",
            adapter.adapter_name,
            adapter.ipv4.as_deref().unwrap_or("-")
        ));
        let meta = self.build_session_metadata();
        self.update_snap(|s| {
            s.session = meta;
            s.diagnostic_probe = DiagnosticProbeResult {
                running: false,
                timestamp_ms: Utc::now().timestamp_millis(),
                dns_latency_ms: dns_ms,
                gateway_latency_ms: gw_ms,
                public_rtt_avg_ms: avg_rtt,
                public_rtt_jitter_ms: jitter,
                captive_status_label: status_label.to_string(),
                summary,
            };
        });
    }

    fn handle_standalone_portal(&mut self, adapter: &AdapterSnapshot) {
        if !self.config.portal_auto_login {
            self.log_store
                .warn("检测到独立 H3C Portal，当前账号为纯天翼模式（未开启网页自动登录）");
            self.update_snap(|s| {
                s.phase = DialerPhase::ErrorBackoff;
                s.detail_message = "检测到网页 Portal 认证页，当前未开启网页自动登录".into();
            });
            return;
        }
        if self.portal_logged {
            return;
        }
        self.update_snap(|s| {
            s.phase = DialerPhase::Authenticating;
            s.detail_message = "正在通过网页 Portal 自动登录".into();
        });

        let client = match self.ensure_http_client(&adapter.adapter_name, adapter.ipv4.as_deref()) {
            Ok(c) => c,
            Err(e) => {
                self.log_store.error(format!("HTTP 客户端初始化失败: {e}"));
                return;
            }
        };
        let (user_ip, cached_byod) = {
            let g = self.state.read().unwrap();
            let ip = if g.user_ip.is_empty() {
                adapter.ipv4.clone().unwrap_or_default()
            } else {
                g.user_ip.clone()
            };
            (ip, g.last_captive_redirect_url.clone())
        };
        let log_clone = self.log_store.clone();
        let portal = PortalClient::new(&client, self.config.captive_url.clone(), move |m| {
            log_clone.info(m)
        });
        let detected_mac = adapter.mac.as_deref().unwrap_or("");
        match portal.portal_login(
            &self.config.portal_url,
            self.config.effective_portal_user(),
            self.config.effective_portal_password(),
            &user_ip,
            &self.config.portal_mac,
            detected_mac,
            &cached_byod,
        ) {
            Ok(resolved_mac) => {
                if !resolved_mac.is_empty() {
                    self.state.write().unwrap().mac = resolved_mac.clone();
                    self.log_store.info(format!(
                        "独立 H3C Portal 登录成功（使用 MAC: {resolved_mac}），等待跳转 CCTP"
                    ));
                } else {
                    self.log_store
                        .info("独立 H3C Portal 登录成功，等待跳转 CCTP");
                }
                self.mark_portal_logged();
            }
            Err(e) => {
                self.log_store
                    .error(format!("独立 H3C Portal 登录失败: {e}"));
                if is_link_unreachable_error(&e) {
                    let msg = link_unreachable_message(
                        &adapter.adapter_name,
                        adapter.ipv4.as_deref().unwrap_or(""),
                    );
                    self.update_snap(|s| {
                        s.phase = DialerPhase::LinkUnreachable;
                        s.detail_message = msg;
                    });
                } else {
                    self.update_snap(|s| {
                        s.phase = DialerPhase::ErrorBackoff;
                        s.detail_message = "网页 Portal 登录未成功，稍后自动重试".into();
                    });
                }
            }
        }
    }

    /// Record a successful standalone-portal login with a fresh timestamp so the
    /// latch timeout is anchored to this login.
    fn mark_portal_logged(&mut self) {
        self.portal_logged = true;
        self.portal_logged_at_ms = Utc::now().timestamp_millis();
    }

    /// Forget the standalone-portal latch and its timestamp.
    fn clear_portal_latch(&mut self) {
        self.portal_logged = false;
        self.portal_logged_at_ms = 0;
    }

    fn reset_authorization_session(&mut self) {
        self.session.reset();
        {
            let mut g = self.state.write().unwrap();
            g.algo_id = constants::INITIAL_ALGO_ID.to_string();
            g.ticket.clear();
            if !self.config.user_agent.trim().is_empty() {
                g.user_agent = self.config.user_agent.clone();
            }
        }
        self.keep_url.clear();
        self.term_url.clear();
        self.keep_retry_sec = 0;
        self.last_keep_at_ms = 0;
        self.connected_since_ms = 0;
    }

    fn ensure_http_client(
        &mut self,
        adapter_name: &str,
        ipv4: Option<&str>,
    ) -> Result<DialerHttpClient, String> {
        if let Some(ref existing) = self.bound_http {
            if self.bound_adapter.as_deref() == Some(adapter_name)
                && self.bound_ipv4.as_deref() == ipv4
            {
                return Ok(existing.clone());
            }
        }
        self.release_http_client();
        let created = DialerHttpClient::new(
            self.state.clone(),
            self.log_store.clone(),
            ipv4.map(str::to_string),
        )?;
        self.bound_adapter = Some(adapter_name.to_string());
        self.bound_ipv4 = ipv4.map(str::to_string);
        self.bound_http = Some(created.clone());
        Ok(created)
    }

    fn release_http_client(&mut self) {
        self.bound_http = None;
        self.bound_adapter = None;
        self.bound_ipv4 = None;
    }

    fn build_session_metadata(&self) -> SessionMetadata {
        let g = self.state.read().unwrap();
        let client_id_hash = if !g.client_id.is_empty() {
            let full = sha256_hex_lower(g.client_id.as_bytes());
            full[..12.min(full.len())].to_string()
        } else {
            String::new()
        };
        let keep_host = Url::parse(&self.keep_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        let term_host = Url::parse(&self.term_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();

        SessionMetadata {
            client_id_hash,
            algo_id: g.algo_id.clone(),
            algorithm_name: self.session.algorithm_name().to_string(),
            dynamic_zsm: self.session.is_dynamic,
            user_ip: g.user_ip.clone(),
            ac_ip: g.ac_ip.clone(),
            active_mac: g.mac.clone(),
            keep_host,
            term_host,
            school_id: g.school_id.clone(),
            domain: g.domain.clone(),
            area: g.area.clone(),
        }
    }

    fn sync_preferred_mac(&self, detected: Option<&str>, configured: Option<&str>) {
        let explicit = normalize_mac(configured);
        let det = normalize_mac(detected);
        let source = if explicit.is_some() {
            "手动配置"
        } else {
            "本机网卡自动读取"
        };
        let Some(chosen) = explicit.or(det) else {
            return;
        };
        let changed = {
            let mut g = self.state.write().unwrap();
            if g.mac.eq_ignore_ascii_case(&chosen) {
                false
            } else {
                g.mac = chosen.clone();
                true
            }
        };
        if changed {
            self.log_store
                .info(format!("已更新认证 MAC ({source}): {chosen}"));
        }
    }

    fn preload_history(&mut self) {
        let Some(persisted) = load_session() else {
            return;
        };
        if !persisted.heartbeat_history.is_empty() {
            let len = persisted.heartbeat_history.len();
            let start = len.saturating_sub(MAX_HISTORY);
            self.heartbeat_history = persisted.heartbeat_history[start..].to_vec();
            let last_ok = self
                .heartbeat_history
                .iter()
                .rev()
                .find(|r| r.success)
                .map(|r| r.timestamp_ms)
                .unwrap_or(persisted.last_keep_at_ms);
            let hist = self.heartbeat_history.clone();
            self.update_snap(|s| {
                s.last_keep_at_ms = last_ok;
                s.heartbeat_history = hist;
            });
        }
    }

    fn try_restore_session(&mut self) -> bool {
        let Some(persisted) = load_session() else {
            return false;
        };
        if !persisted.active || persisted.keep_url.is_empty() || persisted.algo_id.is_empty() {
            return false;
        }
        let current_acc_hash = sha256_hex_lower(self.config.user.trim().as_bytes());
        if !persisted.account_hash.is_empty() && persisted.account_hash != current_acc_hash {
            return false;
        }
        let age_ms = Utc::now().timestamp_millis() - persisted.saved_at_ms;
        if !(0..=MAX_SESSION_AGE_MS).contains(&age_ms) {
            clear_active_session(true);
            return false;
        }
        let cur_ip = self.last_adapter.ipv4.as_deref().unwrap_or("");
        let ip_matches = !cur_ip.is_empty() && cur_ip == persisted.user_ip;
        let ssid_matches = self
            .last_adapter
            .ssid
            .as_deref()
            .map(|s| !s.is_empty() && s == persisted.wifi_ssid)
            .unwrap_or(false);
        if !ip_matches && !ssid_matches && !cur_ip.is_empty() {
            return false;
        }

        let res = {
            let mut g = self.state.write().unwrap();
            let r = self
                .session
                .restore(&persisted.algo_id, persisted.is_dynamic, &mut g);
            if r.is_ok() {
                g.client_id = persisted.client_id;
                g.algo_id = persisted.algo_id;
                g.mac = persisted.mac;
                g.host_name = persisted.host_name;
                g.user_agent = if persisted.user_agent.trim().is_empty() {
                    self.config.user_agent.clone()
                } else {
                    persisted.user_agent
                };
                g.ticket = persisted.ticket;
                g.user_ip = persisted.user_ip;
                g.ac_ip = persisted.ac_ip;
                g.school_id = persisted.school_id;
                g.domain = persisted.domain;
                g.area = persisted.area;
                g.logged = true;
            }
            r
        };
        if res.is_err() {
            self.reset_authorization_session();
            clear_active_session(true);
            return false;
        }
        self.keep_url = persisted.keep_url;
        self.term_url = persisted.term_url;
        self.keep_retry_sec = persisted.keep_retry_sec.max(1);
        self.connected_since_ms = if persisted.connected_since_ms > 0 {
            persisted.connected_since_ms
        } else {
            Utc::now().timestamp_millis()
        };
        self.keep_success_count = persisted.keep_success_count;
        self.last_keep_at_ms = 0; // force immediate KEEP verification on resume
        self.next_keep_trigger = "恢复".to_string();
        true
    }

    fn persist_active_session(&self) {
        let g = self.state.read().unwrap();
        if !g.logged || !self.session.is_initialized || self.keep_url.is_empty() {
            return;
        }
        save_session(&PersistedSession {
            active: true,
            account_hash: sha256_hex_lower(self.config.user.trim().as_bytes()),
            client_id: g.client_id.clone(),
            algo_id: g.algo_id.clone(),
            is_dynamic: self.session.is_dynamic,
            mac: g.mac.clone(),
            host_name: g.host_name.clone(),
            user_agent: g.user_agent.clone(),
            ticket: g.ticket.clone(),
            user_ip: g.user_ip.clone(),
            ac_ip: g.ac_ip.clone(),
            school_id: g.school_id.clone(),
            domain: g.domain.clone(),
            area: g.area.clone(),
            keep_url: self.keep_url.clone(),
            term_url: self.term_url.clone(),
            keep_retry_sec: self.keep_retry_sec,
            last_keep_at_ms: self.last_keep_at_ms,
            connected_since_ms: self.connected_since_ms,
            keep_success_count: self.keep_success_count,
            wifi_ssid: self.last_adapter.ssid.clone().unwrap_or_default(),
            adapter_name: self.last_adapter.adapter_name.clone(),
            saved_at_ms: Utc::now().timestamp_millis(),
            heartbeat_history: self.heartbeat_history.clone(),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn record_heartbeat(
        &mut self,
        seq: u32,
        timestamp_ms: i64,
        success: bool,
        latency_ms: u64,
        next_interval_sec: u32,
        trigger: &str,
        detail: &str,
    ) {
        self.heartbeat_history.push(HeartbeatRecord {
            seq,
            timestamp_ms,
            success,
            latency_ms,
            next_interval_sec,
            trigger: trigger.to_string(),
            detail: detail.to_string(),
        });
        if self.heartbeat_history.len() > MAX_HISTORY {
            let excess = self.heartbeat_history.len() - MAX_HISTORY;
            self.heartbeat_history.drain(0..excess);
        }
    }

    fn account_label(&self) -> String {
        if !self.config.account_label.trim().is_empty() {
            self.config.account_label.clone()
        } else {
            mask_user(&self.config.user)
        }
    }

    fn update_snap(&self, f: impl FnOnce(&mut DialerSnapshot)) {
        if let Ok(mut g) = self.snapshot.write() {
            f(&mut g);
        }
    }
}

pub fn auth_retry_delay_ms(retry_count: u32) -> u64 {
    let clamped = retry_count.max(1);
    let exp = 1u64 << (clamped - 1).min(5);
    (5_000u64 * exp).min(60_000u64)
}

/// Backoff for a link that cannot even reach its gateway (stale DHCP lease).
/// Keeps escalating to 30s so the log does not flood.
pub fn link_unreachable_backoff_sec(count: u32) -> u32 {
    match count {
        0..=1 => 5,
        2 => 10,
        3 => 20,
        _ => 30,
    }
}

fn mask_user(user: &str) -> String {
    let chars: Vec<char> = user.chars().collect();
    if chars.len() <= 4 {
        user.to_string()
    } else {
        let head: String = chars[..3].iter().collect();
        let tail: String = chars[chars.len() - 2..].iter().collect();
        format!("{head}****{tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_unreachable_backoff_escalates_and_caps() {
        assert_eq!(link_unreachable_backoff_sec(1), 5);
        assert_eq!(link_unreachable_backoff_sec(2), 10);
        assert_eq!(link_unreachable_backoff_sec(3), 20);
        assert_eq!(link_unreachable_backoff_sec(4), 30);
        assert_eq!(link_unreachable_backoff_sec(99), 30);
    }
}
