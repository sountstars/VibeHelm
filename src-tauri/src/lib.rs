mod bridge;
mod http;
mod hub;
mod installer;
mod phone;
mod server;
mod settings;
mod tray;
mod usage;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;

use crate::hub::{Decision, Hub, Notice, Phase, Snapshot, Source};
use crate::installer::Target;
use crate::phone::{Phone, PhoneServer};
use crate::server::{Shared, Update};
use crate::settings::Settings;

pub use bridge::run as run_bridge;

struct App {
    shared: Shared,
    settings_path: PathBuf,
    /// 钩子服务有没有成功监听;端口被占用时界面要提示
    listen_error: Option<String>,
    scanner: Mutex<usage::Scanner>,
}

fn duration_text(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s} 秒"),
        60..=3599 => format!("{} 分 {} 秒", s / 60, s % 60),
        _ => format!("{} 小时 {} 分", s / 3600, (s % 3600) / 60),
    }
}

fn source_name(s: Source) -> &'static str {
    match s {
        Source::Claude => "Claude",
        Source::Codex => "Codex",
    }
}

/// 按设置决定要不要弹系统通知
fn notify(app: &AppHandle, settings: &Settings, notice: &Notice) {
    let hide = settings.hide_details;
    let (title, body) = match notice {
        Notice::Waiting { project, source, tool, summary, .. } if settings.notify_waiting => {
            (format!("{project} 等你确认"), if hide || summary.is_empty() { format!("{} 想用 {tool}", source_name(*source)) } else { format!("{tool}:{summary}") })
        }
        Notice::Done { project, source, millis, reply, .. } if settings.notify_done && *millis >= u64::from(settings.notify_done_min_secs) * 1000 => {
            let body = match reply {
                Some(r) if !hide => r.clone(),
                _ => format!("{} 用时 {}", source_name(*source), duration_text(*millis)),
            };
            (format!("{project} 干完了 · {}", duration_text(*millis)), body)
        }
        Notice::Failed { project, error, .. } if settings.notify_failed => (format!("{project} 出错了"), error.clone()),
        _ => return,
    };
    let _ = app.notification().builder().title(title).body(body).show();
}

/// 把服务产生的变化推给界面:状态变化合并成 100 毫秒一次,提醒立刻处理
fn pump(app: AppHandle, rx: Receiver<Update>) {
    thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let mut changed = false;
            let handle = |u: Update, changed: &mut bool| match u {
                Update::Changed => *changed = true,
                Update::Notice(n) => {
                    let state = app.state::<App>();
                    notify(&app, &state.shared.settings(), &n);
                    let _ = app.emit("notice", &n);
                }
            };
            handle(first, &mut changed);
            thread::sleep(Duration::from_millis(100));
            while let Ok(u) = rx.try_recv() {
                handle(u, &mut changed);
            }
            if changed {
                let state = app.state::<App>();
                let snap = state.shared.hub().snapshot();
                let working = snap.sessions.iter().filter(|s| s.phase == Phase::Working).count();
                let waiting = snap.sessions.iter().filter(|s| s.phase == Phase::Waiting).count().max(snap.pending.len());
                tray::sync(&app, working, waiting);
                let _ = app.emit("hub", &snap);
            }
        }
    });
}

// ---------- 命令 ----------

#[tauri::command]
fn snapshot(state: State<App>) -> Snapshot {
    state.shared.hub().snapshot()
}

#[tauri::command]
fn decide(state: State<App>, id: u64, decision: String) -> Result<bool, String> {
    let d = Decision::parse(&decision).ok_or("未知的决定")?;
    Ok(state.shared.decide(id, d))
}

/// 一次性处理所有待审批(面板上的「全部允许」)
#[tauri::command]
fn decide_all(state: State<App>, decision: String) -> Result<usize, String> {
    let d = Decision::parse(&decision).ok_or("未知的决定")?;
    let ids: Vec<u64> = state.shared.hub().snapshot().pending.iter().map(|p| p.id).collect();
    Ok(ids.into_iter().filter(|id| state.shared.decide(*id, d)).count())
}

#[tauri::command]
fn clear_sessions(state: State<App>) {
    state.shared.hub().clear();
    (state.shared.emit)(Update::Changed);
}

#[tauri::command]
fn settings_get(state: State<App>) -> Settings {
    state.shared.settings()
}

/// 合并保存设置;手机审批的开关会立刻生效
#[tauri::command]
fn settings_set(app: AppHandle, state: State<App>, patch: Value) -> Result<Settings, String> {
    let mut merged = serde_json::to_value(state.shared.settings()).map_err(|e| e.to_string())?;
    let (Some(target), Some(patch)) = (merged.as_object_mut(), patch.as_object()) else { return Err("设置格式不对".into()) };
    for (k, v) in patch {
        target.insert(k.clone(), v.clone());
    }
    let next: Settings = serde_json::from_value(merged).map_err(|e| format!("设置格式不对:{e}"))?;
    let next = next.normalized();
    next.save(&state.settings_path)?;
    *state.shared.settings.write().unwrap_or_else(|e| e.into_inner()) = next.clone();
    apply_phone(&app, &state, &next);
    let _ = app.emit("settings", &next);
    Ok(next)
}

fn apply_phone(app: &AppHandle, state: &App, s: &Settings) {
    let phone = app.state::<Phone>();
    let mut slot = phone.0.lock().unwrap_or_else(|e| e.into_inner());
    let running_port = slot.as_ref().map(|p| p.port);
    match (s.phone_enabled, running_port) {
        (true, Some(port)) if port == s.phone_port => {}
        (true, _) => {
            *slot = None;
            *slot = PhoneServer::start(state.shared.clone(), s.phone_port).ok();
        }
        (false, _) => *slot = None,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PhoneInfo {
    enabled: bool,
    running: bool,
    url: Option<String>,
    qr: Option<String>,
    error: Option<String>,
}

#[tauri::command]
fn phone_info(app: AppHandle, state: State<App>) -> PhoneInfo {
    let s = state.shared.settings();
    let running = app.state::<Phone>().0.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    let ip = phone::lan_ip();
    let url = ip.map(|ip| format!("http://{ip}:{}/#{}", s.phone_port, s.phone_token));
    let error = match (s.phone_enabled, running, ip) {
        (true, false, _) => Some(format!("端口 {} 被占用,换一个端口试试", s.phone_port)),
        (true, true, None) => Some("没有连上局域网:手机和电脑要在同一个 Wi-Fi".into()),
        _ => None,
    };
    let qr = url.as_deref().filter(|_| s.phone_enabled && running).and_then(|u| phone::qr_svg(u).ok());
    PhoneInfo { enabled: s.phone_enabled, running, url: url.filter(|_| s.phone_enabled), qr, error }
}

/// 换一个手机口令:旧的二维码立刻失效
#[tauri::command]
fn phone_reset_token(app: AppHandle, state: State<App>) -> Result<Settings, String> {
    settings_set(app, state, serde_json::json!({ "phoneToken": settings::random_token() }))
}

#[tauri::command]
fn hook_status(state: State<App>) -> installer::Status {
    let exe = std::env::current_exe().unwrap_or_default();
    let claude = installer::claude_settings_path().unwrap_or_default();
    let codex = installer::codex_hooks_path().unwrap_or_default();
    let codex_installed = installer::installed_at(&codex);
    installer::Status {
        listening: state.listen_error.is_none(),
        port: server::PORT,
        claude_installed: installer::installed_at(&claude),
        claude_path: claude.to_string_lossy().into_owned(),
        codex_installed,
        codex_path: codex.to_string_lossy().into_owned(),
        codex_stale: codex_installed && !installer::codex_path_current(&codex, &exe),
        exe_temporary: installer::exe_is_temporary(&exe),
    }
}

fn target_of(name: &str) -> Result<(Target, PathBuf), String> {
    match name {
        "claude" => Ok((Target::Claude, installer::claude_settings_path().ok_or("找不到用户目录")?)),
        "codex" => Ok((Target::Codex, installer::codex_hooks_path().ok_or("找不到用户目录")?)),
        _ => Err("未知的助手".into()),
    }
}

#[tauri::command]
fn hook_install(target: String) -> Result<(), String> {
    let (t, path) = target_of(&target)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    installer::install_at(&path, t, &exe)
}

#[tauri::command]
fn hook_uninstall(target: String) -> Result<(), String> {
    let (_, path) = target_of(&target)?;
    installer::uninstall_at(&path)
}

#[tauri::command]
async fn usage_report(app: AppHandle, days: u32) -> Result<usage::Report, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<App>();
        let mut scanner = state.scanner.lock().unwrap_or_else(|e| e.into_inner());
        scanner.report(&usage::default_roots(), days.clamp(1, 400), server::now_ms())
    })
    .await
    .map_err(|e| e.to_string())
}

fn decode_base64(s: &str) -> Result<Vec<u8>, String> {
    let s = s.split_once(',').map(|(_, b)| b).unwrap_or(s);
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= val(*c).ok_or("图片数据不对")? << (18 - 6 * i);
        }
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..chunk.len().saturating_sub(1)]);
    }
    Ok(out)
}

/// 战报图片存到「下载」文件夹,重名时加序号,返回完整路径
#[tauri::command]
fn save_image(app: AppHandle, name: String, data: String) -> Result<String, String> {
    let dir = app.path().download_dir().map_err(|e| format!("找不到下载文件夹:{e}"))?;
    let safe: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    let stem = if safe.trim().is_empty() { "VibeHelm".to_string() } else { safe.trim().trim_end_matches(".png").to_string() };
    let mut path = dir.join(format!("{stem}.png"));
    for i in 2.. {
        if !path.exists() {
            break;
        }
        path = dir.join(format!("{stem} ({i}).png"));
    }
    std::fs::write(&path, decode_base64(&data)?).map_err(|e| format!("保存失败:{e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

/// 在访达 / 资源管理器里打开文件夹,或选中文件
#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("路径不存在".into());
    }
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        if p.is_file() {
            c.arg("-R");
        }
        c
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        if p.is_file() {
            c.arg("/select,");
        }
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(&p).spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn show_main(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn quit(app: &AppHandle) {
    // 挂着的审批全部交回终端,别让助手干等
    app.state::<App>().shared.hub().clear();
    app.exit(0);
}

#[tauri::command]
fn open_main(app: AppHandle, page: Option<String>) {
    tray::hide_panel(&app);
    show_main(&app);
    if let Some(page) = page {
        let _ = app.emit_to("main", "navigate", page);
    }
}

#[tauri::command]
fn hide_panel(app: AppHandle) {
    tray::hide_panel(&app);
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    quit(&app);
}

#[tauri::command]
fn app_info(state: State<App>) -> Value {
    serde_json::json!({ "version": env!("CARGO_PKG_VERSION"), "port": server::PORT, "listenError": state.listen_error })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--background"])))
        .manage(Phone::default())
        .invoke_handler(tauri::generate_handler![
            snapshot,
            decide,
            decide_all,
            clear_sessions,
            settings_get,
            settings_set,
            phone_info,
            phone_reset_token,
            hook_status,
            hook_install,
            hook_uninstall,
            usage_report,
            save_image,
            reveal,
            open_main,
            hide_panel,
            quit_app,
            app_info,
        ])
        .setup(|app| {
            let settings_path = app.path().app_data_dir()?.join("settings.json");
            let settings = Settings::load(&settings_path);
            let (tx, rx) = channel();
            let tx = Mutex::new(tx);
            let shared = Shared {
                hub: Arc::new(Mutex::new(Hub::default())),
                settings: Arc::new(RwLock::new(settings.clone())),
                emit: Arc::new(move |u| {
                    let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(u);
                }),
            };
            let listen_error = server::start(shared.clone()).err();
            app.manage(App { shared, settings_path, listen_error, scanner: Mutex::new(usage::Scanner::default()) });
            let state = app.state::<App>();
            apply_phone(app.handle(), &state, &settings);
            pump(app.handle().clone(), rx);
            tray::build(app, show_main, quit)?;
            // 开机自启动时只待在菜单栏,不弹主窗口
            if std::env::args().any(|a| a == "--background") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // 关主窗口只是藏起来,继续在菜单栏盯着
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                let _ = window.hide();
                #[cfg(target_os = "macos")]
                let _ = window.app_handle().set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
            WindowEvent::Focused(false) if window.label() == tray::PANEL => tray::panel_blurred(window.app_handle()),
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("启动指挥台失败");

    app.run(|app, event| match event {
        RunEvent::Exit => app.state::<App>().shared.hub().clear(),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main(app),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_durations() {
        assert_eq!(decode_base64("data:image/png;base64,aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGk=").unwrap(), b"hi");
        assert!(decode_base64("@@@@").is_err());
        assert_eq!(duration_text(59_000), "59 秒");
        assert_eq!(duration_text(125_000), "2 分 5 秒");
        assert_eq!(duration_text(3_660_000), "1 小时 1 分");
    }
}
