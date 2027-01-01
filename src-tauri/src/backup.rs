use chrono::{Local, NaiveDate};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::Manager;

static LOCK: Mutex<()> = Mutex::new(());
const LIMIT: u64 = 25 * 1024 * 1024;

fn config(app: &tauri::AppHandle) -> io::Result<PathBuf> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(io::Error::other)?
        .join("backup-root.txt"))
}

fn directory(app: &tauri::AppHandle) -> io::Result<PathBuf> {
    let config = config(app)?;
    match fs::read_to_string(&config) {
        Ok(path) => {
            let path = PathBuf::from(path);
            if !path.is_absolute() || !path.is_dir() {
                return Err(io::Error::other("备份目录不可用，请重新选择"));
            }
            Ok(path)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let exe = std::env::current_exe()?;
            if let Some(root) = exe.parent().and_then(Path::parent) {
                let data = root.join("data");
                if data.join("update.cjs").is_file() {
                    return Ok(data.join("InterviewAtlas-Backups"));
                }
            }
            Ok(config.with_file_name("InterviewAtlas-Backups"))
        }
        Err(e) => Err(e),
    }
}

fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn day(name: &str) -> Option<NaiveDate> {
    let s = name.strip_prefix("daily-")?.strip_suffix(".json")?;
    let date = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
    (date.to_string() == s).then_some(date)
}

fn history(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = vec![];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_file()
            && (day(&name).is_some() || name == "before-restore.json" || name == "latest.json")
        {
            names.push(name);
        }
    }
    names.sort_unstable_by(|a, b| b.cmp(a));
    Ok(names)
}

fn save(dir: &Path, text: &str, checkpoint: bool, today: NaiveDate) -> io::Result<()> {
    if text.len() as u64 > LIMIT {
        return Err(io::Error::other("备份超过 25 MB，已保留旧文件"));
    }
    let value: serde_json::Value = serde_json::from_str(text)?;
    if value["formatVersion"] != 11 || !value["interviews"].is_array() {
        return Err(io::Error::other("备份格式错误"));
    }
    fs::create_dir_all(dir)?;
    if checkpoint {
        return atomic(&dir.join("before-restore.json"), text.as_bytes());
    }
    let daily = dir.join(format!("daily-{today}.json"));
    if !daily.try_exists()? {
        atomic(&daily, text.as_bytes())?;
    }
    atomic(&dir.join("latest.json"), text.as_bytes())?;
    for name in history(dir)? {
        if day(&name).is_some_and(|date| (today - date).num_days() >= 30) {
            fs::remove_file(dir.join(name))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn write_backup(
    app: tauri::AppHandle,
    text: String,
    checkpoint: bool,
) -> Result<(), String> {
    let _guard = LOCK.lock().map_err(|_| "备份锁不可用")?;
    directory(&app)
        .and_then(|dir| save(&dir, &text, checkpoint, Local::now().date_naive()))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn backup_history(app: tauri::AppHandle) -> Result<(PathBuf, Vec<String>), String> {
    let _guard = LOCK.lock().map_err(|_| "备份锁不可用")?;
    let dir = directory(&app).map_err(|e| e.to_string())?;
    let names = match history(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        result => result.map_err(|e| e.to_string())?,
    };
    Ok((dir, names))
}

#[tauri::command]
pub async fn read_backup(app: tauri::AppHandle, name: String) -> Result<String, String> {
    let _guard = LOCK.lock().map_err(|_| "备份锁不可用")?;
    let dir = directory(&app).map_err(|e| e.to_string())?;
    if !history(&dir).map_err(|e| e.to_string())?.contains(&name) {
        return Err("备份不存在".into());
    }
    let path = dir.join(name);
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > LIMIT {
        return Err("备份超过 25 MB".into());
    }
    fs::read_to_string(path).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn choose_backup_folder(app: tauri::AppHandle) -> Result<bool, String> {
    #[cfg(not(windows))]
    {
        let _ = app;
        Err("仅 Windows 支持更换备份目录".into())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = r#"
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Windows.Forms
$d = New-Object System.Windows.Forms.FolderBrowserDialog
if ($d.ShowDialog() -eq 'OK') {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    [Console]::Write($d.SelectedPath)
}
"#;
        let result = tauri::async_runtime::spawn_blocking(move || {
            let shell = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
            std::process::Command::new(shell)
                .args(["-NoProfile", "-STA", "-Command", script])
                .creation_flags(0x08000000)
                .output()
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        if !result.status.success() {
            return Err("无法打开目录选择器".into());
        }
        if result.stdout.is_empty() {
            return Ok(false);
        }
        let selected = String::from_utf8(result.stdout).map_err(|e| e.to_string())?;
        let parent = PathBuf::from(selected);
        if !parent.is_absolute() || parent.ancestors().any(|p| p.join(".git").exists()) {
            return Err("请选择代码仓库以外的本地目录".into());
        }
        let _guard = LOCK.lock().map_err(|_| "备份锁不可用")?;
        let dir = parent.join("InterviewAtlas-Backups");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        if !history(&dir).map_err(|e| e.to_string())?.is_empty()
            && directory(&app).ok().as_ref() != Some(&dir)
        {
            return Err("此目录已有备份，请选空目录。可用导入功能恢复旧文件。".into());
        }
        let file = config(&app).map_err(|e| e.to_string())?;
        fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        atomic(&file, dir.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_and_recovery() {
        let dir = std::env::temp_dir().join(format!("atlas-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let today = Local::now().date_naive();
        let a = r#"{"formatVersion":11,"interviews":[]}"#;
        let b = r#"{"formatVersion":11,"interviews":[{}]}"#;
        for i in (0..35).rev() {
            save(&dir, a, false, today - chrono::Duration::days(i)).unwrap();
        }
        save(&dir, a, true, today).unwrap();
        save(&dir, b, false, today).unwrap();
        assert!(save(&dir, "bad", false, today).is_err());
        assert_eq!(history(&dir).unwrap().len(), 32);
        let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!(read("latest.json"), b);
        assert_eq!(read("before-restore.json"), a);
        assert_eq!(read(&format!("daily-{today}.json")), a);
        assert!(day("../daily-2026-01-01.json").is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
