use crate::{accounts, config, downloader, installer, java, skinsrv, versions};
use md5::{Digest, Md5};
use serde::Serialize;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};

/// Запущена гра: процес + one-shot прапорець «про вихід уже повідомлено».
/// Прапорець гарантує, що подія `game-exit` надійде на фронтенд рівно один раз,
/// навіть якщо сесію завершують одразу два потоки (монітор і watchdog стопу).
pub struct GameSession {
    pub child: Child,
    exit_emitted: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct GameState(pub Mutex<Option<GameSession>>, pub AtomicBool);

#[derive(Serialize, Clone)]
struct Progress {
    stage: &'static str,
    percent: u32,
    message: String,
}
#[derive(Serialize, Clone)]
struct LogLine {
    line: String,
    stream: &'static str,
}
#[derive(Serialize, Clone)]
struct Exit {
    code: Option<i32>,
}

/// Гарантоване, рівно-одноразове повідомлення фронту про вихід гри.
/// Викликається і з потоку-монітора, і зі сторожа стопу — кімната-прапорець
/// усередині сесії не дає продублювати подію `game-exit`.
fn finish_exit(app: &AppHandle, session: Option<GameSession>, code: Option<i32>) {
    // one-shot: якщо хтось уже повідомив про вихід цієї сесії — виходимо мовчки
    if let Some(s) = &session {
        if s.exit_emitted.swap(true, Ordering::SeqCst) {
            return;
        }
    }
    // дати pump-потокам дописати хвіст логу, перш ніж фронтенд його прочитає
    thread::sleep(Duration::from_millis(300));
    crate::discord::launcher_idle();
    crate::friends::set_game_exited();
    let _ = app.emit("game-exit", Exit { code });
}

fn progress(app: &AppHandle, stage: &'static str, percent: u32, message: impl Into<String>) {
    let _ = app.emit("launch-progress", Progress { stage, percent, message: message.into() });
}

/// Пише рядки і у фронтенд (подія game-log), і в `<інстанція>/logs/latest-game.log`.
#[derive(Clone)]
struct Logger {
    app: AppHandle,
    file: Arc<Mutex<Option<fs::File>>>,
}

impl Logger {
    fn new(app: &AppHandle, path: &Path) -> Self {
        if let Some(p) = path.parent() {
            let _ = fs::create_dir_all(p);
        }
        Self { app: app.clone(), file: Arc::new(Mutex::new(fs::File::create(path).ok())) }
    }
    fn emit(&self, stream: &'static str, line: String) {
        if let Ok(mut g) = self.file.lock() {
            if let Some(f) = g.as_mut() {
                let _ = writeln!(f, "{line}");
            }
        }
        if stream == "stdout" {
            crate::friends::on_game_log_line(&line);
        }
        let _ = self.app.emit("game-log", LogLine { line, stream });
    }
    fn info(&self, m: impl Into<String>) {
        self.emit("launcher", m.into());
    }
}

/// Офлайн-UUID так само, як це робить Java (UUID.nameUUIDFromBytes("OfflinePlayer:<name>")).
pub fn offline_uuid(name: &str) -> String {
    let mut h = Md5::new();
    h.update(format!("OfflinePlayer:{name}").as_bytes());
    let mut b: [u8; 16] = h.finalize().into();
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn pump<R: Read + Send + 'static>(logger: Logger, r: R, stream: &'static str) {
    thread::spawn(move || {
        let mut reader = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => logger.emit(stream, String::from_utf8_lossy(&buf).trim_end().to_string()),
            }
        }
    });
}

/// Java під версію гри: свій шлях з налаштувань → знайдена в системі / runtimes → завантаження Adoptium.
fn resolve_java(
    app: &AppHandle,
    logger: &Logger,
    cfg: &config::Config,
    root: &Path,
    required: Option<u32>,
    prog: downloader::Prog,
) -> Result<(String, Option<u32>), String> {
    if !cfg.java_path.trim().is_empty() {
        let p = cfg.java_path.trim().to_string();
        if !Path::new(&p).exists() {
            return Err(format!("Java не знайдено за шляхом: {p}"));
        }
        let info = java::probe(Path::new(&p));
        if let (Some(req), Some(i)) = (required, &info) {
            if i.major < req {
                logger.info(format!("Попередження: потрібна Java {req}+, а вказано Java {}", i.major));
            }
        }
        return Ok((p, info.map(|i| i.major)));
    }
    let list = java::detect_all(root);
    let need = required.unwrap_or(8);
    // Java 8-версії (до 1.17, зокрема Forge) потребують саме Java 8
    let chosen = if need <= 8 {
        list.iter().find(|j| j.major == 8)
    } else {
        java::pick(&list, Some(need))
    };
    if let Some(j) = chosen {
        return Ok((j.path.clone(), Some(j.major)));
    }
    logger.info(format!("Java {need} не знайдено — завантажую"));
    let p = downloader::ensure_java(root, need, prog)?;
    let path_str = p.to_string_lossy().into_owned();
    // Реєструємо завантажену Java у config.json за мажорною версією (не перезаписуючи глобальний java_path)
    let mut updated_cfg = crate::config::load();
    updated_cfg.java_runtimes.insert(need.to_string(), path_str.clone());
    if let Err(e) = crate::config::save(&updated_cfg) {
        logger.info(format!("Попередження: не вдалося зберегти шлях Java {need} у config.json: {e}"));
    }
    // Одразу повідомляємо фронтенд, щоб статус Java оновився без ручного натискання «Знайти»
    let _ = app.emit("java-updated", java::detect_all(root));
    Ok((path_str, Some(need)))
}

/// Гарантує, що для інстанції є тека версії: качає vanilla json, ставить Fabric/Quilt/Forge/NeoForge.
fn ensure_version(
    app: &AppHandle,
    logger: &Logger,
    cfg: &config::Config,
    root: &Path,
    inst: &config::Instance,
    prog: downloader::Prog,
) -> Result<String, String> {
    if let Some(id) = versions::resolve_version(root, inst) {
        return ensure_parent(root, id);
    }
    if !inst.version_id.is_empty() {
        return Err(format!("Не знайдено versions/{0}/{0}.json", inst.version_id));
    }
    prog(3, &format!("Завантажую Minecraft {}", inst.mc_version));
    downloader::ensure_vanilla_json(root, &inst.mc_version)?;
    match inst.loader.as_str() {
        "vanilla" | "" => {}
        "fabric" | "quilt" => {
            logger.info(format!("Встановлюю {} для {}", inst.loader, inst.mc_version));
            installer::install_profile(root, inst)?;
        }
        _ => {
            let vj = versions::load_merged(root, &inst.mc_version)?;
            let (java, _) = resolve_java(app, logger, cfg, root, versions::required_java(&vj), prog)?;
            downloader::ensure_client(root, &vj, &inst.mc_version, prog)?;
            logger.info(format!("Запускаю інсталятор {} для {}", inst.loader, inst.mc_version));
            let log = |l: &str| logger.info(l.to_string());
            installer::install_forge(root, inst, Path::new(&java), &log, prog)?;
        }
    }
    let id = versions::resolve_version(root, inst)
        .ok_or_else(|| format!("Після встановлення не знайдено версію {} {}", inst.loader, inst.mc_version))?;
    ensure_parent(root, id)
}

fn ensure_parent(root: &Path, id: String) -> Result<String, String> {
    if let Some(v) = versions::read_json(&versions::version_json(root, &id)) {
        if let Some(parent) = v["inheritsFrom"].as_str() {
            downloader::ensure_vanilla_json(root, parent)?;
        }
    }
    Ok(id)
}

pub fn start(app: &AppHandle, game: &GameState, instance_id: &str) -> Result<(), String> {
    if game.1.swap(true, Ordering::SeqCst) {
        return Err("Гра вже запускається".into());
    }
    struct LaunchGuard<'a>(&'a AtomicBool);
    impl<'a> Drop for LaunchGuard<'a> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _launch_guard = LaunchGuard(&game.1);

    {
        let mut g = game.0.lock().map_err(|_| "Внутрішня помилка (lock)".to_string())?;
        if let Some(s) = g.as_mut() {
            if matches!(s.child.try_wait(), Ok(None)) {
                return Err("Гру вже запущено".into());
            }
        }
    }

    let cfg = config::load();
    let root = PathBuf::from(&cfg.root_dir);
    let inst = cfg
        .instances
        .iter()
        .find(|i| i.id == instance_id)
        .cloned()
        .ok_or("Інстанцію не знайдено")?;
    let nickname = cfg.active_account.clone();
    if nickname.trim().is_empty() {
        return Err("Не вибрано акаунт".into());
    }

    let game_dir = config::instance_dir(&root, &inst.id);
    for sub in ["mods", "config", "saves", "logs"] {
        fs::create_dir_all(game_dir.join(sub)).map_err(|e| e.to_string())?;
    }
    let logger = Logger::new(app, &game_dir.join("logs").join("latest-game.log"));
    let prog = |p: u32, m: &str| progress(app, "checking", p, m);

    // 1. версія (докачується / ставиться лоадер, якщо її ще немає)
    prog(2, "Перевіряю версію");
    let version = ensure_version(app, &logger, &cfg, &root, &inst, &prog)?;
    let v = versions::load_merged(&root, &version)?;
    let required = versions::required_java(&v);

    // 2. Java
    prog(5, "Шукаю Java");
    let (java_path, java_major) = resolve_java(app, &logger, &cfg, &root, required, &prog)?;
    logger.info(format!("Java: {java_path}"));

    // 3. клієнт, бібліотеки, assets — докачується тільки те, чого бракує
    downloader::ensure_client(&root, &v, &version, &prog)?;
    let natives = versions::version_dir(&root, &version).join("natives");
    let features = versions::features(&cfg);
    for f in downloader::ensure_libraries(&root, &v, &features, &natives, &prog) {
        logger.info(format!("Попередження: {f}"));
    }
    let assets = downloader::ensure_assets(&root, &game_dir, &v, &prog)?;
    if assets.failed > 0 {
        logger.info(format!("Попередження: не вдалося завантажити {} файлів assets ({})", assets.failed, assets.index_id));
    }

    // 4. автентифікація активного акаунта та план запуску
    let mut active_acc = accounts::resolve_active(&cfg);
    match active_acc.account_type {
        accounts::AccountType::Elyby => {
            prog(82, "Перевіряю сесію Ely.by…");
            if downloader::is_online_fast() {
                match accounts::elyby_refresh(&active_acc.id) {
                    Ok(updated) => active_acc = updated,
                    Err(e) if e == "ELYBY_SESSION_EXPIRED" || e == "ELYBY_NO_TOKEN" => {
                        return Err(e);
                    }
                    Err(e) => {
                        logger.info(format!("Попередження Ely.by ({e}) — запуск із кешованим токеном"));
                    }
                }
            }
        }
        accounts::AccountType::Microsoft => {
            prog(82, "Перевіряю сесію Microsoft…");
            if downloader::is_online_fast() {
                match accounts::microsoft_refresh(&active_acc.id) {
                    Ok(updated) => active_acc = updated,
                    Err(e) if e == "MS_NETWORK" && active_acc.access_token.is_some() => {
                        logger.info("Попередження Microsoft (мережа) — запуск із кешованим токеном");
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        accounts::AccountType::Offline => {}
    }

    let auth = resolve_launch_auth(&active_acc);

    let mut last = 0u32;
    let plan = versions::build_plan(
        &root,
        &game_dir,
        &version,
        &v,
        &cfg,
        &auth.username,
        &auth.uuid,
        &auth.access_token,
        auth.user_type,
        java_major,
        &mut |p, m| {
            if p != last {
                last = p;
                progress(app, "checking", p, m);
            }
        },
    )?;
    for w in &plan.warnings {
        logger.info(format!("Попередження: {w}"));
    }
    progress(app, "checking", 90, "Файли перевірено");
    logger.info(format!(
        "Запуск {} ({:?}) · {} · акаунт {} ({})",
        version,
        plan.kind,
        plan.main_class,
        auth.username,
        active_acc.account_type.as_str()
    ));

    // 4.5. JVM-агент залежно від типу акаунта (із захистом від дублів та сторонніх агентів):
    // - offline: локальний skinsrv.rs + authlib-injector
    // - elyby: authlib-injector.jar=https://authserver.ely.by на самому початку JVM-аргументів (без skinsrv)
    // - microsoft: без authlib-injector і без skinsrv
    let mut args = plan.args.clone();
    let agent_arg = match active_acc.account_type {
        accounts::AccountType::Offline => match skinsrv::ensure_started() {
            Some(port) => {
                let jar_res = if let Some(cached) = downloader::find_cached_authlib_injector(&root) {
                    Ok(cached)
                } else {
                    downloader::ensure_authlib_injector(&root, &prog)
                };
                match jar_res {
                    Ok(jar) => Some(format!("-javaagent:{}=http://127.0.0.1:{port}", jar.display())),
                    Err(e) => {
                        logger.info(format!(
                            "ПОМИЛКА: не вдалося завантажити або підключити authlib-injector ({e}) — скін і плащ у грі не відображатимуться"
                        ));
                        None
                    }
                }
            }
            None => {
                logger.info("ПОМИЛКА: не вдалося підняти локальний сервер скінів (skinsrv) — гра стартує без вибраного скіну та плаща");
                None
            }
        },
        accounts::AccountType::Elyby => {
            let jar = downloader::ensure_runtime_authlib_injector(&root, &prog)?;
            Some(format!("-javaagent:{}=https://authserver.ely.by", jar.display()))
        }
        accounts::AccountType::Microsoft => None,
    };
    apply_auth_jvm_args(&mut args, &plan.main_class, &active_acc.account_type, agent_arg.as_deref());

    progress(app, "launching", 95, "Запускаю Java");
    let mut cmd = Command::new(&java_path);
    cmd.args(&args)
        .current_dir(&game_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    java::no_window(&mut cmd);
    // примусовий вибір GPU (env для Java + реєстровий GpuPreference на Windows)
    for (k, v) in crate::gpu::launch_env(&cfg.gpu_mode) {
        cmd.env(k, v);
    }
    if !cfg.gpu_mode.is_empty() && cfg.gpu_mode != "auto" {
        let _ = crate::gpu::set_gpu_preference(&java_path, &cfg.gpu_mode);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Не вдалося запустити Java: {e}"))?;
    if let Some(o) = child.stdout.take() {
        pump(logger.clone(), o, "stdout");
    }
    if let Some(e) = child.stderr.take() {
        pump(logger.clone(), e, "stderr");
    }
    *game.0.lock().map_err(|_| "Внутрішня помилка (lock)".to_string())? = Some(GameSession {
        child,
        exit_emitted: Arc::new(AtomicBool::new(false)),
    });
    progress(app, "running", 100, "Гру запущено");
    crate::friends::set_game_started();

    // Discord Rich Presence: «Грає …»
    if cfg.drp_enabled {
        crate::discord::playing(&inst.name, &inst.mc_version);
    }

    let app2 = app.clone();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(500));
        let state = app2.state::<GameState>();
        let mut guard = match state.0.lock() {
            Ok(g) => g,
            Err(_) => break,
        };
        let status = match guard.as_mut() {
            Some(s) => s.child.try_wait(),
            None => break,
        };
        match status {
            Ok(None) => {}
            Ok(Some(st)) => {
                let session = guard.take();
                drop(guard);
                finish_exit(&app2, session, st.code());
                break;
            }
            Err(_) => {
                let session = guard.take();
                drop(guard);
                finish_exit(&app2, session, None);
                break;
            }
        }
    });
    Ok(())
}

/// Активне завершення процесу гри: спершу вбивається все дерево процесів
/// (Windows: `taskkill /F /T /PID` — разом із дочірніми JVM/хелперами),
/// потім — фолбек `kill()` на прямому дескрипторі.
/// Повертає `true`, якщо процес гарантовано більше не запущений.
pub fn terminate(child: &mut Child) -> bool {
    let pid = child.id();
    let tree_killed = kill_tree(pid);
    let _ = child.kill(); // фолбек: TerminateProcess на прямому дескрипторі
    let exited = matches!(child.try_wait(), Ok(Some(_)));
    if !exited {
        tracing_warn_still_running(pid, tree_killed);
    }
    exited
}

#[cfg(windows)]
fn tracing_warn_still_running(pid: u32, tree_killed: bool) {
    eprintln!("Voxel: процес гри (PID {pid}) не підтвердив завершення (taskkill={tree_killed})");
}
#[cfg(not(windows))]
fn tracing_warn_still_running(_pid: u32, _tree_killed: bool) {}

/// Завершує дерево процесів за PID (Windows): `taskkill /F /T /PID <pid>`.
#[cfg(windows)]
fn kill_tree(pid: u32) -> bool {
    use std::os::windows::process::CommandExt;
    Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
#[cfg(not(windows))]
fn kill_tree(_pid: u32) -> bool {
    false
}

/// Сторож зупинки: страховка після натискання «ЗУПИНИТИ».
/// Якщо потік-монітор уже мертвий (не побачить вихід процесу), сторож сам
/// доводить сесію до завершення, скидає стан лаунчера та надсилає `game-exit`.
fn spawn_stop_watchdog(app: AppHandle, target_flag: Arc<AtomicBool>) {
    thread::spawn(move || {
        // до ~8 с: після taskkill процес гри вмирає майже миттєво
        for _ in 0..16 {
            thread::sleep(Duration::from_millis(500));
            let state = app.state::<GameState>();
            let mut guard = match state.0.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            match guard.as_mut() {
                // None = монітор уже прибрав сесію та сам повідомить про вихід
                None => return,
                Some(s) if !Arc::ptr_eq(&s.exit_emitted, &target_flag) => return,
                Some(s) => match s.child.try_wait() {
                    Ok(Some(st)) => {
                        let session = guard.take();
                        drop(guard);
                        finish_exit(&app, session, st.code());
                        return;
                    }
                    Ok(None) => {}
                    Err(_) => {
                        let session = guard.take();
                        drop(guard);
                        finish_exit(&app, session, None);
                        return;
                    }
                },
            }
        }
        // таймаут: примусово прибираємо саме зупинену сесію, щоб фронтенд не застряг у «running»
        let state = app.state::<GameState>();
        let lock = state.0.lock();
        if let Ok(mut guard) = lock {
            if guard.as_ref().map(|s| Arc::ptr_eq(&s.exit_emitted, &target_flag)).unwrap_or(false) {
                let session = guard.take();
                finish_exit(&app, session, None);
            }
        }
    });
}

/// Підготовлені параметри автентифікації для передачі в Minecraft.
pub struct LaunchAuth {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub user_type: &'static str,
}

/// Формує точні параметри `--username`, `--uuid`, `--accessToken`, `--userType` залежно від типу акаунта:
/// - `offline`: offline UUID, токен `"0"`, `user_type = "legacy"`
/// - `elyby`: 32-символьний hex UUID без дефісів, токен Ely.by, `user_type = "mojang"`
/// - `microsoft`: 32-символьний hex UUID без дефісів, MC access_token, `user_type = "msa"`
pub fn resolve_launch_auth(acc: &accounts::Account) -> LaunchAuth {
    match acc.account_type {
        accounts::AccountType::Offline => LaunchAuth {
            username: acc.username.clone(),
            uuid: offline_uuid(&acc.username),
            access_token: "0".to_string(),
            user_type: "legacy",
        },
        accounts::AccountType::Elyby => LaunchAuth {
            username: acc.username.clone(),
            uuid: accounts::undashed_uuid(&acc.uuid),
            access_token: acc.access_token.clone().unwrap_or_else(|| "0".to_string()),
            user_type: "mojang",
        },
        accounts::AccountType::Microsoft => LaunchAuth {
            username: acc.username.clone(),
            uuid: accounts::undashed_uuid(&acc.uuid),
            access_token: acc.access_token.clone().unwrap_or_else(|| "0".to_string()),
            user_type: "msa",
        },
    }
}

/// Ізолює `-javaagent` залежно від типу акаунта:
/// - спочатку прибирає будь-які існуючі `-javaagent:*authlib-injector*` (захист від дублів і витоку в MSA);
/// - `elyby`: вставляє `-javaagent:<jar>=https://authserver.ely.by` на позицію 0;
/// - `offline`: вставляє `-javaagent:<jar>=http://127.0.0.1:<port>` перед main-класом;
/// - `microsoft`: гарантує повну відсутність `-javaagent` для authlib-injector.
pub fn apply_auth_jvm_args(
    args: &mut Vec<String>,
    main_class: &str,
    account_type: &accounts::AccountType,
    agent_arg: Option<&str>,
) {
    args.retain(|a| !(a.starts_with("-javaagent:") && a.to_lowercase().contains("authlib-injector")));
    match account_type {
        accounts::AccountType::Elyby => {
            if let Some(agent) = agent_arg {
                args.insert(0, agent.to_string());
            }
        }
        accounts::AccountType::Offline => {
            if let Some(agent) = agent_arg {
                insert_before_main(args, main_class, agent);
            }
        }
        accounts::AccountType::Microsoft => {
            // Жодних сторонніх auth-агентів для ліцензійних Microsoft-сесій
        }
    }
}

/// Вставляє javaagent перед main-класом (серед JVM-опцій, як вимагає JVM).
fn insert_before_main(args: &mut Vec<String>, main_class: &str, agent: &str) {
    if let Some(pos) = args.iter().position(|a| a == main_class) {
        args.insert(pos, agent.to_string());
    }
}

pub fn stop(app: &AppHandle, game: &GameState) {
    let target_flag = {
        let mut g = match game.0.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if let Some(s) = g.as_mut() {
            terminate(&mut s.child);
            Some(s.exit_emitted.clone())
        } else {
            None
        }
    };
    if let Some(flag) = target_flag {
        spawn_stop_watchdog(app.clone(), flag);
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_auth_jvm_args, insert_before_main, offline_uuid, resolve_launch_auth, terminate, Command, Stdio};
    use crate::accounts::{Account, AccountType};

    fn make_acc(account_type: AccountType, username: &str, uuid: &str, token: Option<&str>) -> Account {
        Account {
            id: "acc-1".into(),
            account_type,
            username: username.into(),
            uuid: uuid.into(),
            access_token: token.map(String::from),
            refresh_token: None,
            client_token: None,
            expires_at: None,
            skin_url: None,
        }
    }

    #[test]
    fn resolve_launch_auth_matches_all_account_types() {
        let off = resolve_launch_auth(&make_acc(AccountType::Offline, "Steve", "", None));
        assert_eq!(off.username, "Steve");
        assert_eq!(off.uuid, offline_uuid("Steve"));
        assert_eq!(off.access_token, "0");
        assert_eq!(off.user_type, "legacy");

        let ely = resolve_launch_auth(&make_acc(
            AccountType::Elyby,
            "ElyUser",
            "11111111-2222-3333-4444-555555555555",
            Some("ely-tok-123"),
        ));
        assert_eq!(ely.username, "ElyUser");
        assert_eq!(ely.uuid, "11111111222233334444555555555555");
        assert_eq!(ely.uuid.len(), 32);
        assert_eq!(ely.access_token, "ely-tok-123");
        assert_eq!(ely.user_type, "mojang");

        let msa = resolve_launch_auth(&make_acc(
            AccountType::Microsoft,
            "Notch",
            "069a79f4-44e9-4726-a5be-fca90e38aaf5",
            Some("ms-tok-xyz"),
        ));
        assert_eq!(msa.username, "Notch");
        assert_eq!(msa.uuid, "069a79f444e94726a5befca90e38aaf5");
        assert_eq!(msa.uuid.len(), 32);
        assert_eq!(msa.access_token, "ms-tok-xyz");
        assert_eq!(msa.user_type, "msa");
    }

    #[test]
    fn apply_auth_jvm_args_isolates_agents_per_account_type() {
        let main = "net.minecraft.client.main.Main";
        let base = vec![
            "-Xms2048M".into(),
            "-javaagent:C:\\stale\\authlib-injector.jar=http://127.0.0.1:9999".into(),
            "-Xmx4096M".into(),
            main.into(),
            "--username".into(),
            "Player".into(),
        ];

        // 1. Offline: replaces any stale agent and puts skinsrv agent right before mainClass
        let mut off_args = base.clone();
        apply_auth_jvm_args(
            &mut off_args,
            main,
            &AccountType::Offline,
            Some("-javaagent:authlib-injector.jar=http://127.0.0.1:4242"),
        );
        let off_agents: Vec<_> = off_args.iter().filter(|a| a.starts_with("-javaagent:")).collect();
        assert_eq!(off_agents, vec!["-javaagent:authlib-injector.jar=http://127.0.0.1:4242"]);
        let main_idx = off_args.iter().position(|a| a == main).unwrap();
        assert_eq!(off_args[main_idx - 1], "-javaagent:authlib-injector.jar=http://127.0.0.1:4242");

        // 2. Ely.by: exactly ONE -javaagent at index 0 pointing to authserver.ely.by (no skinsrv!)
        let mut ely_args = base.clone();
        apply_auth_jvm_args(
            &mut ely_args,
            main,
            &AccountType::Elyby,
            Some("-javaagent:C:\\Voxeler\\runtime\\authlib-injector.jar=https://authserver.ely.by"),
        );
        let ely_agents: Vec<_> = ely_args.iter().filter(|a| a.starts_with("-javaagent:")).collect();
        assert_eq!(ely_agents.len(), 1);
        assert_eq!(ely_args[0], "-javaagent:C:\\Voxeler\\runtime\\authlib-injector.jar=https://authserver.ely.by");
        assert!(!ely_args.iter().any(|a| a.contains("127.0.0.1")));

        // 3. Microsoft: ZERO authlib-injector -javaagent even if stale one was present in custom jvm_args
        let mut ms_args = base.clone();
        apply_auth_jvm_args(
            &mut ms_args,
            main,
            &AccountType::Microsoft,
            Some("-javaagent:should-never-be-added.jar=http://127.0.0.1:1"),
        );
        assert!(!ms_args.iter().any(|a| a.starts_with("-javaagent:")));
    }

    /// javaagent для скіну має опинитись серед JVM-опцій, перед main-класом,
    /// а ігрові аргументи (після main-класу) — не зсунутись.
    #[test]
    fn skin_agent_goes_before_main_class() {
        let main = "net.minecraft.client.main.Main";
        let mut args = vec![
            "-Xms2048M".into(),
            "-Xmx4096M".into(),
            main.into(),
            "--username".into(),
            "Barbos".into(),
        ];
        insert_before_main(&mut args, main, "-javaagent:authlib-injector-1.2.5.jar=http://127.0.0.1:4242");
        assert_eq!(args[2], "-javaagent:authlib-injector-1.2.5.jar=http://127.0.0.1:4242");
        assert_eq!(args[3], main);
        assert_eq!(args[4], "--username");
        assert_eq!(args[5], "Barbos");
    }

    #[test]
    fn uuid_matches_java() {
        // UUID.nameUUIDFromBytes("OfflinePlayer:Notch".getBytes()) — стабільне значення
        let u = offline_uuid("Notch");
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "3");
        assert_eq!(offline_uuid("Notch"), u);
    }

    /// terminate() завершує прямий дочірній процес.
    #[test]
    #[cfg(windows)]
    fn terminate_kills_direct_child() {
        let mut child = Command::new("cmd")
            .args(["/C", "ping", "-n", "10", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn cmd");
        assert_eq!(child.try_wait().unwrap(), None, "процес має бути живий перед terminate");
        assert!(terminate(&mut child), "після terminate процес має бути мертвий");
        assert!(matches!(child.try_wait(), Ok(Some(_))), "exit-статус має бути зчитаний");
    }

    /// terminate() вбиває не лише cmd.exe, а й його дочірній процес (дерево) —
    /// саме це чинна поведінка «ЗУПИНИТИ» (taskkill /F /T).
    #[test]
    #[cfg(windows)]
    fn terminate_kills_whole_process_tree() {
        // cmd → дочірній ping.exe; вбиваємо cmd, перевіряємо, що дітей не лишилось
        let mut child = Command::new("cmd")
            .args(["/C", "ping", "-n", "10", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn cmd");
        let pid = child.id();
        assert!(terminate(&mut child));
        // жоден процес більше не має батька з цим PID (дерево вимерло)
        let mut sys = sysinfo::System::new();
        sys.refresh_processes();
        let parent_pid = sysinfo::Pid::from_u32(pid);
        let children: Vec<_> = sys
            .processes()
            .values()
            .filter(|p| p.parent() == Some(parent_pid))
            .map(|p| format!("{}({})", p.name(), p.pid()))
            .collect();
        assert!(
            children.is_empty(),
            "дочірні процеси (ping) мають бути завершені разом із деревом, лишились: {children:?}"
        );
    }

    /// Repeated stop не падає: terminate можна викликати двічі (другий раз — no-op).
    #[test]
    #[cfg(windows)]
    fn terminate_is_idempotent() {
        let mut child = Command::new("cmd")
            .args(["/C", "ping", "-n", "10", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn cmd");
        assert!(terminate(&mut child));
        let _ = terminate(&mut child); // не має панікувати; статус уже зчитано
        assert!(matches!(child.try_wait(), Ok(Some(_))));
    }
}
