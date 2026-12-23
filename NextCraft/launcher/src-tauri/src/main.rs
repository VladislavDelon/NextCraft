#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod paths;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_data_dir,
            commands::ensure_data_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NextCraft Launcher");
}
