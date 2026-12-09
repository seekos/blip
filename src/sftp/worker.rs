//! Tokio worker：把 SFTP 网络 I/O 完全隔离在 GPUI 之外。
//!
//! 结构是经典的 actor 模型：
//!
//! ```text
//!   GPUI 主线程                       专用线程 blip-sftp
//!  ┌──────────┐   SftpCommand    ┌────────────────────────────────┐
//!  │ ScpApp   │ ───────────────▶ │ tokio Runtime (multi_thread)   │
//!  │          │ ◀─────────────── │  ├─ 命令循环（串行）            │
//!  └──────────┘   SftpEvent      │  └─ 传输/读目录任务（并发）      │
//!                                └────────────────────────────────┘
//! ```
//!
//! 为什么必须这样：GPUI 主线程没有 Tokio reactor，`tokio::spawn` 在 `render` 或
//! `Context` 里调用会 panic；反过来，Tokio 线程也不能碰 GPUI 的 `Entity`。
//! 两个世界只通过 `flume` channel 通信。

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use log::{debug, error, info, warn};
use tokio::sync::{Notify, Semaphore};

use super::path_lock::{PathLocks, local_key, remote_key};
use super::session::{
    self, ActiveSession, ConnectError, HostKeyChallenge, HostKeyPolicy, TransferPool,
    TransferPoolStatus,
};
use super::transfer;
use super::types::{
    ErrorContext, HostKeyDecision, HostKeyPrompt, RemoteProtocol, SftpCommand, SftpEvent,
    TransferId, TransferOutcome, UploadConflict, UploadDecision,
};

/// 传输任务的取消句柄。
type CancelFlag = Arc<AtomicBool>;

/// 进行中的传输：`TransferId -> 取消标志`。
///
/// 用 `Arc<Mutex<..>>` 是因为传输任务跑在 `tokio::spawn` 出来的独立 future 里，
/// 结束时需要自己把条目摘掉 —— 否则长时间运行的客户端会把这张表越撑越大。
type CancelRegistry = Arc<Mutex<HashMap<TransferId, CancelFlag>>>;

/// 所有上传连接合计的数据流上限：最多四条连接，每条八路。
///
/// 大批单文件传输如果全部直接 `spawn`，会让服务器、SSH channel 和本地文件 I/O
/// 同时争抢资源，看起来像整批卡死。控制并发后，剩余任务仍留在队列中等待。
const MAX_CONCURRENT_UPLOADS: usize = 32;
/// 下载仍共用主 SFTP 会话，保持较保守的并发上限。
const MAX_CONCURRENT_DOWNLOADS: usize = 4;
type TransferSlots = Arc<Semaphore>;

/// 等 UI 决定「续传 / 覆盖 / 跳过」的上传任务。
///
/// 探针已经跑完、决定还没来，所以还没 `spawn` 传输任务；但**取消标志已经登记**，
/// 用户在弹窗还没弹出来（或已经弹出来）时点取消，都能立刻生效。
struct PendingUpload {
    local: PathBuf,
    remote: String,
    total: u64,
    /// `SftpCommand::Upload.resume`：关掉时「断点续传」等价于「从头覆盖」。
    resume: bool,
    /// 收到 `Upload` 指令时就创建好的取消标志，spawn 时直接沿用。
    cancel: CancelFlag,
}

/// 等待用户拍板的上传：`TransferId -> 任务`。
type PendingRegistry = Arc<Mutex<HashMap<TransferId, PendingUpload>>>;

struct PendingHostTrust {
    config: super::types::SessionConfig,
    challenge: HostKeyChallenge,
}

#[derive(Clone)]
struct ReconnectTarget {
    config: super::types::SessionConfig,
    host_key_policy: HostKeyPolicy,
}

#[derive(Clone)]
struct UploadSessionSnapshot {
    generation: u64,
    sftp: Arc<russh_sftp::client::SftpSession>,
    transfer_pool: TransferPool,
}

#[derive(Default)]
struct UploadSessionState {
    generation: u64,
    current: Option<UploadSessionSnapshot>,
}

#[derive(Clone, Default)]
struct UploadSessions {
    state: Arc<Mutex<UploadSessionState>>,
    changed: Arc<Notify>,
    reconnect_requested: Arc<AtomicBool>,
}

impl UploadSessions {
    fn publish(&self, active: &ActiveSession) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.generation = state.generation.wrapping_add(1);
        state.current = Some(UploadSessionSnapshot {
            generation: state.generation,
            sftp: active.sftp.clone(),
            transfer_pool: active.transfer_pool.clone(),
        });
        drop(state);
        self.changed.notify_waiters();
    }

    fn clear(&self) {
        self.reconnect_requested.store(false, Ordering::Relaxed);
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.generation = state.generation.wrapping_add(1);
        state.current = None;
        drop(state);
        self.changed.notify_waiters();
    }

    fn current(&self) -> Option<UploadSessionSnapshot> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .current
            .clone()
    }

    fn is_current(&self, generation: u64) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .current
            .as_ref()
            .is_some_and(|current| current.generation == generation)
    }

    async fn wait_after(
        &self,
        generation: u64,
        cancel: &AtomicBool,
    ) -> Option<UploadSessionSnapshot> {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(current) = self.current()
                && current.generation != generation
            {
                return Some(current);
            }
            let _ = tokio::time::timeout(Duration::from_millis(200), self.changed.notified()).await;
        }
    }

    fn request_reconnect(&self) {
        self.reconnect_requested.store(true, Ordering::Relaxed);
    }

    fn take_reconnect_request(&self) -> bool {
        self.reconnect_requested.swap(false, Ordering::Relaxed)
    }
}

/// 单条指令的最长等待时间。超时后按失败处理，避免界面无限转圈。
const OP_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECTION_HEALTH_INTERVAL: Duration = Duration::from_secs(1);
const RECONNECT_DELAY: Duration = Duration::from_secs(3);

pub struct SftpWorker {
    commands: flume::Sender<SftpCommand>,
    events: flume::Receiver<SftpEvent>,
    _thread: Option<thread::JoinHandle<()>>,
}

impl SftpWorker {
    /// 起一个具名线程，在里面建 Tokio runtime 并跑事件循环。
    ///
    /// 用 `thread::Builder` 而不是裸 `std::thread::spawn`，只是为了给线程起名
    /// （调试器和 Activity Monitor 里能认出来）；两者本质是同一个 API。
    pub fn spawn() -> Self {
        let (command_tx, command_rx) = flume::unbounded::<SftpCommand>();
        let (event_tx, event_rx) = flume::unbounded::<SftpEvent>();

        // 线程起不来时还要用这个 sender 报错，所以先克隆一份。
        let failure_tx = event_tx.clone();
        let spawned = thread::Builder::new()
            .name("blip-sftp".to_string())
            .spawn(move || worker_main(command_rx, event_tx));

        let thread = match spawned {
            Ok(handle) => Some(handle),
            Err(err) => {
                error!("无法启动 SFTP 线程：{err}");
                let _ = failure_tx.send(SftpEvent::error(
                    ErrorContext::Runtime,
                    format!("无法启动网络线程：{err}"),
                ));
                None
            }
        };

        Self {
            commands: command_tx,
            events: event_rx,
            _thread: thread,
        }
    }

    /// 投递指令。worker 已退出时只记日志 —— UI 不该因为网络层消失而 panic。
    pub fn send(&self, command: SftpCommand) {
        if let Err(err) = self.commands.send(command) {
            warn!("SFTP worker 已退出，指令被丢弃：{err}");
        }
    }

    pub fn events(&self) -> &flume::Receiver<SftpEvent> {
        &self.events
    }

    /// 供 UI 里的回调（例如对话框按钮）直接投递指令，而不必持有 `ScpApp`。
    pub fn sender(&self) -> flume::Sender<SftpCommand> {
        self.commands.clone()
    }
}

impl Drop for SftpWorker {
    fn drop(&mut self) {
        // 通知命令循环退出，让 runtime 与 SSH 会话有序关闭。
        let _ = self.commands.send(SftpCommand::Shutdown);
    }
}

// ---------------------------------------------------------------------------
// 线程入口
// ---------------------------------------------------------------------------

fn worker_main(commands: flume::Receiver<SftpCommand>, events: flume::Sender<SftpEvent>) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        // 多条 SSH 连接会并行做加密和网络 I/O，四条 runtime 线程避免互相饿死。
        .worker_threads(4)
        .thread_name("blip-tokio")
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            error!("无法创建 Tokio runtime：{err}");
            let _ = events.send(SftpEvent::error(
                ErrorContext::Runtime,
                format!("无法创建网络运行时：{err}"),
            ));
            return;
        }
    };

    runtime.block_on(run_loop(commands, events));
}

/// 命令循环。串行处理控制类指令，把耗时操作 `tokio::spawn` 出去并发执行。
async fn run_loop(commands: flume::Receiver<SftpCommand>, events: flume::Sender<SftpEvent>) {
    let mut session: Option<ActiveSession> = None;
    let mut reconnect_target: Option<ReconnectTarget> = None;
    let mut next_reconnect = tokio::time::Instant::now();
    let cancels: CancelRegistry = Arc::new(Mutex::new(HashMap::new()));
    let pending: PendingRegistry = Arc::new(Mutex::new(HashMap::new()));
    let path_locks = PathLocks::new();
    let upload_slots = Arc::new(Semaphore::new(MAX_CONCURRENT_UPLOADS));
    let download_slots = Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS));
    // 短文件操作没有 TransferId；连接切换时用这一枚共享标志终止尚未开始/递归中的任务。
    let mut connection_cancel = Arc::new(AtomicBool::new(false));
    let mut pending_host: Option<PendingHostTrust> = None;
    let mut transfer_pool_status: Option<TransferPoolStatus> = None;
    let upload_sessions = UploadSessions::default();
    // 「对后续冲突执行相同操作」的选择，本次连接内有效。
    let mut upload_policy: Option<UploadDecision> = None;

    loop {
        let command =
            match tokio::time::timeout(CONNECTION_HEALTH_INTERVAL, commands.recv_async()).await {
                Ok(Ok(command)) => command,
                Ok(Err(_)) => break,
                Err(_) => {
                    let upload_requested_reconnect = upload_sessions.take_reconnect_request();
                    if session.as_ref().is_some_and(|active| {
                        active.handle.is_closed() || upload_requested_reconnect
                    }) {
                        info!("SFTP 连接已中断，开始自动重连");
                        connection_cancel.store(true, Ordering::Relaxed);
                        upload_sessions.clear();
                        session = None;
                        transfer_pool_status = None;
                        pending_host = None;
                        upload_policy = None;
                        next_reconnect = tokio::time::Instant::now();
                        let _ = events.send(SftpEvent::Reconnecting);
                    }

                    if session.is_none()
                        && pending_host.is_none()
                        && tokio::time::Instant::now() >= next_reconnect
                        && let Some(target) = reconnect_target.clone()
                    {
                        match session::connect(&target.config, target.host_key_policy.clone()).await
                        {
                            Ok(active) => {
                                let home = active.home.clone();
                                let pool_status = active.transfer_pool.status();
                                info!("已自动重连 {}，登录目录 {home}", target.config.endpoint());
                                connection_cancel = Arc::new(AtomicBool::new(false));
                                upload_sessions.publish(&active);
                                session = Some(active);
                                transfer_pool_status = Some(pool_status.clone());
                                let _ = events.send(SftpEvent::Connected {
                                    home,
                                    upload_sources: pool_status.sources,
                                    upload_concurrency: pool_status.max_concurrency,
                                });
                            }
                            Err(ConnectError::HostKey(challenge)) => {
                                let prompt = HostKeyPrompt {
                                    endpoint: challenge.endpoint.clone(),
                                    algorithm: challenge.algorithm.clone(),
                                    fingerprint: challenge.fingerprint.clone(),
                                    changed_line: challenge.changed_line,
                                };
                                reconnect_target = None;
                                pending_host = Some(PendingHostTrust {
                                    config: target.config,
                                    challenge: *challenge,
                                });
                                let _ = events.send(SftpEvent::HostKeyPrompt(prompt));
                            }
                            Err(err) => {
                                warn!("自动重连失败：{err:#}");
                                next_reconnect = tokio::time::Instant::now() + RECONNECT_DELAY;
                            }
                        }
                    }
                    if let Some(active) = session.as_ref() {
                        publish_transfer_pool_status(active, &mut transfer_pool_status, &events);
                    }
                    continue;
                }
            };

        match command {
            // ---------------------------------------------------------------
            // 连接
            // ---------------------------------------------------------------
            SftpCommand::Connect(config) => {
                info!("正在连接 {}", config.endpoint());
                // 旧连接先释放，避免两条 SSH 会话同时挂在服务器上。
                connection_cancel.store(true, Ordering::Relaxed);
                connection_cancel = Arc::new(AtomicBool::new(false));
                cancel_all(&cancels);
                cancel_pending_uploads(&pending, &cancels, &events);
                upload_sessions.clear();
                session = None;
                transfer_pool_status = None;
                reconnect_target = None;
                pending_host = None;
                upload_policy = None;

                if config.protocol == RemoteProtocol::Ftp {
                    if super::ftp::run_session(config, &commands, &events).await {
                        break;
                    }
                    connection_cancel = Arc::new(AtomicBool::new(false));
                    continue;
                }

                match session::connect(&config, HostKeyPolicy::KnownHosts).await {
                    Ok(active) => {
                        let home = active.home.clone();
                        let pool_status = active.transfer_pool.status();
                        info!("已连接 {}，登录目录 {home}", config.endpoint());
                        upload_sessions.publish(&active);
                        session = Some(active);
                        transfer_pool_status = Some(pool_status.clone());
                        reconnect_target = Some(ReconnectTarget {
                            config,
                            host_key_policy: HostKeyPolicy::KnownHosts,
                        });
                        let _ = events.send(SftpEvent::Connected {
                            home,
                            upload_sources: pool_status.sources,
                            upload_concurrency: pool_status.max_concurrency,
                        });
                    }
                    Err(ConnectError::HostKey(challenge)) => {
                        let prompt = HostKeyPrompt {
                            endpoint: challenge.endpoint.clone(),
                            algorithm: challenge.algorithm.clone(),
                            fingerprint: challenge.fingerprint.clone(),
                            changed_line: challenge.changed_line,
                        };
                        pending_host = Some(PendingHostTrust {
                            config,
                            challenge: *challenge,
                        });
                        let _ = events.send(SftpEvent::HostKeyPrompt(prompt));
                    }
                    Err(err) => {
                        error!("连接失败：{err:#}");
                        let _ = events
                            .send(SftpEvent::error(ErrorContext::Connect, format!("{err:#}")));
                    }
                }
            }

            SftpCommand::Disconnect => {
                connection_cancel.store(true, Ordering::Relaxed);
                cancel_all(&cancels);
                cancel_pending_uploads(&pending, &cancels, &events);
                upload_sessions.clear();
                session = None;
                transfer_pool_status = None;
                reconnect_target = None;
                pending_host = None;
                upload_policy = None;
                let _ = events.send(SftpEvent::Disconnected);
            }

            SftpCommand::ResolveHostKey(decision) => {
                let Some(waiting) = pending_host.take() else {
                    debug!("主机密钥决定来晚了，忽略");
                    continue;
                };

                if decision == HostKeyDecision::Reject {
                    let _ = events.send(SftpEvent::error(
                        ErrorContext::Connect,
                        "已取消连接：未信任服务器主机密钥",
                    ));
                    continue;
                }

                if decision == HostKeyDecision::TrustAndSave
                    && let Err(message) = session::remember_host_key(
                        &waiting.config,
                        &waiting.challenge.key,
                        waiting.challenge.changed_line,
                    )
                {
                    let _ = events.send(SftpEvent::error(ErrorContext::Connect, message));
                    continue;
                }

                let host_key_policy = HostKeyPolicy::Exact(waiting.challenge.key);
                match session::connect(&waiting.config, host_key_policy.clone()).await {
                    Ok(active) => {
                        let home = active.home.clone();
                        let pool_status = active.transfer_pool.status();
                        info!("已确认主机密钥，登录目录 {home}");
                        connection_cancel = Arc::new(AtomicBool::new(false));
                        upload_sessions.publish(&active);
                        session = Some(active);
                        transfer_pool_status = Some(pool_status.clone());
                        reconnect_target = Some(ReconnectTarget {
                            config: waiting.config,
                            host_key_policy,
                        });
                        let _ = events.send(SftpEvent::Connected {
                            home,
                            upload_sources: pool_status.sources,
                            upload_concurrency: pool_status.max_concurrency,
                        });
                    }
                    Err(err) => {
                        let _ = events
                            .send(SftpEvent::error(ErrorContext::Connect, format!("{err:#}")));
                    }
                }
            }

            SftpCommand::InstallPublicKey {
                public_key,
                private_key,
            } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::error(
                        ErrorContext::InstallPublicKey,
                        "尚未连接到服务器",
                    ));
                    continue;
                };

                let sftp = active.sftp.clone();
                let home = active.home.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let path_key = remote_key(&session::join_remote(&home, ".ssh/authorized_keys"));
                let operation_cancel = connection_cancel.clone();
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let result = guard("部署公钥", async {
                        transfer::install_public_key(&sftp, &home, &public_key)
                            .await
                            .map_err(|err| format!("{err:#}"))
                    })
                    .await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok(already_present) => {
                            let _ = events.send(SftpEvent::PublicKeyInstalled {
                                private_key,
                                already_present,
                            });
                        }
                        Err(message) => {
                            let _ = events
                                .send(SftpEvent::error(ErrorContext::InstallPublicKey, message));
                        }
                    }
                });
            }

            // ---------------------------------------------------------------
            // 目录
            // ---------------------------------------------------------------
            SftpCommand::ListDir {
                request_id,
                path,
                fallback,
            } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::error(ErrorContext::List, "尚未连接到服务器"));
                    continue;
                };

                let sftp = active.sftp.clone();
                let events = events.clone();
                let operation_cancel = connection_cancel.clone();
                // 读目录可能慢（大目录、高延迟链路），不能卡住命令循环。
                tokio::spawn(async move {
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let result = guard(
                        "读取目录",
                        session::list_dir_or_fallback(&sftp, &path, fallback.as_deref()),
                    )
                    .await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok((listed_path, entries)) => {
                            let _ = events.send(SftpEvent::DirListed {
                                request_id,
                                path: listed_path,
                                entries,
                            });
                        }
                        Err(message) => {
                            let _ = events.send(SftpEvent::error(ErrorContext::List, message));
                        }
                    }
                });
            }

            // ---------------------------------------------------------------
            // 传输
            // ---------------------------------------------------------------
            SftpCommand::Download {
                id,
                remote,
                local,
                total,
                resume,
            } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
                    });
                    continue;
                };

                let sftp = active.sftp.clone();
                let cancel: CancelFlag = Arc::new(AtomicBool::new(false));
                register_cancel(&cancels, id, cancel.clone());

                let registry = cancels.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let slots = download_slots.clone();
                let path_key = local_key(&local);
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    let _slot = match slots.acquire_owned().await {
                        Ok(slot) => slot,
                        Err(_) => {
                            let _ = events.send(SftpEvent::TransferCompleted {
                                id,
                                outcome: TransferOutcome::Failed(
                                    "传输并发控制器已关闭".to_string(),
                                ),
                            });
                            unregister_cancel(&registry, id);
                            return;
                        }
                    };
                    transfer::run_download(sftp, id, remote, local, total, resume, cancel, events)
                        .await;
                    unregister_cancel(&registry, id);
                });
            }

            SftpCommand::Upload {
                id,
                local,
                remote,
                total,
                resume,
            } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
                    });
                    continue;
                };

                // 一收到指令就登记取消标志：探远端、等用户选「续传 / 覆盖」
                // 这两段也可能耗很久（高延迟链路 + 用户走神），期间点取消
                // 必须立刻生效，不能等 spawn 之后。
                let cancel: CancelFlag = Arc::new(AtomicBool::new(false));
                register_cancel(&cancels, id, cancel.clone());

                // 先探远端现状：要不要打扰用户，取决于这里的结果。
                // 两次 stat 都很快（同一个连接上的往返），串行做比让 UI 等更简单。
                let probe = match guard("检查远端文件", async {
                    transfer::probe_upload(&active.sftp, &local, &remote)
                        .await
                        .map_err(|err| format!("{err:#}"))
                })
                .await
                {
                    Ok(probe) => probe,
                    Err(message) => {
                        unregister_cancel(&cancels, id);
                        let _ = events.send(SftpEvent::TransferCompleted {
                            id,
                            outcome: TransferOutcome::Failed(message),
                        });
                        continue;
                    }
                };

                // 探测期间用户可能已经点了取消：既不该弹冲突框，也不该写字节。
                if cancel.load(Ordering::Relaxed) {
                    debug!("上传 {id} 在探测阶段被取消");
                    unregister_cancel(&cancels, id);
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Cancelled,
                    });
                    continue;
                }

                if probe.target_is_dir {
                    unregister_cancel(&cancels, id);
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Failed(format!(
                            "远端同名条目是目录，无法覆盖：{remote}"
                        )),
                    });
                    continue;
                }

                // 远端干干净净 → 直接写，不用打扰用户。
                // 有冲突时先看「对后续冲突」的策略，最后才落到弹窗。
                let decision = if !probe.has_conflict() {
                    UploadDecision::Overwrite
                } else if let Some(policy) = upload_policy {
                    debug!(
                        "上传 {remote} 有冲突，按既定策略「{}」处理",
                        policy.as_str()
                    );
                    policy
                } else {
                    debug!("上传 {remote} 有冲突，等待用户确认");
                    let _ = events.send(SftpEvent::UploadConflict(UploadConflict {
                        id,
                        local_path: local.clone(),
                        remote_path: remote.clone(),
                        local_size: probe.local_size,
                        existing_size: probe.existing_size,
                        filepart_size: probe.filepart_size,
                        checkpoint_present: probe.checkpoint_present,
                    }));
                    match pending.lock() {
                        Ok(mut map) => {
                            map.insert(
                                id,
                                PendingUpload {
                                    local,
                                    remote,
                                    total,
                                    resume,
                                    cancel,
                                },
                            );
                        }
                        Err(_) => {
                            // 等待表坏了就没法接住这次上传：连取消标志一起摘掉，
                            // 免得留一条永远「等待确认」的行。
                            unregister_cancel(&cancels, id);
                            let _ = events.send(SftpEvent::TransferCompleted {
                                id,
                                outcome: TransferOutcome::Failed(
                                    "内部状态异常，无法等待上传确认".to_string(),
                                ),
                            });
                            warn!("等待表被污染，上传 {id} 已放弃");
                        }
                    }
                    continue;
                };

                spawn_upload(
                    id,
                    PendingUpload {
                        local,
                        remote,
                        total,
                        resume,
                        cancel,
                    },
                    decision,
                    &cancels,
                    &events,
                    &path_locks,
                    &upload_slots,
                    upload_sessions.clone(),
                );
            }

            SftpCommand::UploadOverwrite {
                id,
                local,
                remote,
                total,
            } => {
                let Some(_active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
                    });
                    continue;
                };

                let cancel: CancelFlag = Arc::new(AtomicBool::new(false));
                register_cancel(&cancels, id, cancel.clone());
                spawn_upload(
                    id,
                    PendingUpload {
                        local,
                        remote,
                        total,
                        resume: false,
                        cancel,
                    },
                    UploadDecision::Overwrite,
                    &cancels,
                    &events,
                    &path_locks,
                    &upload_slots,
                    upload_sessions.clone(),
                );
            }

            SftpCommand::DownloadDir {
                id,
                remote,
                local,
                on_existing,
            } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
                    });
                    continue;
                };

                debug!(
                    "整目录下载 {remote} → {local:?}，同名文件：{}",
                    on_existing.as_str()
                );

                let cancel: CancelFlag = Arc::new(AtomicBool::new(false));
                register_cancel(&cancels, id, cancel.clone());

                let sftp = active.sftp.clone();
                let registry = cancels.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let slots = download_slots.clone();
                let path_key = local_key(&local);
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    let _slot = match slots.acquire_owned().await {
                        Ok(slot) => slot,
                        Err(_) => {
                            let _ = events.send(SftpEvent::TransferCompleted {
                                id,
                                outcome: TransferOutcome::Failed(
                                    "传输并发控制器已关闭".to_string(),
                                ),
                            });
                            unregister_cancel(&registry, id);
                            return;
                        }
                    };
                    transfer::run_download_dir(
                        sftp,
                        id,
                        remote,
                        local,
                        on_existing,
                        cancel,
                        events,
                    )
                    .await;
                    unregister_cancel(&registry, id);
                });
            }

            SftpCommand::UploadDir {
                id,
                local,
                remote,
                on_existing,
            } => {
                let Some(_active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
                    });
                    continue;
                };

                // 整批一个取消标志：队列里那一行点 ✕ 就停掉整棵树。
                // 也不用等用户确认冲突 —— 策略在指令里就已经定了。
                debug!(
                    "整目录上传 {local:?} → {remote}，同名文件：{}",
                    on_existing.as_str()
                );
                let cancel: CancelFlag = Arc::new(AtomicBool::new(false));
                register_cancel(&cancels, id, cancel.clone());

                let registry = cancels.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let slots = upload_slots.clone();
                let sessions = upload_sessions.clone();
                let path_key = remote_key(&remote);
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    let Some(mut snapshot) = sessions.current() else {
                        let _ = events.send(SftpEvent::TransferCompleted {
                            id,
                            outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
                        });
                        unregister_cancel(&registry, id);
                        return;
                    };
                    let mut resume_interrupted = false;
                    let outcome = loop {
                        let outcome = transfer::upload_dir_attempt(
                            snapshot.sftp.clone(),
                            snapshot.transfer_pool.clone(),
                            slots.clone(),
                            id,
                            local.clone(),
                            remote.clone(),
                            on_existing,
                            resume_interrupted,
                            cancel.clone(),
                            events.clone(),
                        )
                        .await;
                        if cancel.load(Ordering::Relaxed)
                            || matches!(
                                &outcome,
                                TransferOutcome::Completed
                                    | TransferOutcome::Skipped
                                    | TransferOutcome::Cancelled
                            )
                            || (sessions.is_current(snapshot.generation)
                                && snapshot.transfer_pool.has_healthy_lane())
                        {
                            break outcome;
                        }

                        info!("目录上传 {remote} 等待重连后从断点继续");
                        let Some(current) = sessions.wait_after(snapshot.generation, &cancel).await
                        else {
                            break TransferOutcome::Cancelled;
                        };
                        snapshot = current;
                        resume_interrupted = true;
                    };
                    let _ = events.send(SftpEvent::TransferCompleted { id, outcome });
                    unregister_cancel(&registry, id);
                });
            }

            SftpCommand::ResolveUpload {
                id,
                decision,
                apply_to_all,
            } => {
                if apply_to_all {
                    upload_policy = Some(decision);
                    debug!("后续上传冲突统一按「{}」处理", decision.as_str());
                }
                info!(
                    "上传 {id} 的冲突处理：{}（apply_to_all={apply_to_all}）",
                    decision.as_str()
                );

                // 同一批拖进来的多个文件可能都在等决定：apply_to_all 时一起处理。
                let waiting: Vec<(TransferId, PendingUpload)> = match pending.lock() {
                    Ok(mut map) => {
                        if apply_to_all {
                            let mut all: Vec<_> = map.drain().collect();
                            // 按 id 排序，日志和入队顺序才是稳定的。
                            all.sort_by_key(|(task_id, _)| *task_id);
                            all
                        } else {
                            map.remove(&id)
                                .map(|job| vec![(id, job)])
                                .unwrap_or_default()
                        }
                    }
                    Err(_) => {
                        warn!("等待表被污染，忽略上传 {id} 的决定");
                        Vec::new()
                    }
                };

                if waiting.is_empty() {
                    debug!("上传 {id} 的决定来晚了（任务已取消或已处理），忽略");
                    continue;
                }

                let Some(_active) = session.as_ref() else {
                    for (task_id, _) in waiting {
                        unregister_cancel(&cancels, task_id);
                        let _ = events.send(SftpEvent::TransferCompleted {
                            id: task_id,
                            outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
                        });
                    }
                    continue;
                };

                for (task_id, job) in waiting {
                    if job.cancel.load(Ordering::Relaxed) {
                        // 弹窗还开着的时候用户点了行尾的取消。
                        debug!("上传 {task_id} 在确认阶段被取消");
                        unregister_cancel(&cancels, task_id);
                        let _ = events.send(SftpEvent::TransferCompleted {
                            id: task_id,
                            outcome: TransferOutcome::Cancelled,
                        });
                    } else if decision.is_transfer() {
                        spawn_upload(
                            task_id,
                            job,
                            decision,
                            &cancels,
                            &events,
                            &path_locks,
                            &upload_slots,
                            upload_sessions.clone(),
                        );
                    } else {
                        debug!("上传 {task_id} 被用户跳过");
                        unregister_cancel(&cancels, task_id);
                        let _ = events.send(SftpEvent::TransferCompleted {
                            id: task_id,
                            outcome: TransferOutcome::Skipped,
                        });
                    }
                }
            }

            SftpCommand::Cancel(id) => {
                // 还在等用户确认的上传：直接从等待表里摘掉，顺便注销取消标志。
                let parked = pending.lock().ok().and_then(|mut map| map.remove(&id));
                if parked.is_some() {
                    debug!("取消等待确认的上传 {id}");
                    unregister_cancel(&cancels, id);
                    let _ = events.send(SftpEvent::TransferCompleted {
                        id,
                        outcome: TransferOutcome::Cancelled,
                    });
                    continue;
                }

                match cancels.lock() {
                    Ok(map) => match map.get(&id) {
                        Some(flag) => {
                            debug!("取消传输 {id}");
                            flag.store(true, Ordering::Relaxed);
                        }
                        None => debug!("取消一个已结束的传输 {id}，忽略"),
                    },
                    Err(_) => warn!("取消表被污染，忽略取消请求"),
                }
            }

            // ---------------------------------------------------------------
            // 文件操作：短、快、需要保序，直接在当前循环里 await
            // ---------------------------------------------------------------
            SftpCommand::ReadText { path } => {
                let Some(active) = session.as_ref() else {
                    let _ =
                        events.send(SftpEvent::error(ErrorContext::ReadText, "尚未连接到服务器"));
                    continue;
                };
                let sftp = active.sftp.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let path_key = remote_key(&path);
                let operation_cancel = connection_cancel.clone();
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let operation = async {
                        transfer::read_remote_text(&sftp, &path)
                            .await
                            .map_err(|err| format!("{err:#}"))
                    };
                    let result = guard("读取文本文件", operation).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok(content) => {
                            let _ = events.send(SftpEvent::TextLoaded { path, content });
                        }
                        Err(message) => {
                            let _ = events.send(SftpEvent::error(ErrorContext::ReadText, message));
                        }
                    }
                });
            }

            SftpCommand::WriteText { path, content } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::error(
                        ErrorContext::WriteText,
                        "尚未连接到服务器",
                    ));
                    continue;
                };

                let sftp = active.sftp.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let path_key = remote_key(&path);
                let operation_cancel = connection_cancel.clone();
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let result = transfer::write_remote_text(&sftp, &path, &content).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            let _ = events.send(SftpEvent::TextSaved { path });
                        }
                        Err(err) => {
                            let _ = events.send(SftpEvent::error(
                                ErrorContext::WriteText,
                                format!("{err:#}"),
                            ));
                        }
                    }
                });
            }

            SftpCommand::CreateFile { path } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::error(
                        ErrorContext::CreateFile,
                        "尚未连接到服务器",
                    ));
                    continue;
                };

                let sftp = active.sftp.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let path_key = remote_key(&path);
                let operation_cancel = connection_cancel.clone();
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let result = guard("创建文件", session::create_file(&sftp, &path)).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            let _ = events.send(SftpEvent::Notice(format!("已创建文件 {path}")));
                        }
                        Err(message) => {
                            let _ =
                                events.send(SftpEvent::error(ErrorContext::CreateFile, message));
                        }
                    }
                });
            }

            SftpCommand::Mkdir { path } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::error(ErrorContext::Mkdir, "尚未连接到服务器"));
                    continue;
                };

                let sftp = active.sftp.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let path_key = remote_key(&path);
                let operation_cancel = connection_cancel.clone();
                tokio::spawn(async move {
                    let _path_guard = locks.acquire([path_key]).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let result = guard("创建目录", session::create_dir(&sftp, &path)).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            let _ = events.send(SftpEvent::Notice(format!("已创建目录 {path}")));
                        }
                        Err(message) => {
                            let _ = events.send(SftpEvent::error(ErrorContext::Mkdir, message));
                        }
                    }
                });
            }

            SftpCommand::Remove { entries } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::error(ErrorContext::Remove, "尚未连接到服务器"));
                    continue;
                };

                let sftp = active.sftp.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let path_keys: Vec<_> = entries.iter().map(|(path, _)| remote_key(path)).collect();
                let operation_cancel = connection_cancel.clone();
                tokio::spawn(async move {
                    let _path_guard = locks.acquire(path_keys).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let total = entries.len();
                    let mut deleted = 0;
                    let mut removed_entries = 0usize;
                    let mut failures = Vec::new();
                    for (path, is_dir) in entries {
                        match session::remove(&sftp, &path, is_dir, &operation_cancel).await {
                            Ok(removed) => {
                                deleted += 1;
                                removed_entries += removed;
                            }
                            Err(err) => {
                                removed_entries += err.removed;
                                failures.push(err.to_string());
                            }
                        }
                    }

                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }

                    if failures.is_empty() {
                        let message = if deleted == 1 {
                            format!("已删除 1 项（共 {removed_entries} 个文件/目录）")
                        } else {
                            format!("已删除 {deleted} 项（共 {removed_entries} 个文件/目录）")
                        };
                        let _ = events.send(SftpEvent::Notice(message));
                    } else {
                        let preview = failures
                            .iter()
                            .take(2)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("；");
                        let omitted = failures.len().saturating_sub(2);
                        let omitted = if omitted > 0 {
                            format!("；另有 {omitted} 项失败")
                        } else {
                            String::new()
                        };
                        let _ = events.send(SftpEvent::error(
                            ErrorContext::Remove,
                            format!(
                                "删除完成 {deleted}/{total} 项，实际已永久删除 {removed_entries} 个文件/目录；失败 {} 项：{preview}{omitted}",
                                failures.len()
                            ),
                        ));
                    }
                });
            }

            SftpCommand::Rename { from, to } => {
                let Some(active) = session.as_ref() else {
                    let _ = events.send(SftpEvent::error(ErrorContext::Rename, "尚未连接到服务器"));
                    continue;
                };

                let sftp = active.sftp.clone();
                let events = events.clone();
                let locks = path_locks.clone();
                let keys = [remote_key(&from), remote_key(&to)];
                let operation_cancel = connection_cancel.clone();
                tokio::spawn(async move {
                    let _path_guard = locks.acquire(keys).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let result = guard("重命名", session::rename(&sftp, &from, &to)).await;
                    if operation_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            let _ =
                                events.send(SftpEvent::Notice(format!("已重命名 {from} → {to}")));
                        }
                        Err(message) => {
                            let _ = events.send(SftpEvent::error(ErrorContext::Rename, message));
                        }
                    }
                });
            }

            SftpCommand::Shutdown => {
                connection_cancel.store(true, Ordering::Relaxed);
                cancel_all(&cancels);
                cancel_pending_uploads(&pending, &cancels, &events);
                upload_sessions.clear();
                break;
            }
        }
    }

    debug!("SFTP worker 退出");
}

// ---------------------------------------------------------------------------
// 小工具
// ---------------------------------------------------------------------------

fn publish_transfer_pool_status(
    active: &ActiveSession,
    previous: &mut Option<TransferPoolStatus>,
    events: &flume::Sender<SftpEvent>,
) {
    let current = active.transfer_pool.status();
    if previous.as_ref() == Some(&current) {
        return;
    }
    let _ = events.send(SftpEvent::TransferPoolChanged {
        upload_sources: current.sources.clone(),
        upload_concurrency: current.max_concurrency,
    });
    *previous = Some(current);
}

/// 给一次网络操作套上超时：卡住的连接不应该让界面永远转圈。
async fn guard<T>(
    label: &str,
    operation: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    match tokio::time::timeout(OP_TIMEOUT, operation).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "{label}超时：{} 秒内没有响应",
            OP_TIMEOUT.as_secs()
        )),
    }
}

fn register_cancel(registry: &CancelRegistry, id: TransferId, flag: CancelFlag) {
    match registry.lock() {
        Ok(mut map) => {
            map.insert(id, flag);
        }
        Err(_) => warn!("取消表被污染，传输 {id} 将无法取消"),
    }
}

/// 真正把上传任务丢到 runtime 上。
///
/// 取消标志在收到 `Upload` 指令时就已经登记（探测和等确认期间也要能取消），
/// 这里沿用它，**不新建** —— 否则用户在弹窗阶段点的取消会落在旧标志上，
/// 新标志永远是 false，任务照跑。
#[allow(clippy::too_many_arguments)]
fn spawn_upload(
    id: TransferId,
    job: PendingUpload,
    decision: UploadDecision,
    cancels: &CancelRegistry,
    events: &flume::Sender<SftpEvent>,
    path_locks: &Arc<PathLocks>,
    upload_slots: &TransferSlots,
    upload_sessions: UploadSessions,
) {
    // 关掉续传时，「断点续传」等价于「从头覆盖」。
    let decision = if job.resume || decision != UploadDecision::Resume {
        decision
    } else {
        UploadDecision::Overwrite
    };

    let cancel = job.cancel;
    let registry = cancels.clone();
    let events = events.clone();
    let locks = path_locks.clone();
    let slots = upload_slots.clone();
    let path_key = remote_key(&job.remote);
    tokio::spawn(async move {
        let _path_guard = locks.acquire([path_key]).await;
        let _slot = match slots.acquire_owned().await {
            Ok(slot) => slot,
            Err(_) => {
                let _ = events.send(SftpEvent::TransferCompleted {
                    id,
                    outcome: TransferOutcome::Failed("传输并发控制器已关闭".to_string()),
                });
                unregister_cancel(&registry, id);
                return;
            }
        };
        let Some(mut snapshot) = upload_sessions.current() else {
            let _ = events.send(SftpEvent::TransferCompleted {
                id,
                outcome: TransferOutcome::Failed("尚未连接到服务器".to_string()),
            });
            unregister_cancel(&registry, id);
            return;
        };
        let mut next_decision = decision;
        let mut forced_reconnect = false;
        let outcome = loop {
            let lane = snapshot.transfer_pool.acquire().await;
            let sftp = lane.sftp();
            let result = transfer::upload_attempt(
                &sftp,
                id,
                &job.local,
                &job.remote,
                job.total,
                next_decision,
                &cancel,
                &events,
            )
            .await;
            let lane_healthy = lane.is_healthy();
            drop(lane);

            match result {
                Ok(()) => break TransferOutcome::Completed,
                Err(_) if cancel.load(Ordering::Relaxed) => {
                    break TransferOutcome::Cancelled;
                }
                Err(error) if !upload_sessions.is_current(snapshot.generation) || !lane_healthy => {
                    info!("上传 {} 因 {error:#} 等待重连后从断点继续", job.remote);
                    let Some(current) = upload_sessions
                        .wait_after(snapshot.generation, &cancel)
                        .await
                    else {
                        break TransferOutcome::Cancelled;
                    };
                    snapshot = current;
                    next_decision = UploadDecision::Resume;
                }
                Err(error) if transfer::is_retryable_upload_error(&error) && !forced_reconnect => {
                    warn!(
                        "上传 {} 的 SFTP 通道已失效，申请自动重连：{error:#}",
                        job.remote
                    );
                    forced_reconnect = true;
                    upload_sessions.request_reconnect();
                    let Some(current) = upload_sessions
                        .wait_after(snapshot.generation, &cancel)
                        .await
                    else {
                        break TransferOutcome::Cancelled;
                    };
                    snapshot = current;
                    next_decision = UploadDecision::Resume;
                }
                Err(error) => break TransferOutcome::Failed(error.to_string()),
            }
        };
        let _ = events.send(SftpEvent::TransferCompleted { id, outcome });
        unregister_cancel(&registry, id);
    });
}

fn unregister_cancel(registry: &CancelRegistry, id: TransferId) {
    if let Ok(mut map) = registry.lock() {
        map.remove(&id);
    }
}

fn cancel_all(registry: &CancelRegistry) {
    if let Ok(map) = registry.lock() {
        for flag in map.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

fn cancel_pending_uploads(
    registry: &PendingRegistry,
    cancels: &CancelRegistry,
    events: &flume::Sender<SftpEvent>,
) {
    if let Ok(mut map) = registry.lock() {
        for (id, job) in map.drain() {
            job.cancel.store(true, Ordering::Relaxed);
            unregister_cancel(cancels, id);
            let _ = events.send(SftpEvent::TransferCompleted {
                id,
                outcome: TransferOutcome::Cancelled,
            });
        }
    }
}
