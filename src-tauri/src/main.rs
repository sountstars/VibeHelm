// 发布版在 Windows 上不弹控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // 钩子桥模式:`vibehelm --hook codex`,被 Codex 当钩子命令调用,转发完就退出,不启动界面
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--hook") {
        let source = args.get(i + 1).map(String::as_str).unwrap_or("codex");
        vibehelm_lib::run_bridge(source);
        return;
    }
    vibehelm_lib::run()
}
