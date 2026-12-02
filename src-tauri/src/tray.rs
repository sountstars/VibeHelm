//! 菜单栏(Windows 是任务栏右下角)图标:
//! - 图标随状态变:空闲是一只舵轮,有会话在干活时舵轮带光点,有会话等你确认时带感叹号
//! - macOS 菜单栏上图标右边直接显示「等你确认」的数量
//! - 左键弹出指挥台面板(panel.html),点面板外面自动收起;右键是极简原生菜单

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Rect};

pub const PANEL: &str = "panel";
const GAP: f64 = 6.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mood {
    Idle,
    Busy,
    Waiting,
}

pub struct Tray {
    icon: TrayIcon,
    mood: Mutex<Option<(Mood, usize, usize)>>,
    hidden_at: Mutex<Option<Instant>>,
}

fn icon_for(mood: Mood) -> Option<Image<'static>> {
    let bytes: &[u8] = match mood {
        Mood::Idle => include_bytes!("../icons/tray-idle.png"),
        Mood::Busy => include_bytes!("../icons/tray-busy.png"),
        Mood::Waiting => include_bytes!("../icons/tray-waiting.png"),
    };
    Image::from_bytes(bytes).ok()
}

pub fn mood_of(working: usize, waiting: usize) -> Mood {
    if waiting > 0 {
        Mood::Waiting
    } else if working > 0 {
        Mood::Busy
    } else {
        Mood::Idle
    }
}

pub fn tooltip(working: usize, waiting: usize) -> String {
    match (working, waiting) {
        (0, 0) => "指挥台 · 没有进行中的任务".into(),
        (w, 0) => format!("指挥台 · {w} 个会话在干活"),
        (0, q) => format!("指挥台 · {q} 个请求等你确认"),
        (w, q) => format!("指挥台 · {w} 个在干活,{q} 个等你确认"),
    }
}

/// 面板放在哪:水平对准图标中心;图标在屏幕上半部分就往下弹(macOS 菜单栏),
/// 否则往上弹(Windows 任务栏);最后限制在屏幕内。全部是物理像素
pub fn panel_position(icon: (f64, f64, f64, f64), panel: (f64, f64), screen: (f64, f64, f64, f64), scale: f64) -> (f64, f64) {
    let (ix, iy, iw, ih) = icon;
    let (pw, ph) = panel;
    let (sx, sy, sw, sh) = screen;
    let gap = GAP * scale;
    let x = ix + iw / 2.0 - pw / 2.0;
    let below = iy + ih / 2.0 < sy + sh / 2.0;
    let y = if below { iy + ih + gap } else { iy - ph - gap };
    let clamp = |v: f64, lo: f64, hi: f64| v.max(lo).min(hi.max(lo));
    (clamp(x, sx + gap, sx + sw - pw - gap), clamp(y, sy + gap, sy + sh - ph - gap))
}

pub fn hide_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(PANEL) {
        let _ = w.hide();
    }
}

pub fn panel_blurred(app: &AppHandle) {
    hide_panel(app);
    if let Some(tray) = app.try_state::<Tray>() {
        *tray.hidden_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

fn toggle_panel(app: &AppHandle, rect: Rect) {
    let Some(panel) = app.get_webview_window(PANEL) else { return };
    if panel.is_visible().unwrap_or(false) {
        let _ = panel.hide();
        return;
    }
    // 点图标本身会先让面板失焦收起,紧接着又触发这里:刚收起的就别再弹出来
    if let Some(tray) = app.try_state::<Tray>() {
        if tray.hidden_at.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
            return;
        }
    }
    let scale = panel.scale_factor().unwrap_or(1.0);
    let pos = rect.position.to_physical::<f64>(scale);
    let size = rect.size.to_physical::<f64>(scale);
    let outer = panel.outer_size().map(|s| (f64::from(s.width), f64::from(s.height))).unwrap_or((360.0 * scale, 520.0 * scale));
    let screen = panel.monitor_from_point(pos.x, pos.y).ok().flatten().or_else(|| panel.primary_monitor().ok().flatten()).map(|m| {
        let a = m.work_area();
        (f64::from(a.position.x), f64::from(a.position.y), f64::from(a.size.width), f64::from(a.size.height))
    });
    if let Some(screen) = screen {
        let (x, y) = panel_position((pos.x, pos.y, size.width, size.height), outer, screen, scale);
        let _ = panel.set_position(PhysicalPosition::new(x, y));
    }
    let _ = panel.show();
    let _ = panel.set_focus();
    let _ = app.emit_to(PANEL, "panel-shown", ());
}

pub fn build(app: &tauri::App, on_show: fn(&AppHandle), on_quit: fn(&AppHandle)) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "打开指挥台", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出指挥台", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &sep, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip(tooltip(0, 0))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "show" => on_show(app),
            "quit" => on_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = event {
                toggle_panel(tray.app_handle(), rect);
            }
        });
    if cfg!(target_os = "macos") {
        if let Some(icon) = icon_for(Mood::Idle) {
            builder = builder.icon(icon).icon_as_template(true);
        }
    } else if let Some(icon) = app.default_window_icon() {
        // Windows 任务栏有浅有深,黑白图标可能看不见,用彩色应用图标,状态看悬停提示
        builder = builder.icon(icon.clone());
    }
    let icon = builder.build(app)?;
    app.manage(Tray { icon, mood: Mutex::new(None), hidden_at: Mutex::new(None) });
    Ok(())
}

/// 按会话状态更新图标、数字和悬停提示;没变化就不动
pub fn sync(app: &AppHandle, working: usize, waiting: usize) {
    let Some(tray) = app.try_state::<Tray>() else { return };
    let mood = mood_of(working, waiting);
    let mut last = tray.mood.lock().unwrap_or_else(|e| e.into_inner());
    if *last == Some((mood, working, waiting)) {
        return;
    }
    *last = Some((mood, working, waiting));
    let _ = tray.icon.set_tooltip(Some(tooltip(working, waiting)));
    if cfg!(target_os = "macos") {
        let _ = tray.icon.set_icon(icon_for(mood));
        let _ = tray.icon.set_icon_as_template(true);
        let _ = tray.icon.set_title(if waiting > 0 { Some(waiting.to_string()) } else { None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mood_and_tooltip() {
        assert_eq!(mood_of(0, 0), Mood::Idle);
        assert_eq!(mood_of(2, 0), Mood::Busy);
        assert_eq!(mood_of(2, 1), Mood::Waiting);
        assert_eq!(tooltip(2, 1), "指挥台 · 2 个在干活,1 个等你确认");
        for m in [Mood::Idle, Mood::Busy, Mood::Waiting] {
            assert!(icon_for(m).is_some());
        }
    }

    #[test]
    fn panel_positions() {
        let screen = (0.0, 0.0, 3024.0, 1964.0);
        assert_eq!(panel_position((1980.0, 0.0, 40.0, 48.0), (720.0, 1040.0), screen, 2.0), (2000.0 - 360.0, 60.0));
        let (x, y) = panel_position((3000.0, 1900.0, 24.0, 40.0), (720.0, 1040.0), (0.0, 0.0, 3024.0, 1900.0), 2.0);
        assert_eq!((x, y), (3024.0 - 720.0 - 12.0, 1900.0 - 1040.0 - 12.0));
    }
}
