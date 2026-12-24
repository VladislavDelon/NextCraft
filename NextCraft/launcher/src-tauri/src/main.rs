#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod commands;
mod download;
mod installer;
mod instances;
mod java;
mod launch;
mod minecraft;
mod neoforge;
mod paths;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();

    let data_root = paths::data_root().expect("failed to resolve data root");
    let auth_manager =
        auth::AuthManager::with_keyring(auth::resolve_client_id().ok());
    auth_manager.restore();
    tauri::Builder::default()
        .manage(installer::InstallManager::new(data_root.clone()))
        .manage(launch::LaunchManager::new(data_root.clone()))
        .manage(auth_manager)
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_data_dir,
            commands::ensure_data_dir,
            commands::list_instances,
            commands::get_instance,
            commands::create_instance,
            commands::rename_instance,
            commands::duplicate_instance,
            commands::delete_instance,
            commands::update_instance_settings,
            commands::detect_java,
            commands::validate_java_path,
            commands::minecraft_versions,
            commands::minecraft_version_info,
            commands::start_minecraft_install,
            commands::start_neoforge_install,
            commands::neoforge_versions,
            commands::install_status,
            commands::install_status_for_instance,
            commands::cancel_install,
            commands::verify_instance,
            commands::start_java_install,
            commands::auth_status,
            commands::begin_microsoft_login,
            commands::cancel_microsoft_login,
            commands::microsoft_logout,
            commands::open_login_page,
            commands::launch_game,
            commands::game_status,
            commands::stop_game,
            commands::open_game_log,
            commands::game_diagnostics,
            commands::open_instance_folder,
            commands::open_crash_report,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NextCraft Launcher");
}
