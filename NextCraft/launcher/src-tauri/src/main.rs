#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod backups;
mod benchmark;
mod branding;
mod cache;
mod commands;
mod diagnostics;
mod download;
mod extras;
mod fabric;
mod guest;
mod importer;
mod health;
mod installer;
mod instances;
mod java;
mod launch;
mod logging;
mod minecraft;
mod modpacks;
mod modrinth;
mod mods;
mod neoforge;
mod paths;
mod procutil;
mod remote;
mod sessions;
mod system;
mod users;
mod worlds;

fn main() {
    let mut startup_bench = benchmark::Benchmark::new("launcher_startup");

    let data_root = paths::data_root().expect("failed to resolve data root");
    startup_bench.checkpoint("data_root_resolved");

    // Stage L19: unified launcher logging under data/logs/ (5 files,
    // rotation, secret masking) + panic capture into crash.log.
    let log_manager = std::sync::Arc::new(
        logging::LogManager::new(&data_root)
            .or_else(|_| logging::LogManager::new(&std::env::temp_dir()))
            .expect("failed to init logging"),
    );
    startup_bench.checkpoint("logging_initialized");
    logging::install_panic_hook();
    logging::log_event(logging::Level::Info, "app", "launcher starting");

    // Rust tracing events go to backend.log; launcher.log is reserved for
    // high-level app events written through the LogManager.
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_root.join("logs").join("backend.log"))
        .ok();

    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let filter = tracing_subscriber::EnvFilter::from_default_env()
        .add_directive(tracing::Level::INFO.into());
    let registry = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer());
    if let Some(file) = log_file {
        registry
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || -> Box<dyn std::io::Write + Send> {
                        match file.try_clone() {
                            Ok(clone) => Box::new(clone),
                            Err(_) => Box::new(std::io::sink()),
                        }
                    }),
            )
            .init();
    } else {
        registry.init();
    }
    let auth_manager =
        auth::AuthManager::with_keyring(auth::resolve_client_id().ok());
    auth_manager.restore();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(|app| {
            use tauri::Manager;
            // The window-state plugin restores geometry asynchronously; once it
            // has settled, guarantee the window sits on a visible monitor.
            if let Some(window) = app.get_webview_window("main") {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(800));
                    let Ok(pos) = window.outer_position() else { return };
                    let Ok(size) = window.outer_size() else { return };
                    let visible = window
                        .available_monitors()
                        .map(|monitors| {
                            monitors.iter().any(|m| {
                                let area = m.work_area();
                                pos.x < area.position.x + area.size.width as i32
                                    && pos.x + size.width as i32
                                        > area.position.x
                                    && pos.y < area.position.y + area.size.height as i32
                                    && pos.y + size.height as i32 > area.position.y
                            })
                        })
                        .unwrap_or(true);
                    if !visible {
                        let _ = window.center();
                    }
                });
            }
            Ok(())
        })
        .manage(installer::InstallManager::new(data_root.clone()))
        .manage(launch::LaunchManager::new(data_root.clone()))
        .manage(health::HealthManager::new())
        .manage(cache::CacheManager::new())
        .manage(Some(log_manager))
        .manage(auth_manager)
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_data_dir,
            commands::ensure_data_dir,
            commands::legacy_data_info,
            commands::migrate_legacy_data,
            commands::list_instances,
            commands::get_instance,
            commands::create_instance,
            commands::rename_instance,
            commands::duplicate_instance,
            commands::delete_instance,
            commands::update_instance_settings,
            commands::set_active_instance,
            commands::clear_active_instance,
            commands::get_active_instance,
            commands::detect_java,
            commands::validate_java_path,
            commands::remove_java,
            commands::minecraft_versions,
            commands::minecraft_version_info,
            commands::start_minecraft_install,
            commands::start_neoforge_install,
            commands::neoforge_versions,
            commands::start_fabric_install,
            commands::fabric_loader_versions,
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
            commands::modrinth_search,
            commands::modrinth_project,
            commands::modrinth_project_versions,
            commands::start_mod_install,
            commands::start_bulk_mod_install,
            commands::list_instance_mods,
            commands::set_mod_enabled,
            commands::delete_mod,
            commands::open_mods_folder,
            commands::list_modpacks,
            commands::get_modpack,
            commands::create_modpack,
            commands::rename_modpack,
            commands::delete_modpack,
            commands::add_modpack_mod,
            commands::remove_modpack_file,
            commands::import_modpack,
            commands::export_modpack,
            commands::install_modpack,
            commands::create_instance_from_modpack,
            commands::guest_profile,
            commands::set_guest_name,
            commands::list_worlds,
            commands::world_cover,
            commands::rename_world,
            commands::world_backups,
            commands::backup_world,
            commands::restore_world_backup,
            commands::delete_world_backup,
            commands::delete_world,
            commands::create_world,
            commands::open_world_folder,
            commands::game_stats,
            commands::data_usage,
            commands::list_local_users,
            commands::needs_user_setup,
            commands::current_local_user,
            commands::create_local_user,
            commands::login_local_user,
            commands::login_as_guest,
            commands::logout_local_user,
            commands::switch_local_user,
            commands::rename_local_user,
            commands::list_resource_packs,
            commands::search_resource_packs,
            commands::install_resource_pack,
            commands::repair_mods,
            commands::set_player_skin,
            commands::set_cape,
            commands::clear_cape,
            commands::player_cape,
            commands::cape_unlocked,
            commands::unlock_cape,
            commands::friends_list,
            commands::friend_request,
            commands::friend_accept,
            commands::friend_decline,
            commands::friend_remove,
            commands::friend_invite,
            commands::invites_list,
            commands::installed_mod,
            commands::import_into_instance,
            commands::open_url,
            commands::click_sound,
            commands::check_mod_conflicts,
            commands::installed_mod_categories,
            commands::add_resource_pack,
            commands::delete_resource_pack,
            commands::open_resource_packs_folder,
            commands::change_local_password,
            commands::delete_local_user,
            commands::set_skin_model,
            commands::player_skin,
            commands::sync_account,
            commands::read_game_log,
            commands::read_crash_report,
            commands::music_list,
            commands::music_read,
            commands::open_music_folder,
            commands::set_phonk,
            commands::get_phonk,
            commands::delete_account_everywhere,
            commands::system_info,
            commands::recommended_memory_mb,
            commands::mod_catalog_search,
            commands::modpack_catalog_search,
            commands::download_modrinth_modpack,
            commands::modrinth_project_versions_all,
            commands::mod_install_preview,
            commands::run_system_diagnostics,
            commands::check_world,
            commands::save_diagnostics_report,
            commands::get_user_settings,
            commands::set_user_settings,
            commands::set_active_minecraft_version,
            commands::get_active_minecraft_version,
            commands::set_active_instance,
            commands::clear_active_instance,
            commands::get_active_instance,
            commands::start_health_check,
            commands::health_status,
            commands::cancel_health_check,
            commands::list_health_reports,
            commands::get_health_report,
            commands::list_log_files,
            commands::read_launcher_log,
            commands::export_launcher_logs,
            commands::frontend_log_event,
            commands::open_logs_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NextCraft Launcher");

    // Print startup benchmark in debug mode
    #[cfg(debug_assertions)]
    {
        startup_bench.checkpoint("tauri_running");
        startup_bench.print_summary();
    }
}
