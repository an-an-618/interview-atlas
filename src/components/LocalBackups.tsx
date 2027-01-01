import "./LocalBackups.css";
import { useEffect, useState } from "react";
import { HardDrive } from "lucide-react";
import { indexedDbRepository as db } from "../data/repository";
import { chooseFolder, listBackups, readBackup, writeBackup } from "../platform/localBackup";
import { Button } from "./UI";

export function LocalBackups({ preview }: { preview: (name: string, text: string) => void }) {
  const [folder, setFolder] = useState("");
  const [names, setNames] = useState<string[]>([]);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    let active = true;
    const refresh = () => {
      listBackups().then(([path, files]) => {
        if (!active) return;
        setFolder(path);
        setNames(files);
      }).catch(e => { if (active) setMessage(String(e)); });
    };
    refresh();
    window.addEventListener("atlas-backup", refresh);
    return () => {
      active = false;
      window.removeEventListener("atlas-backup", refresh);
    };
  }, []);

  async function run(task: () => Promise<void>) {
    setBusy(true);
    setMessage("");
    try {
      await task();
    } catch (e) {
      setMessage(String(e));
    } finally {
      setBusy(false);
    }
  }

  return <section className="settings-section local-backups">
    <div>
      <HardDrive size={20} aria-hidden="true" />
      <span>
        <strong>自动备份</strong>
        <small>保存后更新 latest.json。每天首次备份保留 30 天。文件为明文，请选择私人目录。</small>
        <small style={{ overflowWrap: "anywhere" }}>{folder}</small>
        {message && <small role="status">{message}</small>}
      </span>
    </div>
    <div className="form-actions">
      <Button disabled={busy} onClick={() => run(async () => {
        if (!await chooseFolder()) return;
        window.dispatchEvent(new Event("atlas-backup"));
        const current = await db.load();
        if (Object.values(current).some(items => items.length)) await writeBackup(db.export(current));
        setMessage("目录已更换，旧备份仍在原目录。");
      })}>更换目录</Button>
      <Button disabled={busy} onClick={() => run(async () => {
        const current = await db.load();
        if (!Object.values(current).some(items => items.length)) throw Error("工作区为空，已保留原备份。");
        await writeBackup(db.export(current));
        setMessage("已更新最新备份。");
      })}>立即备份</Button>
      <Button aria-expanded={open} onClick={() => setOpen(!open)}>历史备份（{names.length}）</Button>
    </div>
    {open && <div className="backup-history">
      {names.length === 0 && <small>尚无备份</small>}
      {names.map(name => <Button key={name} disabled={busy} onClick={() => run(async () => {
        preview(name, await readBackup(name));
      })}>{name === "latest.json" ? "最新备份" : name === "before-restore.json" ?
        "上次恢复前" : name.slice(6, 16)} · 预览恢复</Button>)}
    </div>}
  </section>;
}
