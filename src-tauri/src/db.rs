use rusqlite::{params, Connection, Result as SqlResult};
use serde::Serialize;
use sqlite_vec::sqlite3_vec_init;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};

static VEC_INIT: Once = Once::new();

#[derive(Debug, Clone, Serialize)]
pub struct FrameRecord {
    pub id: i64,
    pub timestamp: i64,
    pub process_name: String,
    pub window_title: String,
    pub extracted_text: String,
    pub source_hint: Option<String>,
    pub image_hash: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct NewFrame {
    pub timestamp: i64,
    pub process_name: String,
    pub window_title: String,
    pub extracted_text: String,
    pub source_hint: Option<String>,
    pub image_hash: Option<Vec<u8>>,
}

pub struct Database {
    conn: Mutex<Connection>,
    path: PathBuf,
}

/// `%LOCALAPPDATA%\LocalRecall\memory.db` yolunu döndürür.
pub fn default_db_path() -> PathBuf {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| PathBuf::from("."));

    local_app_data.join("LocalRecall").join("memory.db")
}

/// `sqlite-vec` uzantısını SQLite otomatik uzantı listesine bir kez kaydeder.
fn register_sqlite_vec() {
    VEC_INIT.call_once(|| unsafe {
        #[allow(clippy::missing_transmute_annotations)]
        let init_fn = std::mem::transmute(sqlite3_vec_init as *const ());
        rusqlite::ffi::sqlite3_auto_extension(Some(init_fn));
    });
}

impl Database {
    /// Varsayılan `%LOCALAPPDATA%\LocalRecall\memory.db` konumunda veritabanını açar ve şemayı kurar.
    pub fn init_default() -> SqlResult<Self> {
        Self::init_at(default_db_path())
    }

    /// Belirtilen yolda veritabanını açar, WAL modunu etkinleştirir ve tabloları oluşturur.
    pub fn init_at(path: impl AsRef<Path>) -> SqlResult<Self> {
        register_sqlite_vec();

        let db_path = path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    rusqlite::Error::ToSqlConversionFailure(Box::new(e))
                })?;
            }
        }

        let conn = Connection::open(&db_path)?;

        // WAL modu ve yerel performans/bütünlük ayarları
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

        Self::run_migrations(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            path: db_path,
        })
    }

    fn run_migrations(conn: &Connection) -> SqlResult<()> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS frames (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp INTEGER NOT NULL,
                process_name TEXT NOT NULL,
                window_title TEXT NOT NULL,
                extracted_text TEXT NOT NULL DEFAULT '',
                source_hint TEXT,
                image_hash BLOB
            );

            CREATE INDEX IF NOT EXISTS idx_frames_timestamp ON frames(timestamp DESC);
            CREATE INDEX IF NOT EXISTS idx_frames_process ON frames(process_name);

            -- FTS5 tam metin arama sanal tablosu (external content)
            CREATE VIRTUAL TABLE IF NOT EXISTS frames_fts USING fts5(
                process_name,
                window_title,
                extracted_text,
                source_hint,
                content='frames',
                content_rowid='id',
                tokenize='unicode61'
            );

            -- frames -> frames_fts senkronizasyon trigger'ları
            CREATE TRIGGER IF NOT EXISTS frames_ai AFTER INSERT ON frames BEGIN
                INSERT INTO frames_fts(rowid, process_name, window_title, extracted_text, source_hint)
                VALUES (new.id, new.process_name, new.window_title, new.extracted_text, new.source_hint);
            END;

            CREATE TRIGGER IF NOT EXISTS frames_ad AFTER DELETE ON frames BEGIN
                INSERT INTO frames_fts(frames_fts, rowid, process_name, window_title, extracted_text, source_hint)
                VALUES ('delete', old.id, old.process_name, old.window_title, old.extracted_text, old.source_hint);
            END;

            CREATE TRIGGER IF NOT EXISTS frames_au AFTER UPDATE ON frames BEGIN
                INSERT INTO frames_fts(frames_fts, rowid, process_name, window_title, extracted_text, source_hint)
                VALUES ('delete', old.id, old.process_name, old.window_title, old.extracted_text, old.source_hint);
                INSERT INTO frames_fts(rowid, process_name, window_title, extracted_text, source_hint)
                VALUES (new.id, new.process_name, new.window_title, new.extracted_text, new.source_hint);
            END;

            -- sqlite-vec: 384 boyutlu embedding vektörleri için sanal tablo
            CREATE VIRTUAL TABLE IF NOT EXISTS frame_embeddings USING vec0(
                frame_id INTEGER PRIMARY KEY,
                embedding float[384]
            );
            "#,
        )
    }

    pub fn db_path(&self) -> &Path {
        &self.path
    }

    pub fn insert_frame(&self, frame: &NewFrame) -> SqlResult<i64> {
        let conn = self.conn.lock().expect("database mutex poisoned");
        conn.execute(
            r#"
            INSERT INTO frames (timestamp, process_name, window_title, extracted_text, source_hint, image_hash)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            "#,
            params![
                frame.timestamp,
                frame.process_name,
                frame.window_title,
                frame.extracted_text,
                frame.source_hint,
                frame.image_hash,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn insert_embedding(&self, frame_id: i64, embedding: &[f32]) -> SqlResult<()> {
        if embedding.len() != 384 {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "expected 384-dim embedding, got {}",
                embedding.len()
            )));
        }

        let bytes: Vec<u8> = embedding
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();

        let conn = self.conn.lock().expect("database mutex poisoned");
        conn.execute(
            "INSERT OR REPLACE INTO frame_embeddings (frame_id, embedding) VALUES (?1, ?2)",
            params![frame_id, bytes],
        )?;
        Ok(())
    }

    pub fn search_fts(&self, query: &str, limit: usize) -> SqlResult<Vec<FrameRecord>> {
        let conn = self.conn.lock().expect("database mutex poisoned");
        let mut stmt = conn.prepare(
            r#"
            SELECT f.id, f.timestamp, f.process_name, f.window_title, f.extracted_text, f.source_hint, f.image_hash
            FROM frames_fts fts
            JOIN frames f ON f.id = fts.rowid
            WHERE frames_fts MATCH ?1
            ORDER BY bm25(frames_fts), f.timestamp DESC
            LIMIT ?2
            "#,
        )?;

        let rows = stmt.query_map(params![query, limit as i64], |row| {
            Ok(FrameRecord {
                id: row.get(0)?,
                timestamp: row.get(1)?,
                process_name: row.get(2)?,
                window_title: row.get(3)?,
                extracted_text: row.get(4)?,
                source_hint: row.get(5)?,
                image_hash: row.get(6)?,
            })
        })?;

        rows.collect()
    }

    pub fn recent_frames(&self, limit: usize) -> SqlResult<Vec<FrameRecord>> {
        let conn = self.conn.lock().expect("database mutex poisoned");
        let mut stmt = conn.prepare(
            r#"
            SELECT id, timestamp, process_name, window_title, extracted_text, source_hint, image_hash
            FROM frames
            ORDER BY timestamp DESC
            LIMIT ?1
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(FrameRecord {
                id: row.get(0)?,
                timestamp: row.get(1)?,
                process_name: row.get(2)?,
                window_title: row.get(3)?,
                extracted_text: row.get(4)?,
                source_hint: row.get(5)?,
                image_hash: row.get(6)?,
            })
        })?;

        rows.collect()
    }

    pub fn frame_count(&self) -> SqlResult<i64> {
        let conn = self.conn.lock().expect("database mutex poisoned");
        conn.query_row("SELECT COUNT(*) FROM frames", [], |row| row.get(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "local_recall_{name}_{}.db",
            std::process::id()
        ))
    }

    #[test]
    fn wal_fts5_triggers_and_vec0_work() {
        let path = temp_db_path("schema");
        let _ = std::fs::remove_file(&path);
        let db = Database::init_at(&path).expect("db init should succeed");

        // WAL modunun aktif olduğunu doğrula
        {
            let conn = db.conn.lock().unwrap();
            let mode: String = conn
                .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
                .unwrap();
            assert_eq!(mode.to_lowercase(), "wal");
        }

        // Insert + FTS5 trigger testi
        let id = db
            .insert_frame(&NewFrame {
                timestamp: 1_700_000_000,
                process_name: "code.exe".to_string(),
                window_title: "LocalRecall - Visual Studio Code".to_string(),
                extracted_text: "sqlite-vec ve FTS5 tam metin arama testi".to_string(),
                source_hint: Some("C:\\projects\\local-recall\\db.rs".to_string()),
                image_hash: Some(vec![1, 2, 3, 4, 5, 6, 7, 8]),
            })
            .expect("insert_frame should succeed");

        let found = db.search_fts("arama", 10).expect("search_fts should succeed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, id);

        // 384 boyutlu vektör ekleme testi
        let vec384 = vec![0.01_f32; 384];
        db.insert_embedding(id, &vec384)
            .expect("384-dim embedding insert should succeed");

        // Delete trigger testi (frames silinince frames_fts de temizlenmeli)
        {
            let conn = db.conn.lock().unwrap();
            conn.execute("DELETE FROM frames WHERE id = ?1", params![id])
                .unwrap();
        }
        let after_delete = db.search_fts("arama", 10).unwrap();
        assert!(after_delete.is_empty());

        drop(db);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }
}
