mod account;
mod codes;
mod commands;
mod covers;
mod db;
mod dlsite;
mod error;
mod export;
pub mod launch;
mod library;
mod login;
mod media;
mod outside;
mod paths;
mod scan;
mod secrets;
mod util;

use tauri::Manager;
// Only release builds register it (see `run`).
#[cfg(debug_assertions)]
use tauri_plugin_single_instance as _;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// The main window stays hidden until the frontend has painted (`app_ready`), at most this long.
const SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_secs(5);

/// Builds the main window from its tauri.conf.json entry: hidden, with the theme's background
/// on the window and the webview, so there's no white flash while the page loads. The
/// frontend shows it (`commands::app_ready`); a fallback shows it anyway after
/// `SHOW_FALLBACK`, so a page that never signals still appears.
fn main_window(app: &tauri::App) -> tauri::Result<()> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .expect("tauri.conf.json defines the main window");
    let window = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?.build()?;
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_FALLBACK);
        if !window.is_visible().unwrap_or(true) {
            eprintln!("[otakubox] the page didn't signal it was ready; showing the window anyway");
            let _ = window.show();
            let _ = window.set_focus();
        }
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    outside::own_registry();
    let builder = tauri::Builder::default();
    // A second copy would have its own request queue, so two requests could reach DLsite at
    // once: show the running one instead. Release builds only, so `tauri dev` can start beside
    // the installed app. Must be the first plugin.
    #[cfg(not(debug_assertions))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }));
    builder
        .plugin(tauri_plugin_dialog::init())
        // Pictures from works' folders, by number, for the lists the page was given.
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, |ctx, request, answer| {
            let (app, window, path) = (ctx.app_handle().clone(), ctx.webview_label().to_owned(), request.uri().path().to_owned());
            std::thread::spawn(move || answer.respond(media::serve(&app, &window, &path)));
        })
        .setup(|app| {
            match paths::resolve_data_dir(app.handle()).and_then(commands::AppState::open) {
                Ok(state) => {
                    // Cached covers are the only local files the webview may load by path.
                    app.asset_protocol_scope().allow_directory(state.covers.dir(), true)?;
                    app.manage(media::Media::start(app.handle(), state.db.clone()));
                    app.manage(state);
                    app.manage(launch::Launcher::default());
                    app.manage(account::Account::default());
                    app.manage(export::Chosen::default());
                    launch::start_tracking(app.handle());
                    if let Err(e) = commands::fetch_pending(app.handle()) {
                        eprintln!("[otakubox] can't resume fetching: {e}");
                    }
                    // The window is created here, after the state exists (`"create": false` in
                    // tauri.conf.json), so the page's first commands always find it.
                    main_window(app)?;
                }
                Err(e) => {
                    // Don't start with a broken library: say so and quit.
                    eprintln!("[otakubox] can't open library: {e}");
                    app.dialog()
                        .message(format!("OtakuBox couldn't open your library.\n\n{e}"))
                        .title("OtakuBox")
                        .kind(MessageDialogKind::Error)
                        .show(|_| std::process::exit(1));
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_ready,
            outside::open_link,
            commands::app_info,
            commands::list_works,
            commands::get_work,
            commands::library_stats,
            commands::list_collections,
            commands::create_collection,
            commands::rename_collection,
            commands::delete_collection,
            commands::put_in_collection,
            commands::preview_codes,
            commands::add_codes,
            commands::remove_work,
            commands::unlink_install,
            commands::set_details,
            commands::pick_custom_cover,
            commands::clear_custom_cover,
            commands::list_roots,
            commands::add_root,
            commands::remove_root,
            commands::scan_roots,
            commands::apply_scan,
            commands::refresh_work,
            commands::refresh_library,
            commands::resume_fetch,
            commands::stop_fetch,
            commands::fetch_status,
            commands::get_settings,
            commands::set_setting,
            export::export_info,
            export::export_library,
            export::choose_import,
            export::apply_import,
            launch::game_info,
            launch::select_install,
            launch::choose_target,
            launch::pick_target,
            launch::save_launch_settings,
            launch::make_executable,
            launch::play,
            launch::run_installer,
            launch::install_rtp,
            launch::running_jobs,
            launch::stop_job,
            launch::open_prefix,
            launch::compat::compat_status,
            launch::compat::list_protons,
            media::audio_info,
            media::track_lengths,
            media::choose_version,
            media::listen,
            media::player_state,
            media::player_do,
            media::watch_video,
            media::open_pdf,
            media::read_text,
            media::file_suggestions,
            media::use_cover,
            media::reading::book_info,
            media::reading::page_sizes,
            media::reading::page_problem,
            media::reading::choose_book_version,
            media::reading::save_page,
            media::reading::save_view,
            media::reading::set_finished,
            media::reading::open_folder,
            media::reading::set_fullscreen,
            account::account_status,
            account::account_log_in,
            account::account_check_login,
            account::account_log_out,
            account::account_sync,
            account::list_purchases,
            account::add_purchases,
        ])
        .build(tauri::generate_context!())
        .expect("error while running OtakuBox")
        .run(|app, event| match event {
            tauri::RunEvent::Exit => {
                if let Some(media) = app.try_state::<media::Media>() {
                    media.player.quit(); // keeps the position
                }
            }
            // Closing OtakuBox closes the login window too, or the app would stay open for it.
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == "main" => login::close(app),
            _ => {}
        });
}
