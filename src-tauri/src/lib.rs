mod audio;
mod brightness;
mod config;
mod daemon;
mod flyout_native;
mod ipc;
mod keyboard;
mod media;
mod theme;
mod ui_app;
mod updater;
mod win_tray;
mod window;

pub fn run() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--ui") {
        let port = find_arg_value(&args, "--ipc-port")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0);
        let token = find_arg_value(&args, "--ipc-token").unwrap_or_default();
        let tab = find_arg_value(&args, "--tab").unwrap_or_else(|| "general".to_string());
        let check_update = args.iter().any(|a| a == "--check-update");
        let just_updated = args.iter().any(|a| a == "--updated");
        ui_app::run_ui(port, token, tab, check_update, just_updated);
        return;
    }

    let post_update = args.iter().any(|a| a == "--post-update");
    daemon::run_daemon(post_update);
}

fn find_arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}
