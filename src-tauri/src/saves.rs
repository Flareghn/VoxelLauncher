//! Менеджер збережень: сканування світів інстанції (парсинг level.dat),
//! іконки, автоматичні та ручні ZIP-бакапи, відновлення.

use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::read::GzDecoder;
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zip::{read::ZipArchive, write::SimpleFileOptions, ZipWriter};

#[derive(Serialize, Clone)]
pub struct World {
    pub folder: String,
    pub name: String,
    pub last_played: String,
    pub game_mode: String,
    pub version: String,
    pub icon: String, // data:image/png;base64,… або порожньо
    pub size_mb: f64,
}

#[derive(Serialize, Clone)]
pub struct BackupInfo {
    pub file_name: String,
    pub world: String,
    pub path: String,
    pub size_mb: f64,
    pub created: String,
}

// ---------------------------------------------------------------- NBT (level.dat)

/// Мінімальний читеч NBT: витягує LevelName, LastPlayed, GameType, версію.
struct Nbt<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Nbt<'a> {
    fn tag_name(&mut self) -> String {
        if self.pos + 2 > self.data.len() {
            return String::new();
        }
        let len = u16::from_be_bytes([self.data[self.pos], self.data[self.pos + 1]]) as usize;
        self.pos += 2;
        if self.pos + len > self.data.len() {
            return String::new();
        }
        let s = String::from_utf8_lossy(&self.data[self.pos..self.pos + len]).into_owned();
        self.pos += len;
        s
    }
    fn payload(&mut self, ty: u8) -> Option<String> {
        // повертає текстове значення для скалярних типів і пропускає складові
        let rd = |s: &mut Self, n: usize| -> Option<Vec<u8>> {
            if s.pos + n > s.data.len() {
                return None;
            }
            let v = s.data[s.pos..s.pos + n].to_vec();
            s.pos += n;
            Some(v)
        };
        match ty {
            1 => rd(self, 1).map(|b| b[0].to_string()),
            2 => rd(self, 2).map(|b| i16::from_be_bytes([b[0], b[1]]).to_string()),
            3 => rd(self, 4).map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]).to_string()),
            4 => rd(self, 8).map(|b| i64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]).to_string()),
            5 => rd(self, 4).map(|_| String::new()),
            6 => rd(self, 8).map(|_| String::new()),
            7 => {
                let n = rd(self, 4)?;
                let n = u32::from_be_bytes([n[0], n[1], n[2], n[3]]) as usize;
                if n > self.data.len().saturating_sub(self.pos) {
                    return None;
                }
                self.pos = self.pos.checked_add(n)?;
                Some(String::new())
            }
            8 => Some(self.tag_name()),
            9 | 11 | 12 => {
                let (n, elem) = if ty == 9 {
                    let t = rd(self, 1)?;
                    let n = rd(self, 4)?;
                    (u32::from_be_bytes([n[0], n[1], n[2], n[3]]) as usize, t[0])
                } else {
                    let n = rd(self, 4)?;
                    (u32::from_be_bytes([n[0], n[1], n[2], n[3]]) as usize, if ty == 11 { 3 } else { 4 })
                };
                let remaining = self.data.len().saturating_sub(self.pos);
                let min_elem_bytes = match elem {
                    1 => 1,
                    2 => 2,
                    3 | 5 => 4,
                    4 | 6 => 8,
                    8 => 2,
                    _ => 1,
                };
                if n > remaining / min_elem_bytes {
                    return None;
                }
                for _ in 0..n {
                    self.payload(elem)?;
                }
                Some(String::new())
            }
            10 => {
                loop {
                    let t = *self.data.get(self.pos)?;
                    self.pos += 1;
                    if t == 0 {
                        return Some(String::new());
                    }
                    let _name = self.tag_name();
                    self.payload(t)?;
                }
            }
            _ => None,
        }
    }
}

struct LevelDat {
    name: String,
    last_played: i64,
    game_type: i32,
    version: String,
}

fn parse_level_dat(bytes: &[u8]) -> LevelDat {
    let mut name = String::new();
    let mut last = 0i64;
    let mut mode = 0i32;
    let mut ver = String::new();
    let mut gz = GzDecoder::new(bytes);
    let mut raw = Vec::new();
    if gz.read_to_end(&mut raw).is_err() || raw.is_empty() {
        return LevelDat { name, last_played: 0, game_type: 0, version: ver };
    }
    let mut n = Nbt { data: &raw, pos: 0 };
    // корінь: tag_type(10) + name
    n.pos += 1;
    let _root = n.tag_name();
    fn read_fields(
        n: &mut Nbt,
        raw_len: usize,
        name: &mut String,
        last: &mut i64,
        mode: &mut i32,
        ver: &mut String,
    ) {
        while n.pos < raw_len {
            let Some(&t) = n.data.get(n.pos) else { break };
            if t == 0 {
                n.pos += 1;
                break;
            }
            n.pos += 1;
            let fname = n.tag_name();
            match t {
                8 if fname == "LevelName" => {
                    *name = n.payload(t).unwrap_or_default();
                }
                4 if fname == "LastPlayed" => {
                    *last = n.payload(t).unwrap_or_default().parse().unwrap_or(0);
                }
                3 if fname == "GameType" => {
                    *mode = n.payload(t).unwrap_or_default().parse().unwrap_or(0);
                }
                10 if fname == "Data" => {
                    read_fields(n, raw_len, name, last, mode, ver);
                }
                10 if fname == "Version" => {
                    while n.pos < raw_len {
                        let vt = *n.data.get(n.pos).unwrap_or(&0);
                        if vt == 0 {
                            n.pos += 1;
                            break;
                        }
                        n.pos += 1;
                        let vn = n.tag_name();
                        if vt == 8 && vn == "Name" {
                            *ver = n.payload(vt).unwrap_or_default();
                        } else {
                            n.payload(vt);
                        }
                    }
                }
                _ => {
                    n.payload(t);
                }
            }
        }
    }
    read_fields(&mut n, raw.len(), &mut name, &mut last, &mut mode, &mut ver);
    LevelDat { name, last_played: last, game_type: mode, version: ver }
}

// ---------------------------------------------------------------- сканування

pub fn worlds_dir(instance_dir: &Path) -> PathBuf {
    instance_dir.join("saves")
}

pub fn backups_dir(instance_dir: &Path) -> PathBuf {
    instance_dir.join("backups")
}

fn fmt_ts(secs: u64) -> String {
    // UTC-рядок без зовнішніх крейтів
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // проста конвертація epoch-днів у дату (алгоритм Говарда Анта)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02} {h:02}:{m:02}:{s:02}")
}

pub fn list(instance_dir: &Path) -> Vec<World> {
    let dir = worlds_dir(instance_dir);
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if !p.join("level.dat").exists() {
            continue;
        }
        let folder = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let raw = fs::read(p.join("level.dat")).unwrap_or_default();
        let ld = parse_level_dat(&raw);
        let (b, _) = dir_size(&p);
        let icon = fs::read(p.join("icon.png"))
            .map(|i| format!("data:image/png;base64,{}", STANDARD.encode(&i)))
            .unwrap_or_default();
        out.push(World {
            name: if ld.name.is_empty() { folder.clone() } else { ld.name },
            folder,
            last_played: if ld.last_played > 0 { fmt_ts(ld.last_played as u64 / 1000) } else { "—".into() },
            game_mode: match ld.game_type {
                0 => "Виживання".into(),
                1 => "Творчий".into(),
                2 => "Пригодницький".into(),
                3 => "Спостерігач".into(),
                _ => "—".into(),
            },
            version: ld.version,
            icon,
            size_mb: b as f64 / 1_048_576.0,
        });
    }
    out.sort_by(|a, b| b.last_played.cmp(&a.last_played));
    out
}

fn dir_size(p: &Path) -> (u64, u64) {
    let (mut b, mut f) = (0u64, 0u64);
    if let Ok(rd) = fs::read_dir(p) {
        for e in rd.flatten() {
            let q = e.path();
            if q.is_dir() {
                let (b2, f2) = dir_size(&q);
                b += b2;
                f += f2;
            } else if let Ok(md) = e.metadata() {
                b += md.len();
                f += 1;
            }
        }
    }
    (b, f)
}

// ---------------------------------------------------------------- бакапи

fn valid_world_folder(folder: &str) -> Result<(), String> {
    if folder.is_empty()
        || folder == "."
        || folder == ".."
        || folder.contains('/')
        || folder.contains('\\')
        || folder.contains("..")
    {
        return Err(format!("Некоректна назва теки світу: «{folder}»"));
    }
    Ok(())
}

/// ZIP папки світу у backups/. Повертає шлях архіву.
pub fn backup_world(instance_dir: &Path, folder: &str) -> Result<String, String> {
    valid_world_folder(folder)?;
    let src = worlds_dir(instance_dir).join(folder);
    if !src.exists() {
        return Err(format!("Світ «{folder}» не знайдено"));
    }
    let dir = backups_dir(instance_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let ts = now.as_secs();
    let millis = now.subsec_millis();
    let stamp = fmt_ts(ts).replace([':', ' '], "-");
    // Мілісекунди в імені: два бакапи в межах однієї секунди більше не перезаписують одне одного.
    let mut out_path = dir.join(format!("{folder}-{stamp}-{millis:03}.zip"));
    // Додатковий захист від колізії в межах однієї мілісекунди.
    let mut extra = 1;
    while out_path.exists() {
        out_path = dir.join(format!("{folder}-{stamp}-{millis:03}-{extra}.zip"));
        extra += 1;
    }
    zip_dir(&src, &out_path).map_err(|e| format!("Не вдалося стиснути світ: {e}"))?;
    Ok(out_path.to_string_lossy().into_owned())
}

/// Тихий бакап усіх світів (викликається перед зміною набору модів). Тримає максимум 3 авто-бакапи на світ.
pub fn backup_all(instance_dir: &Path) -> usize {
    let mut n = 0;
    for w in list(instance_dir) {
        if backup_world(instance_dir, &w.folder).is_ok() {
            n += 1;
            prune_backups(instance_dir, &w.folder, 3);
        }
    }
    n
}

fn prune_backups(instance_dir: &Path, world: &str, keep: usize) {
    let dir = backups_dir(instance_dir);
    let Ok(rd) = fs::read_dir(&dir) else { return };
    let prefix = format!("{world}-");
    let mut mine: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH)))
        .filter(|(p, _)| {
            p.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.starts_with(&prefix) && s.ends_with(".zip"))
                .unwrap_or(false)
        })
        .map(|(p, t)| (t, p))
        .collect();
    mine.sort();
    while mine.len() > keep {
        let (_, p) = mine.remove(0);
        let _ = fs::remove_file(p);
    }
}

/// Витягує назву теки світу з імені архіву `{folder}-YYYY-MM-DD-HH-MM-SS-mmm[-extra].zip`.
fn world_name_from_backup(file_name: &str) -> String {
    let stem = file_name.strip_suffix(".zip").unwrap_or(file_name);
    let parts: Vec<&str> = stem.split('-').collect();
    let is_digits = |s: &str, len: usize| s.len() == len && s.bytes().all(|b| b.is_ascii_digit());
    let matches_stamp = |p: &[&str]| -> bool {
        p.len() >= 7
            && is_digits(p[0], 4)
            && is_digits(p[1], 2)
            && is_digits(p[2], 2)
            && is_digits(p[3], 2)
            && is_digits(p[4], 2)
            && is_digits(p[5], 2)
            && is_digits(p[6], 3)
    };
    if parts.len() > 7 && matches_stamp(&parts[parts.len() - 7..]) {
        return parts[..parts.len() - 7].join("-");
    }
    if parts.len() > 8
        && parts[parts.len() - 1].bytes().all(|b| b.is_ascii_digit())
        && matches_stamp(&parts[parts.len() - 8..parts.len() - 1])
    {
        return parts[..parts.len() - 8].join("-");
    }
    stem.rsplit_once('-').map(|(w, _)| w.to_string()).unwrap_or_else(|| stem.to_string())
}

pub fn list_backups(instance_dir: &Path) -> Vec<BackupInfo> {
    let dir = backups_dir(instance_dir);
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("zip") {
            continue;
        }
        let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let world = world_name_from_backup(&name);
        let md = match e.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let created = md.modified().unwrap_or(UNIX_EPOCH).duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        out.push(BackupInfo {
            file_name: name,
            world,
            path: p.to_string_lossy().into_owned(),
            size_mb: md.len() as f64 / 1_048_576.0,
            created: fmt_ts(created),
        });
    }
    out.sort_by(|a, b| b.created.cmp(&a.created));
    out
}

pub fn restore(instance_dir: &Path, zip_path: &str) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut arch = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    // визначити світ: корінь архіву — level.dat у першій теці
    let mut world = String::new();
    for i in 0..arch.len() {
        if let Ok(f) = arch.by_index(i) {
            let Some(enclosed) = f.enclosed_name() else { continue };
            if enclosed.file_name().and_then(|s| s.to_str()) == Some("level.dat") {
                if let Some(first) = enclosed.components().next() {
                    world = first.as_os_str().to_string_lossy().into_owned();
                    break;
                }
            }
        }
    }
    if world.is_empty() || valid_world_folder(&world).is_err() {
        return Err("В архіві не знайдено коректний level.dat".into());
    }
    let dest = worlds_dir(instance_dir).join(&world);
    if dest.exists() {
        // запобіжний бакап перед відновленням
        backup_world(instance_dir, &world)?;
        fs::remove_dir_all(&dest).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    for i in 0..arch.len() {
        let mut f = arch.by_index(i).map_err(|e| e.to_string())?;
        let Some(enclosed) = f.enclosed_name().map(|p| p.to_path_buf()) else { continue };
        let Ok(sub) = enclosed.strip_prefix(&world) else { continue };
        if sub.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(sub);
        if f.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        } else {
            if let Some(par) = out.parent() {
                fs::create_dir_all(par).map_err(|e| e.to_string())?;
            }
            let mut of = File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut f, &mut of).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn zip_dir(src: &Path, out_zip: &Path) -> Result<(), String> {
    let file = File::create(out_zip).map_err(|e| e.to_string())?;
    let mut w = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                let rel = p
                    .strip_prefix(src)
                    .map(|s| s.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    w.start_file(format!("{}/{rel}", src.file_name().and_then(|s| s.to_str()).unwrap_or("world")), opts)
                        .map_err(|e| e.to_string())?;
                    let bytes = fs::read(&p).map_err(|e| e.to_string())?;
                    std::io::copy(&mut bytes.as_slice(), &mut w).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    w.finish().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use std::io::Write;

    // ------------------------- fmt_ts (epoch → "YYYY-MM-DD HH:MM:SS")

    #[test]
    fn fmt_ts_epoch_is_1970() {
        assert_eq!(fmt_ts(0), "1970-01-01 00:00:00");
    }

    #[test]
    fn fmt_ts_known_dates() {
        // 2024-02-29 12:34:56 UTC (високосний день)
        assert_eq!(fmt_ts(1_709_210_096), "2024-02-29 12:34:56");
        // 2026-10-13 04:40:00 UTC
        assert_eq!(fmt_ts(1_791_866_400), "2026-10-13 04:40:00");
        // 2000-01-01 00:00:00 UTC
        assert_eq!(fmt_ts(946_684_800), "2000-01-01 00:00:00");
    }

    #[test]
    fn fmt_ts_day_rollover() {
        assert_eq!(fmt_ts(86_399), "1970-01-01 23:59:59");
        assert_eq!(fmt_ts(86_400), "1970-01-02 00:00:00");
        // кінець року
        assert_eq!(fmt_ts(31_535_999), "1970-12-31 23:59:59");
        assert_eq!(fmt_ts(31_536_000), "1971-01-01 00:00:00");
    }

    // ------------------------- parse_level_dat (NBT через gzip)

    fn str_tag(ty: u8, name: &str, val: &str) -> Vec<u8> {
        let mut v = vec![ty];
        v.extend((name.len() as u16).to_be_bytes());
        v.extend(name.as_bytes());
        if ty == 8 {
            v.extend((val.len() as u16).to_be_bytes());
            v.extend(val.as_bytes());
        }
        v
    }

    fn gzipped(raw: &[u8]) -> Vec<u8> {
        let mut e = GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(raw).unwrap();
        e.finish().unwrap()
    }

    /// Штучний level.dat: LevelName, LastPlayed, GameType, Version/Name.
    fn fake_level_dat() -> Vec<u8> {
        let mut raw = vec![0x0A, 0x00, 0x00]; // корінь TAG_Compound, порожнє ім'я
        raw.extend(str_tag(8, "LevelName", "Мій світ"));
        raw.extend({
            let mut v = vec![4];
            v.extend(("LastPlayed".len() as u16).to_be_bytes());
            v.extend("LastPlayed".as_bytes());
            v.extend(1_700_000_000_000i64.to_be_bytes());
            v
        });
        raw.extend({
            let mut v = vec![3];
            v.extend(("GameType".len() as u16).to_be_bytes());
            v.extend("GameType".as_bytes());
            v.extend(1i32.to_be_bytes());
            v
        });
        // вкладений Compound "Version" { Name: "1.20.1" }
        raw.push(10);
        raw.extend(("Version".len() as u16).to_be_bytes());
        raw.extend("Version".as_bytes());
        raw.extend(str_tag(8, "Name", "1.20.1"));
        raw.push(0x00); // кінець Version
        raw.push(0x00); // кінець кореня
        gzipped(&raw)
    }

    #[test]
    fn parse_level_dat_extracts_fields() {
        let ld = parse_level_dat(&fake_level_dat());
        assert_eq!(ld.name, "Мій світ");
        assert_eq!(ld.last_played, 1_700_000_000_000);
        assert_eq!(ld.game_type, 1);
        assert_eq!(ld.version, "1.20.1");
    }

    #[test]
    fn parse_level_dat_garbage_is_safe() {
        // не-gzip, нульові байти — не має панікувати
        let ld = parse_level_dat(&[0u8; 16]);
        assert_eq!(ld.name, "");
        assert_eq!(ld.last_played, 0);
        // порожній масив
        let ld2 = parse_level_dat(&[]);
        assert_eq!(ld2.name, "");
    }

    // ------------------------- список світів

    #[test]
    fn list_finds_worlds_and_fills_fields() {
        let root = std::env::temp_dir().join(format!("voxel-saves-list-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let inst = root.join("inst");
        let wdir = inst.join("saves/world1");
        fs::create_dir_all(&wdir).unwrap();
        fs::write(wdir.join("level.dat"), fake_level_dat()).unwrap();
        let worlds = list(&inst);
        assert_eq!(worlds.len(), 1);
        let w = &worlds[0];
        assert_eq!(w.name, "Мій світ");
        assert_eq!(w.folder, "world1");
        assert_eq!(w.game_mode, "Творчий"); // GameType = 1
        assert_eq!(w.version, "1.20.1");
        assert!(w.icon.is_empty(), "без icon.png іконки немає");
        // тека без level.dat ігнорується
        fs::create_dir_all(inst.join("saves/empty")).unwrap();
        assert_eq!(list(&inst).len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    // ------------------------- бакап → відновлення (round-trip)

    #[test]
    fn backup_then_restore_round_trip() {
        let root = std::env::temp_dir().join(format!("voxel-saves-rt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let inst = root.join("inst");
        let wdir = inst.join("saves/world1");
        fs::create_dir_all(&wdir).unwrap();
        fs::write(wdir.join("level.dat"), fake_level_dat()).unwrap();
        fs::create_dir_all(wdir.join("region")).unwrap();
        fs::write(wdir.join("region/r.0.0.mca"), vec![1, 2, 3, 4, 5]).unwrap();

        let zip_path = backup_world(&inst, "world1").unwrap();
        assert!(Path::new(&zip_path).exists(), "архів створено");
        assert!(zip_path.ends_with(".zip"));

        // знищуємо світ і відновлюємо з архіву
        fs::remove_dir_all(&wdir).unwrap();
        assert!(!wdir.join("level.dat").exists());
        restore(&inst, &zip_path).unwrap();
        assert!(wdir.join("level.dat").exists());
        assert_eq!(fs::read(wdir.join("region/r.0.0.mca")).unwrap(), vec![1, 2, 3, 4, 5]);

        // повторне відновлення поверх існуючого світу — запобіжний бакап не ламає хід
        restore(&inst, &zip_path).unwrap();
        assert!(wdir.join("level.dat").exists());

        // бакап неіснуючого світу — помилка, не паніка
        assert!(backup_world(&inst, "nope").is_err());
        // відновлення неіснуючого архіву — помилка
        assert!(restore(&inst, "C:\\nonexistent-voxel.zip").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_all_prunes_to_three() {
        let root = std::env::temp_dir().join(format!("voxel-saves-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let inst = root.join("inst");
        let wdir = inst.join("saves/world1");
        fs::create_dir_all(&wdir).unwrap();
        fs::write(wdir.join("level.dat"), fake_level_dat()).unwrap();
        // 4 бакапи підряд (без пауз): імена тепер з мілісекундами, колізій немає
        assert_eq!(backup_all(&inst), 1);
        assert_eq!(backup_all(&inst), 1);
        assert_eq!(backup_all(&inst), 1);
        assert_eq!(backup_all(&inst), 1);
        let n = list_backups(&inst).len();
        assert!(n <= 3, "тримаємо максимум 3 авто-бакапи (маємо {n})");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rapid_backups_do_not_overwrite_each_other() {
        // регресійний тест бага 2: два бакапи в межах однієї секунди — обидва живі
        let root = std::env::temp_dir().join(format!("voxel-saves-collide-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let inst = root.join("inst");
        let wdir = inst.join("saves/world1");
        fs::create_dir_all(&wdir).unwrap();
        fs::write(wdir.join("level.dat"), fake_level_dat()).unwrap();
        let p1 = backup_world(&inst, "world1").unwrap();
        let p2 = backup_world(&inst, "world1").unwrap();
        assert_ne!(p1, p2, "два бакапи підряд мають мати різні імена");
        assert!(Path::new(&p1).exists() && Path::new(&p2).exists(), "обидва архіви існують");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn list_backups_empty_when_no_dir() {
        let root = std::env::temp_dir().join(format!("voxel-saves-none-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        assert!(list_backups(&root.join("inst")).is_empty());
    }

    #[test]
    fn list_backups_handles_hyphens_in_world_name() {
        let root = std::env::temp_dir().join(format!("voxel-saves-hyphens-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bdir = root.join("inst/backups");
        fs::create_dir_all(&bdir).unwrap();
        fs::write(bdir.join("my-cool-world-2026-10-13-12-34-56-789.zip"), b"a").unwrap();
        fs::write(bdir.join("my-cool-world-2026-10-13-12-34-56-789-2.zip"), b"b").unwrap();
        fs::write(bdir.join("a-b-c-2025-01-02-03-04-05-001.zip"), b"c").unwrap();
        fs::write(bdir.join("ignore-me-2026-10-13-12-34-56-789.txt"), b"x").unwrap();

        let items = list_backups(&root.join("inst"));
        assert_eq!(items.len(), 3, "лише .zip файли");
        for item in &items {
            if item.file_name.starts_with("my-cool-world-") {
                assert_eq!(item.world, "my-cool-world");
            } else if item.file_name.starts_with("a-b-c-") {
                assert_eq!(item.world, "a-b-c");
            } else {
                panic!("неочікуваний файл: {}", item.file_name);
            }
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_level_dat_large_nbt_arrays_no_panic() {
        // TAG_Byte_Array, TAG_Int_Array, TAG_Long_Array, TAG_List з величезним розміром (u32::MAX)
        for ty in [7u8, 11u8, 12u8] {
            let mut raw = vec![0x0A, 0x00, 0x00]; // root TAG_Compound ""
            raw.extend(str_tag(8, "LevelName", "BeforeCorrupt"));
            raw.push(ty);
            raw.extend(1u16.to_be_bytes());
            raw.push(b'a');
            raw.extend(u32::MAX.to_be_bytes()); // 4B елементів, 0 байтів у буфері
            raw.push(0x00);
            let ld = parse_level_dat(&gzipped(&raw));
            assert_eq!(ld.name, "BeforeCorrupt", "масив типу {ty} не має панікувати");
        }
        // TAG_List (9) із типом елементів TAG_Int (3) та розміром u32::MAX
        let mut raw_list = vec![0x0A, 0x00, 0x00];
        raw_list.extend(str_tag(8, "LevelName", "BeforeList"));
        raw_list.push(9);
        raw_list.extend(1u16.to_be_bytes());
        raw_list.push(b'l');
        raw_list.push(3); // elem type TAG_Int
        raw_list.extend(u32::MAX.to_be_bytes());
        raw_list.push(0x00);
        let ld = parse_level_dat(&gzipped(&raw_list));
        assert_eq!(ld.name, "BeforeList");

        // Вкладений TAG_List із типом TAG_Compound та розміром 0x7FFF_FFFF
        let mut raw_nested = vec![0x0A, 0x00, 0x00];
        raw_nested.push(9);
        raw_nested.extend(1u16.to_be_bytes());
        raw_nested.push(b'c');
        raw_nested.push(10); // elem type TAG_Compound
        raw_nested.extend(0x7FFF_FFFFu32.to_be_bytes());
        let ld2 = parse_level_dat(&gzipped(&raw_nested));
        assert_eq!(ld2.name, "");
    }
}
