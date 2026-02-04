use anyhow::{Context, Result};
use rusqlite::OptionalExtension;
use rusqlite::{Connection, Row};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Position status: open or closed
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionStatus {
    Open,
    Closed,
}

impl PositionStatus {
    fn as_str(&self) -> &'static str {
        match self {
            PositionStatus::Open => "open",
            PositionStatus::Closed => "closed",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "open" => Some(PositionStatus::Open),
            "closed" => Some(PositionStatus::Closed),
            _ => None,
        }
    }
}

/// Position record from the database
#[derive(Debug, Clone)]
pub struct Position {
    pub id: i64,
    pub entry_signature: String,
    pub input_mint: String,
    pub output_mint: String,
    pub entry_amount: String,
    pub entry_price: String,
    pub status: PositionStatus,
    pub entry_time: i64,
    pub close_time: Option<i64>,
    pub pnl_pct: Option<String>,
}

impl Position {
    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        let status_str: String = row.get(6)?;
        let status = PositionStatus::from_str(&status_str).ok_or_else(|| {
            rusqlite::Error::InvalidParameterName(format!("invalid status: {status_str}"))
        })?;

        Ok(Self {
            id: row.get(0)?,
            entry_signature: row.get(1)?,
            input_mint: row.get(2)?,
            output_mint: row.get(3)?,
            entry_amount: row.get(4)?,
            entry_price: row.get(5)?,
            status,
            entry_time: row.get(7)?,
            close_time: row.get(8)?,
            pnl_pct: row.get(9)?,
        })
    }
}

/// Returns the path to the positions database.
/// Creates the parent directory if it doesn't exist.
fn db_path() -> Result<PathBuf> {
    let data_dir = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
        .context("Failed to determine data directory")?
        .join("jup-cli");

    std::fs::create_dir_all(&data_dir)
        .with_context(|| format!("Failed to create data directory: {}", data_dir.display()))?;

    Ok(data_dir.join("positions.db"))
}

/// Initialize the database and create the positions table if it doesn't exist.
pub fn init_db() -> Result<Connection> {
    let path = db_path()?;
    let conn = Connection::open(&path)
        .with_context(|| format!("Failed to open database at: {}", path.display()))?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS positions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            entry_signature TEXT NOT NULL UNIQUE,
            input_mint TEXT NOT NULL,
            output_mint TEXT NOT NULL,
            entry_amount TEXT NOT NULL,
            entry_price TEXT NOT NULL,
            status TEXT NOT NULL CHECK(status IN ('open', 'closed')),
            entry_time INTEGER NOT NULL,
            close_time INTEGER,
            pnl_pct TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_positions_status ON positions(status);
        CREATE INDEX IF NOT EXISTS idx_positions_signature ON positions(entry_signature);
        
        -- Enable WAL mode for better concurrent access
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;
        ",
    )
    .context("Failed to initialize database schema")?;

    Ok(conn)
}

/// Record a new open position.
pub fn record_position(
    conn: &Connection,
    signature: &str,
    input_mint: &str,
    output_mint: &str,
    amount: &str,
    price: &str,
) -> Result<()> {
    let entry_time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    conn.execute(
        "INSERT INTO positions 
         (entry_signature, input_mint, output_mint, entry_amount, entry_price, status, entry_time)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(entry_signature) DO NOTHING",
        rusqlite::params![
            signature,
            input_mint,
            output_mint,
            amount,
            price,
            PositionStatus::Open.as_str(),
            entry_time,
        ],
    )
    .context("Failed to record position")?;

    Ok(())
}

/// Get all currently open positions.
pub fn get_open_positions(conn: &Connection) -> Result<Vec<Position>> {
    let mut stmt = conn
        .prepare("SELECT * FROM positions WHERE status = ?1 ORDER BY entry_time DESC")
        .context("Failed to prepare open positions query")?;

    let positions = stmt
        .query_map([PositionStatus::Open.as_str()], Position::from_row)
        .context("Failed to query open positions")?
        .collect::<Result<Vec<_>, _>>()
        .context("Failed to parse position rows")?;

    Ok(positions)
}

/// Close a position by its entry signature, recording exit price and PnL percentage.
pub fn close_position(
    conn: &mut Connection,
    signature: &str,
    exit_price: &str,
    pnl_pct: &str,
) -> Result<()> {
    let close_time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let tx = conn.transaction().context("Failed to start transaction")?;

    let rows_affected = tx
        .execute(
            "UPDATE positions 
         SET status = ?1, close_time = ?2, pnl_pct = ?3, entry_price = ?4
         WHERE entry_signature = ?5 AND status = ?6",
            rusqlite::params![
                PositionStatus::Closed.as_str(),
                close_time,
                pnl_pct,
                exit_price,
                signature,
                PositionStatus::Open.as_str(),
            ],
        )
        .context("Failed to close position")?;

    if rows_affected == 0 {
        return Err(anyhow::anyhow!(
            "No open position found with signature: {}",
            signature
        ));
    }

    tx.commit()
        .context("Failed to commit close position transaction")?;

    Ok(())
}

/// Get a position by its entry signature (for testing/verification).
pub fn get_position_by_signature(conn: &Connection, signature: &str) -> Result<Option<Position>> {
    let mut stmt = conn
        .prepare("SELECT * FROM positions WHERE entry_signature = ?1")
        .context("Failed to prepare position query")?;

    let position = stmt
        .query_row([signature], Position::from_row)
        .optional()
        .context("Failed to query position by signature")?;

    Ok(position)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_memory_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE positions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                entry_signature TEXT NOT NULL UNIQUE,
                input_mint TEXT NOT NULL,
                output_mint TEXT NOT NULL,
                entry_amount TEXT NOT NULL,
                entry_price TEXT NOT NULL,
                status TEXT NOT NULL CHECK(status IN ('open', 'closed')),
                entry_time INTEGER NOT NULL,
                close_time INTEGER,
                pnl_pct TEXT
            );
            ",
        )
        .unwrap();
        conn
    }

    #[test]
    fn test_record_and_retrieve_position() {
        let conn = in_memory_db();

        record_position(
            &conn,
            "sig123",
            "input_mint_abc",
            "output_mint_xyz",
            "1000",
            "1.5",
        )
        .unwrap();

        let open = get_open_positions(&conn).unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].entry_signature, "sig123");
        assert_eq!(open[0].status, PositionStatus::Open);
    }

    #[test]
    fn test_close_position() {
        let mut conn = in_memory_db();

        record_position(
            &conn,
            "sig123",
            "input_mint_abc",
            "output_mint_xyz",
            "1000",
            "1.5",
        )
        .unwrap();

        close_position(&mut conn, "sig123", "2.0", "33.33").unwrap();

        let open = get_open_positions(&conn).unwrap();
        assert!(open.is_empty());

        let pos = get_position_by_signature(&conn, "sig123").unwrap().unwrap();
        assert_eq!(pos.status, PositionStatus::Closed);
        assert_eq!(pos.pnl_pct.as_deref(), Some("33.33"));
    }

    #[test]
    fn test_duplicate_signature_ignored() {
        let conn = in_memory_db();

        record_position(
            &conn,
            "sig123",
            "input_mint_abc",
            "output_mint_xyz",
            "1000",
            "1.5",
        )
        .unwrap();

        record_position(&conn, "sig123", "different", "different", "2000", "2.0").unwrap();

        let open = get_open_positions(&conn).unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].entry_amount, "1000");
    }

    #[test]
    fn test_close_nonexistent_position_fails() {
        let mut conn = in_memory_db();

        let result = close_position(&mut conn, "nonexistent", "1.0", "0");
        assert!(result.is_err());
    }

    #[test]
    fn test_position_status_enum() {
        assert_eq!(PositionStatus::Open.as_str(), "open");
        assert_eq!(PositionStatus::Closed.as_str(), "closed");
        assert_eq!(PositionStatus::from_str("open"), Some(PositionStatus::Open));
        assert_eq!(
            PositionStatus::from_str("closed"),
            Some(PositionStatus::Closed)
        );
        assert_eq!(PositionStatus::from_str("invalid"), None);
    }
}
