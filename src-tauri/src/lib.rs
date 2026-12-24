pub mod accounts;
pub mod cleaner;
pub mod commands;
pub mod conflict_detector;
pub mod config;
pub mod curseforge;
pub mod discord;
pub mod donations;
pub mod downloader;
pub mod friends;
pub mod gallery;
pub mod gpu;
pub mod heartbeat;
pub mod host;
pub mod installer;
pub mod java;
pub mod launch;
pub mod mcserver;
pub mod modpack_exporter;
pub mod modrinth;
pub mod monitor;
pub mod news;
pub mod saves;
pub mod skinsrv;
pub mod social;
pub mod updater;
pub mod versions;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(launch::GameState::default())
        .manage(social::SocialHandle::default())
        .manage(host::HostHandle(Default::default()))
        .manage(mcserver::ServerState::default())
        .setup(|app| {
            // Сплеш-вікно + головне вікно створюємо програмно, щоб спочатку
            // показати чорний екран з «Запуск лаунчера» замість білого спалаху.
            use tauri::{WebviewUrl, WebviewWindowBuilder};
            // Очистити старий бінарник після оновлення
            updater::cleanup_old_update();
            let cfg = config::load();
            let oled = cfg.oled;
            let oled_q = if oled { "1" } else { "0" };
            let splash_url = format!("splash.html?oled={oled_q}");
            let bg = if oled {
                tauri::utils::config::Color(0, 0, 0, 255)
            } else {
                tauri::utils::config::Color(9, 9, 11, 255)
            };
            let _ = WebviewWindowBuilder::new(app, "splash", WebviewUrl::App(splash_url.into()))
                .title("Voxel Launcher")
                .inner_size(420.0, 220.0)
                .center()
                .decorations(false)
                .background_color(bg)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .focused(false)
                .build();
            let _ = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Voxel Launcher")
                .inner_size(1380.0, 820.0)
                .min_inner_size(1180.0, 700.0)
                .center()
                .decorations(false)
                .background_color(bg)
                .visible(false)
                .build();
            // відновити розмір/стан вікна з минулого запуску (у логічних пікселях, без блокування min_size)
            if let Some(w) = app.get_webview_window("main") {
                if cfg.launcher_maximized {
                    let _ = w.maximize();
                } else if cfg.launcher_width >= 980 && cfg.launcher_height >= 620 {
                    let lw = cfg.launcher_width.clamp(1180, 3840) as f64;
                    let lh = cfg.launcher_height.clamp(700, 2160) as f64;
                    let _ = w.set_size(tauri::Size::Logical(tauri::LogicalSize::new(lw, lh)));
                    let _ = w.center();
                }
            }
            // зберігати розмір/стан вікна при закритті у логічних пікселях (з урахуванням scale_factor)
            if let Some(w) = app.get_webview_window("main") {
                let w2 = w.clone();
                w.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { .. } = event {
                        let mut cfg = config::load();
                        let scale = w2.scale_factor().unwrap_or(1.0);
                        if let Ok(size) = w2.inner_size() {
                            if let Some((lw, lh)) =
                                commands::physical_to_logical_saved_size(size.width, size.height, scale)
                            {
                                cfg.launcher_width = lw;
                                cfg.launcher_height = lh;
                            }
                        }
                        cfg.launcher_maximized = w2.is_maximized().unwrap_or(false);
                        let _ = config::save(&cfg);
                    }
                });
            }
            // Discord Rich Presence (лише якщо увімкнено в налаштуваннях)
            if cfg.drp_enabled {
                discord::init();
                discord::launcher_idle();
            }
            // анонімна телеметрія присутності (heartbeat 45 с)
            heartbeat::spawn(app.handle().clone());
            // живий статус друзів по HWID (heartbeat 20 с + миттєво при старті/виході гри)
            friends::spawn_heartbeat(app.handle().clone());
            // автоочистка за правилами користувача
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                cleaner::auto(&handle);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::java::get_config,
            commands::java::save_config,
            commands::java::scan_versions,
            commands::java::check_java_installation,
            commands::java::java_required_major,
            commands::java::install_java_runtime,
            commands::java::launch_game,
            commands::java::mc_versions,
            commands::java::system_ram_mb,
            commands::java::read_game_log,
            commands::store::list_mods,
            commands::store::toggle_mod,
            commands::store::remove_mod,
            commands::store::modrinth_install,
            commands::store::curseforge_install,
            commands::store::store_search,
            commands::store::store_install,
            commands::store::store_project_details,
            commands::store::store_install_version,
            commands::store::store_list_installed,
            commands::store::store_toggle,
            commands::store::store_remove,
            commands::store::curseforge_categories,
            commands::store::catalog_modpacks,
            commands::store::catalog_modpacks_page,
            commands::store::install_modpack,
            commands::store::import_modpack_file,
            commands::store::cancel_download,
            commands::java::stop_game,
            commands::java::open_folder,
            commands::skins::get_skin_state,
            commands::skins::set_skin_sync,
            commands::skins::import_skin,
            commands::skins::reset_skin,
            commands::skins::skin_library_list,
            commands::skins::skin_library_select,
            commands::skins::skin_library_delete,
            commands::skins::get_cape,
            commands::skins::import_cape,
            commands::skins::reset_cape,
            // екосистема 1.2
            commands::java::list_gpus,
            commands::java::cpu_name,
            commands::java::set_gpu_preference,
            commands::java::cleaner_scan,
            commands::java::cleaner_run,
            commands::java::cleaner_delete_item,
            commands::java::list_worlds,
            commands::java::backup_world,
            commands::java::list_world_backups,
            commands::java::restore_world_backup,
            commands::java::delete_world_backup,
            commands::java::backup_all_worlds,
            commands::java::world_backups_dir,
            commands::java::open_world_backups_folder,
            commands::store::detect_conflicts,
            commands::store::export_modpack,
            commands::store::create_share_code,
            commands::store::import_share_code,
            commands::java::list_screenshots,
            commands::java::read_image_b64,
            commands::java::copy_image_clipboard,
            commands::system::fetch_news,
            commands::system::social_start,
            commands::system::social_stop,
            commands::system::social_send,
            commands::system::host_world_start,
            commands::system::host_world_stop,
            commands::system::parse_invite_code,
            // екосистема 1.3
            commands::system::monitor_resolution,
            commands::system::friend_my_id,
            commands::system::friends_list,
            commands::system::friend_add,
            commands::system::friend_remove,
            commands::system::friend_requests,
            commands::system::friend_respond,
            commands::system::friend_register,
            commands::system::friend_search,
            commands::system::friend_request,
            commands::system::friend_respond_code,
            commands::system::friend_delete_code,
            commands::system::friend_heartbeat_now,
            commands::system::frontend_ready,
            commands::system::get_donations_leaderboard,
            commands::system::build_monobank_pay_url,
            commands::system::open_external_url,
            commands::system::online_count,
            commands::system::relaunch_app,
            commands::system::check_github_update,
            commands::system::install_self_update,
            commands::system::install_nsis_update,
            // екосистема 1.4
            commands::server::server_core_versions,
            commands::server::server_quick_create,
            commands::server::server_list,
            commands::server::server_start,
            commands::server::server_stop,
            commands::server::server_restart,
            commands::server::server_remove,
            commands::server::server_send,
            commands::server::server_running,
            commands::server::server_stats,
            commands::server::server_logs,
            commands::server::server_properties_get,
            commands::server::server_properties_save,
            commands::server::server_list_files,
            commands::server::server_add_file,
            commands::server::server_delete_file,
            commands::server::server_open_folder,
            commands::server::server_local_ip,
            commands::server::server_install_store_item,
            commands::server::server_toggle_file,
            commands::java::apply_hardware_profile,
            commands::java::crash_dedupe_mods,
            commands::java::crash_disable_conflicting_mod,
            // мультиакаунтна авторизація
            commands::skins::accounts_list,
            commands::skins::accounts_add_offline,
            commands::skins::accounts_select,
            commands::skins::accounts_remove,
            commands::skins::auth_elyby_login,
            commands::skins::auth_elyby_refresh,
            commands::skins::auth_microsoft_start,
            commands::skins::auth_microsoft_poll,
            commands::skins::auth_microsoft_cancel,
            commands::skins::auth_microsoft_refresh
        ])
        .build(tauri::generate_context!())
        .expect("помилка запуску Voxel Launcher")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                let srv = app.state::<mcserver::ServerState>();
                mcserver::stop_all(srv.inner());
                let soc = app.state::<social::SocialHandle>();
                social::stop(&soc.0);
                let host_state = app.state::<host::HostHandle>();
                let ports: Vec<u16> = host_state.0.lock().map(|g| g.clone()).unwrap_or_default();
                for p in ports {
                    host::stop(&host_state.0, p);
                }
            }
        });
}

#[cfg(test)]
mod pure_tests {
    use super::commands::{
        chrono_stamp, is_within_allowed_dirs,
        java::{calc_profile_ram, crash_dedupe_mods, mc_uses_boolean_ao, restore_world_backup},
        physical_to_logical_saved_size,
        skins::{valid_skin_lib_id, validate_png_bytes, write_file_atomic, MAX_SKIN_BYTES},
        slug,
        store::content_dir_name,
        utf8_tail, valid_id,
    };
    use std::fs;

    #[test]
    fn slug_normalizes_names() {
        assert_eq!(slug("My Pack"), "my-pack");
        assert_eq!(slug("  Hello-World  "), "hello-world");
        assert_eq!(slug("Пак!!! 1.20"), "1-20", "нелатинські символи та знаки стають тире, крайні тире зрізаються");
        assert_eq!(slug(""), "", "порожній рядок — порожній slug");
        assert_eq!(slug("ABC"), "abc");
    }

    #[test]
    fn valid_id_rejects_path_tricks() {
        assert!(valid_id("normal-id").is_ok());
        assert!(valid_id("a/b").is_err(), "слеш — спроба виходу з теки");
        assert!(valid_id("a\\b").is_err(), "backslash — те саме на Windows");
        assert!(valid_id("a..b").is_err(), "крапки — підйом по дереву");
        assert!(valid_id("").is_err());
    }

    #[test]
    fn chrono_stamp_is_unix_seconds() {
        let s = chrono_stamp();
        let n: u64 = s.parse().unwrap_or(0);
        assert!(n > 1_600_000_000, "штамп має бути поточним unix-часом у секундах ({s})");
    }

    #[test]
    fn content_dir_name_maps_kinds() {
        // типи в однині — саме такими їх шле UI
        for kind in ["mod", "resourcepack", "shader"] {
            assert!(content_dir_name(kind).is_ok());
        }
        assert!(content_dir_name("../etc").is_err());
        assert!(content_dir_name("hax").is_err());
        assert!(content_dir_name("").is_err());
    }

    #[test]
    fn hidpi_physical_to_logical_saved_size() {
        // 100% DPI: 1380×820 лишається 1380×820
        assert_eq!(physical_to_logical_saved_size(1380, 820, 1.0), Some((1380, 820)));
        // 150% DPI: фізичні 2070×1230 → логічні 1380×820 (не розростається!)
        assert_eq!(physical_to_logical_saved_size(2070, 1230, 1.5), Some((1380, 820)));
        // 125% DPI: фізичні 1725×1025 → логічні 1380×820
        assert_eq!(physical_to_logical_saved_size(1725, 1025, 1.25), Some((1380, 820)));
        // Згорнуте/занадто мале вікно відхиляється
        assert_eq!(physical_to_logical_saved_size(400, 300, 1.0), None);
    }

    #[test]
    fn hardware_profile_ram_safe_on_4gb_and_16gb() {
        // На 4 ГБ ПК жоден профіль не забирає 100% RAM (залишається ≥1.5 ГБ для Windows)
        for profile in ["potato", "balance", "ultra"] {
            let (min_mb, max_mb) = calc_profile_ram(profile, 4096).unwrap();
            assert!(min_mb <= max_mb);
            assert!(max_mb <= 2560, "{profile} on 4GB exceeded safe ceiling: {max_mb}");
        }
        // На 16 ГБ ПК профілі масштабуються логічно
        let (_, p16) = calc_profile_ram("potato", 16384).unwrap();
        let (_, b16) = calc_profile_ram("balance", 16384).unwrap();
        let (_, u16) = calc_profile_ram("ultra", 16384).unwrap();
        assert!(p16 <= b16 && b16 <= u16);
        assert!(u16 <= 12288);
    }

    #[test]
    fn mc_boolean_ao_version_detection() {
        assert!(!mc_uses_boolean_ao("1.12.2"));
        assert!(!mc_uses_boolean_ao("1.19.3"));
        assert!(mc_uses_boolean_ao("1.19.4"));
        assert!(mc_uses_boolean_ao("1.20.1"));
        assert!(mc_uses_boolean_ao("1.21.4"));
        assert!(mc_uses_boolean_ao("26.2"));
    }

    #[test]
    fn valid_id_edge_cases() {
        assert!(valid_id("inst-1_abc").is_ok());
        assert!(valid_id(".").is_err());
        assert!(valid_id("..").is_err());
        assert!(valid_id(".hidden").is_err());
        assert!(valid_id("foo.bar").is_err());
    }

    #[test]
    fn is_within_allowed_dirs_blocks_traversal() {
        let root = std::env::temp_dir().join(format!("voxel-allowed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let allowed = root.join("allowed");
        let sub = allowed.join("instances/demo");
        let sibling = root.join("allowed_evil");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&sibling).unwrap();

        let roots = [allowed.clone()];
        assert!(is_within_allowed_dirs(&sub, &roots));
        // неіснуюча вкладена тека всередині дозволеного кореня — ок
        assert!(is_within_allowed_dirs(&allowed.join("new/nested"), &roots));
        // path traversal `..` заборонений
        assert!(!is_within_allowed_dirs(&allowed.join("..").join("allowed_evil"), &roots));
        // сусідня тека зі схожим префіксом заборонена
        assert!(!is_within_allowed_dirs(&sibling, &roots));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn restore_world_backup_rejects_bad_id_and_extension() {
        assert!(restore_world_backup("../evil".into(), "C:\\backup.zip".into()).is_err());
        assert!(restore_world_backup("a/b".into(), "C:\\backup.zip".into()).is_err());
        assert!(restore_world_backup("valid-id".into(), "C:\\backup.tar".into()).is_err());
        assert!(restore_world_backup("valid-id".into(), "C:\\backup.zip.bak".into()).is_err());
    }

    #[test]
    fn validate_png_bytes_checks_sig_size_dims_and_iend() {
        fn make_png(w: u32, h: u32, with_iend: bool) -> Vec<u8> {
            let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
            b.extend_from_slice(&13u32.to_be_bytes());
            b.extend_from_slice(b"IHDR");
            b.extend_from_slice(&w.to_be_bytes());
            b.extend_from_slice(&h.to_be_bytes());
            b.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
            if with_iend {
                b.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]);
            }
            b
        }
        assert!(validate_png_bytes(&make_png(64, 64, true), false).is_ok());
        assert!(validate_png_bytes(&make_png(64, 32, true), false).is_ok());
        assert!(validate_png_bytes(&make_png(64, 32, true), true).is_ok());
        assert!(validate_png_bytes(&make_png(92, 64, true), true).is_ok());
        // не PNG
        assert!(validate_png_bytes(b"not a png file at all", false).is_err());
        // без IEND
        assert!(validate_png_bytes(&make_png(64, 64, false), false).is_err());
        // неправильні розміри
        assert!(validate_png_bytes(&make_png(128, 128, true), false).is_err());
        assert!(validate_png_bytes(&make_png(64, 64, true), true).is_err());
        // перевищення 2 МБ
        let mut huge = make_png(64, 64, true);
        huge.resize(MAX_SKIN_BYTES as usize + 1, 0);
        assert!(validate_png_bytes(&huge, false).is_err());
    }

    #[test]
    fn valid_skin_lib_id_blocks_traversal() {
        assert!(valid_skin_lib_id("abc123def456"));
        assert!(valid_skin_lib_id("skin_1-test"));
        assert!(!valid_skin_lib_id(""));
        assert!(!valid_skin_lib_id("../evil"));
        assert!(!valid_skin_lib_id("a/b"));
        assert!(!valid_skin_lib_id("a\\b"));
    }

    #[test]
    fn write_file_atomic_overwrites_cleanly_without_leftovers() {
        let dir = std::env::temp_dir().join(format!("voxel-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dest = dir.join("skin.png");
        write_file_atomic(&dest, b"first").unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"first");
        write_file_atomic(&dest, b"second").unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"second");
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "не має залишатися .tmp файлів: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_dedupe_mods_rejects_bad_id() {
        assert!(crash_dedupe_mods("../evil".into()).is_err());
        assert!(crash_dedupe_mods("".into()).is_err());
    }

    #[test]
    fn utf8_tail_never_splits_multibyte_chars() {
        assert_eq!(utf8_tail("Привіт".as_bytes(), 100), "Привіт");
        assert_eq!(utf8_tail("Привіт".as_bytes(), 0), "");

        // "Привіт" у UTF-8: кожна кирилична літера = 2 байти (всього 12 байтів).
        // Обрізка до 5 байтів потрапляє посередині літери 'і' → має відступити до межі наступного символу.
        let s = "Привіт".as_bytes();
        let cut = utf8_tail(s, 5);
        assert!(!cut.contains('\u{FFFD}'), "не має бути битих UTF-8 байтів: {cut:?}");
        assert_eq!(cut, "іт");

        // 4-байтовий емодзі "log 🎮 ok"
        let emoji = "log 🎮 ok".as_bytes();
        let cut_e = utf8_tail(emoji, 5);
        assert!(!cut_e.contains('\u{FFFD}'), "не має бути битих UTF-8 байтів: {cut_e:?}");
        assert_eq!(cut_e, " ok");
    }
}
