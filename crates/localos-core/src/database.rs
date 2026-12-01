//! SQLite persistence: settings, known devices (with pinned trust), transfer
//! history, shares, and the clipboard activity log. Everything is local.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::Result;
use crate::model::{
    now_secs, ClipboardLogEntry, DeviceRecord, Settings, ShareRecord, TransferView,
};

pub struct Db {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'unknown',
    trusted INTEGER NOT NULL DEFAULT 0,
    clipboard_sync INTEGER NOT NULL DEFAULT 0,
    last_ip TEXT,
    last_port INTEGER,
    last_seen INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS transfers (
    id TEXT PRIMARY KEY,
    direction TEXT NOT NULL,
    peer_id TEXT NOT NULL,
    peer_name TEXT NOT NULL,
    name TEXT NOT NULL,
    file_count INTEGER NOT NULL,
    total_bytes INTEGER NOT NULL,
    transferred_bytes INTEGER NOT NULL,
    status TEXT NOT NULL,
    error TEXT,
    started_at INTEGER NOT NULL,
    finished_at INTEGER
);
CREATE TABLE IF NOT EXISTS shares (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL,
    name TEXT NOT NULL,
    is_dir INTEGER NOT NULL,
    allowed_peers TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS clipboard_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    direction TEXT NOT NULL,
    peer_name TEXT NOT NULL,
    preview TEXT NOT NULL,
    length INTEGER NOT NULL,
    at INTEGER NOT NULL
);
";

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Db> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Db> {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Db {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // ------------------------------------------------------------ settings

    pub fn load_settings(&self) -> Result<Settings> {
        let raw: Option<String> = self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = 'app'", [], |r| {
                r.get(0)
            })
            .optional()?;
        match raw {
            Some(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            None => Ok(Settings::default()),
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let json = serde_json::to_string(settings)?;
        self.lock().execute(
            "INSERT INTO settings(key, value) VALUES('app', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------- devices

    fn device_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DeviceRecord> {
        Ok(DeviceRecord {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            trusted: r.get::<_, i64>(3)? != 0,
            clipboard_sync: r.get::<_, i64>(4)? != 0,
            last_ip: r.get(5)?,
            last_port: r.get::<_, Option<i64>>(6)?.map(|p| p as u16),
            last_seen: r.get(7)?,
        })
    }

    /// Record that we saw a device. Never changes its trust state.
    pub fn touch_device(
        &self,
        id: &str,
        name: &str,
        kind: &str,
        ip: Option<&str>,
        port: Option<u16>,
    ) -> Result<()> {
        self.lock().execute(
            "INSERT INTO devices(id, name, kind, trusted, clipboard_sync, last_ip, last_port, last_seen)
             VALUES(?1, ?2, ?3, 0, 0, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                kind = excluded.kind,
                last_ip = COALESCE(excluded.last_ip, devices.last_ip),
                last_port = COALESCE(excluded.last_port, devices.last_port),
                last_seen = excluded.last_seen",
            params![id, name, kind, ip, port.map(|p| p as i64), now_secs()],
        )?;
        Ok(())
    }

    pub fn get_device(&self, id: &str) -> Result<Option<DeviceRecord>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT id, name, kind, trusted, clipboard_sync, last_ip, last_port, last_seen FROM devices WHERE id = ?1",
                params![id],
                Self::device_from_row,
            )
            .optional()?)
    }

    pub fn list_devices(&self) -> Result<Vec<DeviceRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, kind, trusted, clipboard_sync, last_ip, last_port, last_seen FROM devices ORDER BY name",
        )?;
        let rows = stmt.query_map([], Self::device_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn is_trusted(&self, id: &str) -> Result<bool> {
        let trusted: Option<i64> = self
            .lock()
            .query_row(
                "SELECT trusted FROM devices WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(trusted.unwrap_or(0) != 0)
    }

    /// Trusting requires the device row to exist (call `touch_device` first).
    /// Un-trusting also turns off clipboard sync for the device.
    pub fn set_trusted(&self, id: &str, trusted: bool) -> Result<()> {
        let conn = self.lock();
        if trusted {
            conn.execute("UPDATE devices SET trusted = 1 WHERE id = ?1", params![id])?;
        } else {
            conn.execute(
                "UPDATE devices SET trusted = 0, clipboard_sync = 0 WHERE id = ?1",
                params![id],
            )?;
        }
        Ok(())
    }

    pub fn set_clipboard_sync(&self, id: &str, enabled: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE devices SET clipboard_sync = ?2 WHERE id = ?1 AND trusted = 1",
            params![id, enabled as i64],
        )?;
        Ok(())
    }

    pub fn forget_device(&self, id: &str) -> Result<()> {
        self.lock()
            .execute("DELETE FROM devices WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ----------------------------------------------------------- transfers

    pub fn save_transfer(&self, t: &TransferView) -> Result<()> {
        self.lock().execute(
            "INSERT OR REPLACE INTO transfers
             (id, direction, peer_id, peer_name, name, file_count, total_bytes, transferred_bytes, status, error, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                t.id,
                t.direction,
                t.peer_id,
                t.peer_name,
                t.name,
                t.file_count,
                t.total_bytes as i64,
                t.transferred_bytes as i64,
                t.status,
                t.error,
                t.started_at,
                t.finished_at
            ],
        )?;
        Ok(())
    }

    pub fn list_transfers(&self, limit: usize) -> Result<Vec<TransferView>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, direction, peer_id, peer_name, name, file_count, total_bytes, transferred_bytes, status, error, started_at, finished_at
             FROM transfers ORDER BY started_at DESC, rowid DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(TransferView {
                id: r.get(0)?,
                direction: r.get(1)?,
                peer_id: r.get(2)?,
                peer_name: r.get(3)?,
                name: r.get(4)?,
                file_count: r.get::<_, i64>(5)? as u32,
                total_bytes: r.get::<_, i64>(6)? as u64,
                transferred_bytes: r.get::<_, i64>(7)? as u64,
                speed_bps: 0.0,
                eta_secs: None,
                status: r.get(8)?,
                error: r.get(9)?,
                current_file: None,
                started_at: r.get(10)?,
                finished_at: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn clear_transfers(&self) -> Result<()> {
        self.lock().execute(
            "DELETE FROM transfers WHERE status NOT IN ('waiting', 'active')",
            [],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------- shares

    fn share_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ShareRecord> {
        let peers_json: String = r.get(4)?;
        Ok(ShareRecord {
            id: r.get(0)?,
            path: r.get(1)?,
            name: r.get(2)?,
            is_dir: r.get::<_, i64>(3)? != 0,
            allowed_peers: serde_json::from_str(&peers_json).unwrap_or_default(),
            created_at: r.get(5)?,
        })
    }

    pub fn add_share(&self, share: &ShareRecord) -> Result<()> {
        self.lock().execute(
            "INSERT INTO shares(id, path, name, is_dir, allowed_peers, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                share.id,
                share.path,
                share.name,
                share.is_dir as i64,
                serde_json::to_string(&share.allowed_peers)?,
                share.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_shares(&self) -> Result<Vec<ShareRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT id, path, name, is_dir, allowed_peers, created_at FROM shares ORDER BY created_at")?;
        let rows = stmt.query_map([], Self::share_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_share(&self, id: &str) -> Result<Option<ShareRecord>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT id, path, name, is_dir, allowed_peers, created_at FROM shares WHERE id = ?1",
                params![id],
                Self::share_from_row,
            )
            .optional()?)
    }

    pub fn set_share_peers(&self, id: &str, peers: &[String]) -> Result<()> {
        self.lock().execute(
            "UPDATE shares SET allowed_peers = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(peers)?],
        )?;
        Ok(())
    }

    pub fn remove_share(&self, id: &str) -> Result<()> {
        self.lock()
            .execute("DELETE FROM shares WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Remove a device from every share's allow-list (used when disconnecting).
    pub fn revoke_peer_from_shares(&self, peer_id: &str) -> Result<()> {
        for share in self.list_shares()? {
            if share.allowed_peers.iter().any(|p| p == peer_id) {
                let remaining: Vec<String> = share
                    .allowed_peers
                    .into_iter()
                    .filter(|p| p != peer_id)
                    .collect();
                self.set_share_peers(&share.id, &remaining)?;
            }
        }
        Ok(())
    }

    // ----------------------------------------------------- clipboard log

    pub fn log_clipboard(
        &self,
        direction: &str,
        peer_name: &str,
        preview: &str,
        length: usize,
    ) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO clipboard_log(direction, peer_name, preview, length, at) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![direction, peer_name, preview, length as i64, now_secs()],
        )?;
        // Keep the log short.
        conn.execute(
            "DELETE FROM clipboard_log WHERE id NOT IN (SELECT id FROM clipboard_log ORDER BY id DESC LIMIT 100)",
            [],
        )?;
        Ok(())
    }

    pub fn list_clipboard_log(&self, limit: usize) -> Result<Vec<ClipboardLogEntry>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, direction, peer_name, preview, length, at FROM clipboard_log ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(ClipboardLogEntry {
                id: r.get(0)?,
                direction: r.get(1)?,
                peer_name: r.get(2)?,
                preview: r.get(3)?,
                length: r.get::<_, i64>(4)? as usize,
                at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_transfer(id: &str, status: &str) -> TransferView {
        TransferView {
            id: id.into(),
            direction: "send".into(),
            peer_id: "peer".into(),
            peer_name: "Peer".into(),
            name: "a.txt".into(),
            file_count: 1,
            total_bytes: 10,
            transferred_bytes: 10,
            speed_bps: 0.0,
            eta_secs: None,
            status: status.into(),
            error: None,
            current_file: None,
            started_at: now_secs(),
            finished_at: Some(now_secs()),
        }
    }

    #[test]
    fn settings_default_then_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let mut s = db.load_settings().unwrap();
        assert_eq!(s.theme, "dark");
        assert!(s.discoverable);
        s.device_name = "Test".into();
        s.theme = "light".into();
        db.save_settings(&s).unwrap();
        let loaded = db.load_settings().unwrap();
        assert_eq!(loaded.device_name, "Test");
        assert_eq!(loaded.theme, "light");
    }

    #[test]
    fn touching_a_device_never_grants_trust() {
        let db = Db::open_in_memory().unwrap();
        db.touch_device("d1", "Laptop", "laptop", Some("10.0.0.2"), Some(47600))
            .unwrap();
        assert!(!db.is_trusted("d1").unwrap());
        db.set_trusted("d1", true).unwrap();
        assert!(db.is_trusted("d1").unwrap());
        // Seeing the device again must not reset or grant anything.
        db.touch_device("d1", "Laptop renamed", "laptop", None, None)
            .unwrap();
        let d = db.get_device("d1").unwrap().unwrap();
        assert!(d.trusted);
        assert_eq!(d.name, "Laptop renamed");
        assert_eq!(d.last_ip.as_deref(), Some("10.0.0.2"));
    }

    #[test]
    fn untrusting_disables_clipboard_sync() {
        let db = Db::open_in_memory().unwrap();
        db.touch_device("d1", "L", "laptop", None, None).unwrap();
        db.set_clipboard_sync("d1", true).unwrap();
        assert!(
            !db.get_device("d1").unwrap().unwrap().clipboard_sync,
            "untrusted devices cannot sync"
        );
        db.set_trusted("d1", true).unwrap();
        db.set_clipboard_sync("d1", true).unwrap();
        assert!(db.get_device("d1").unwrap().unwrap().clipboard_sync);
        db.set_trusted("d1", false).unwrap();
        assert!(!db.get_device("d1").unwrap().unwrap().clipboard_sync);
    }

    #[test]
    fn unknown_device_is_not_trusted() {
        let db = Db::open_in_memory().unwrap();
        assert!(!db.is_trusted("nope").unwrap());
    }

    #[test]
    fn transfer_history_orders_replaces_and_clears() {
        let db = Db::open_in_memory().unwrap();
        db.save_transfer(&sample_transfer("t1", "completed"))
            .unwrap();
        db.save_transfer(&sample_transfer("t2", "failed")).unwrap();
        db.save_transfer(&sample_transfer("t2", "completed"))
            .unwrap();
        let list = db.list_transfers(10).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|t| t.status == "completed"));
        db.clear_transfers().unwrap();
        assert!(db.list_transfers(10).unwrap().is_empty());
    }

    #[test]
    fn shares_permissions_and_revocation() {
        let db = Db::open_in_memory().unwrap();
        let share = ShareRecord {
            id: "s1".into(),
            path: "/tmp/x".into(),
            name: "x".into(),
            is_dir: true,
            allowed_peers: vec![],
            created_at: now_secs(),
        };
        db.add_share(&share).unwrap();
        assert!(db
            .get_share("s1")
            .unwrap()
            .unwrap()
            .allowed_peers
            .is_empty());
        db.set_share_peers("s1", &["a".to_string(), "b".to_string()])
            .unwrap();
        db.revoke_peer_from_shares("a").unwrap();
        assert_eq!(
            db.get_share("s1").unwrap().unwrap().allowed_peers,
            vec!["b".to_string()]
        );
        db.remove_share("s1").unwrap();
        assert!(db.get_share("s1").unwrap().is_none());
    }

    #[test]
    fn clipboard_log_is_capped() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..130 {
            db.log_clipboard("sent", "Peer", "", i).unwrap();
        }
        assert_eq!(db.list_clipboard_log(500).unwrap().len(), 100);
    }

    #[test]
    fn forgetting_a_device_removes_it() {
        let db = Db::open_in_memory().unwrap();
        db.touch_device("d1", "L", "laptop", None, None).unwrap();
        db.forget_device("d1").unwrap();
        assert!(db.get_device("d1").unwrap().is_none());
    }
}
