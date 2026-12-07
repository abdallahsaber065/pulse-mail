//! Account records, display name inference, backfill state, and sync windows.
use super::*;

impl Store {
    // ---- accounts -------------------------------------------------------

    pub fn upsert_account(&self, email: &str, now_ms: i64) -> Result<Account> {
        self.conn.execute(
            "INSERT INTO accounts(email, created_at, backfill_state, category_tabs) VALUES (?1, ?2, 'setup', 0)
             ON CONFLICT(email) DO NOTHING",
            params![email, now_ms],
        )?;
        self.account_by_email(email).map(|a| a.expect("account just inserted"))
    }

    pub fn account_by_email(&self, email: &str) -> Result<Option<Account>> {
        self.conn
            .query_row(
                &format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE email = ?1"),
                [email],
                map_account,
            )
            .optional()
    }

    pub fn account(&self, account_id: i64) -> Result<Option<Account>> {
        self.conn
            .query_row(
                &format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE id = ?1"),
                [account_id],
                map_account,
            )
            .optional()
    }

    /// Apply an inferred name only if the user hasn't already chosen one.
    /// The conditional write also protects against a delayed network lookup.
    pub fn set_account_name_if_empty(&self, account_id: i64, name: &str) -> Result<bool> {
        let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
        let name = name.trim();
        if name.is_empty() {
            return Ok(false);
        }
        self.conn
            .execute(
                "UPDATE accounts SET profile_name = ?2 WHERE id = ?1 AND display_name = '' AND profile_name = ''",
                params![account_id, name],
            )
            .map(|n| n != 0)
    }

    /// Prefer the most frequent From name on this account's own sent mail.
    /// Never infer identity from incoming mail, aliases, or another account.
    pub fn fill_account_name_from_sent(&self, account_id: i64) -> Result<bool> {
        let Some(account) = self.account(account_id)?.filter(|a| a.display_name.is_empty()) else {
            return Ok(false);
        };
        let mut stmt = self.conn.prepare_cached(
            "SELECT trim(m.from_name) AS name
             FROM message_labels ml
             JOIN messages m ON m.account_id = ml.account_id AND m.id = ml.message_id
             WHERE ml.account_id = ?1 AND ml.label_id = 'SENT'
               AND m.from_email = ?2 COLLATE NOCASE
               AND trim(m.from_name) != '' AND instr(m.from_name, '@') = 0
             GROUP BY trim(m.from_name)
             ORDER BY count(*) DESC, max(m.internal_date) DESC, name ASC",
        )?;
        let names = stmt.query_map(params![account_id, account.email], |r| r.get::<_, String>(0))?;
        for name in names {
            if self.set_account_name_if_empty(account_id, &name?)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Google can refresh the default name/photo; the user override is separate.
    pub fn set_google_profile(&self, account_id: i64, name: &str, avatar: Option<&str>) -> Result<bool> {
        let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
        self.conn
            .execute(
                "UPDATE accounts
             SET profile_name = CASE WHEN ?2 = '' THEN profile_name ELSE ?2 END,
                 avatar_data = COALESCE(?3, avatar_data)
             WHERE id = ?1",
                params![account_id, name.trim(), avatar],
            )
            .map(|n| n != 0)
    }

    /// All accounts, oldest first (the first is the default account).
    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("SELECT {ACCOUNT_COLS} FROM accounts ORDER BY id"))?;
        stmt.query_map([], map_account)?.collect()
    }

    /// The default account (the oldest), used when a caller names none.
    pub fn primary_account(&self) -> Result<Option<Account>> {
        self.conn
            .query_row(
                &format!("SELECT {ACCOUNT_COLS} FROM accounts ORDER BY id LIMIT 1"),
                [],
                map_account,
            )
            .optional()
    }

    pub fn set_account_window(&self, account_id: i64, window: &str) -> Result<()> {
        debug_assert!(SYNC_WINDOWS.contains(&window));
        // A new window restarts the history download from the newest page;
        // messages already on this PC are skipped quickly.
        self.conn.execute(
            "UPDATE accounts SET sync_window = ?2, backfill_page = NULL, backfill_done = 0, backfill_total = 0,
                    backfill_phase = '', backfill_error = NULL,
                    backfill_state = CASE WHEN backfill_state = 'setup' THEN 'setup' ELSE 'pending' END
             WHERE id = ?1",
            params![account_id, window],
        )?;
        self.conn
            .execute("DELETE FROM hist_queue WHERE account_id = ?1", [account_id])?;
        Ok(())
    }

    pub fn set_backfill_phase(&self, account_id: i64, phase: &str) -> Result<()> {
        debug_assert!(BACKFILL_PHASES.contains(&phase));
        self.conn.execute(
            "UPDATE accounts SET backfill_phase = ?2 WHERE id = ?1",
            params![account_id, phase],
        )?;
        Ok(())
    }

    pub fn set_backfill_error(&self, account_id: i64, error: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE accounts SET backfill_error = ?2 WHERE id = ?1",
            params![account_id, error],
        )?;
        Ok(())
    }

    /// Apply the fields that are set; values are validated by the caller.
    pub fn set_account_settings(&self, account_id: i64, s: &AccountSettings) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (col, v) in [
            ("display_name", s.display_name.as_deref()),
            ("color", s.color.as_deref()),
            ("signature", s.signature.as_deref()),
            ("attach_mode", s.attach_mode.as_deref()),
        ] {
            if let Some(v) = v {
                // column names come from the fixed list above
                tx.execute(
                    &format!("UPDATE accounts SET {col} = ?2 WHERE id = ?1"),
                    params![account_id, v],
                )?;
            }
        }
        if let Some(mb) = s.attach_max_mb {
            tx.execute(
                "UPDATE accounts SET attach_max_mb = ?2 WHERE id = ?1",
                params![account_id, mb],
            )?;
        }
        if let Some(on) = s.category_tabs {
            tx.execute(
                "UPDATE accounts SET category_tabs = ?2 WHERE id = ?1",
                params![account_id, on],
            )?;
        }
        tx.commit()
    }

    /// Queue ids (from the counting pass) that aren't cached yet.
    pub fn queue_missing(&mut self, account_id: i64, ids: &[String]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR IGNORE INTO hist_queue(account_id, id)
                 SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM messages WHERE account_id = ?1 AND id = ?2)",
            )?;
            for id in ids {
                n += stmt.execute(params![account_id, id])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn queue_take(&self, account_id: i64, limit: i64) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id FROM hist_queue WHERE account_id = ?1 LIMIT ?2")?;
        stmt.query_map(params![account_id, limit], |r| r.get(0))?.collect()
    }

    pub fn queue_remove(&mut self, account_id: i64, ids: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached("DELETE FROM hist_queue WHERE account_id = ?1 AND id = ?2")?;
            for id in ids {
                stmt.execute(params![account_id, id])?;
            }
        }
        tx.commit()
    }

    pub fn queue_len(&self, account_id: i64) -> Result<i64> {
        self.conn.query_row(
            "SELECT COUNT(*) FROM hist_queue WHERE account_id = ?1",
            [account_id],
            |r| r.get(0),
        )
    }

    /// Sizes of the messages newer than `since_ms` (0 = all) on this PC.
    pub fn size_estimate(&self, account_id: i64, since_ms: i64) -> Result<SizeEstimate> {
        self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(size), 0),
                    COALESCE(SUM(CASE WHEN has_attachments THEN MIN(size, 80000) ELSE size END), 0)
             FROM messages WHERE account_id = ?1 AND internal_date >= ?2 AND size > 0",
            params![account_id, since_ms],
            |r| {
                Ok(SizeEstimate {
                    sized: r.get(0)?,
                    total_bytes: r.get(1)?,
                    text_bytes: r.get(2)?,
                })
            },
        )
    }

    /// Offline-copy candidates: no body yet, newer than `since_ms`, at most
    /// `max_size` bytes (0 = any size; unknown sizes always qualify).
    pub fn body_candidates(&self, account_id: i64, since_ms: i64, max_size: i64, limit: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id FROM messages WHERE account_id = ?1 AND body_loaded = 0 AND internal_date >= ?2
               AND (?3 = 0 OR size <= ?3)
             ORDER BY internal_date DESC LIMIT ?4",
        )?;
        stmt.query_map(params![account_id, since_ms, max_size, limit], |r| r.get(0))?
            .collect()
    }

    /// Messages whose body is cached but some attachment allowed by the
    /// policy (`max_file` bytes, 0 = any) isn't saved yet.
    pub fn file_candidates(&self, account_id: i64, since_ms: i64, max_file: i64, limit: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT DISTINCT m.id FROM messages m JOIN attachments a ON a.account_id = m.account_id AND a.message_id = m.id
             WHERE m.account_id = ?1 AND m.body_loaded = 1 AND m.internal_date >= ?2
               AND a.inline = 0 AND a.stored = 0 AND (?3 = 0 OR a.size <= ?3)
             ORDER BY m.internal_date DESC LIMIT ?4",
        )?;
        stmt.query_map(params![account_id, since_ms, max_file, limit], |r| r.get(0))?
            .collect()
    }

    pub fn mark_stored(&self, account_id: i64, message_id: &str, part: u32) -> Result<()> {
        self.conn.execute(
            "UPDATE attachments SET stored = 1 WHERE account_id = ?1 AND message_id = ?2 AND part = ?3",
            params![account_id, message_id, part],
        )?;
        Ok(())
    }

    pub fn attachment_stored(&self, account_id: i64, message_id: &str, part: u32) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT stored FROM attachments WHERE account_id = ?1 AND message_id = ?2 AND part = ?3",
                params![account_id, message_id, part],
                |r| r.get(0),
            )
            .optional()
            .map(|v| v.unwrap_or(false))
    }

    /// Bytes of attachments saved on disk (all accounts, or one).
    pub fn stored_attachment_bytes(&self, account_id: Option<i64>) -> Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(SUM(size), 0) FROM attachments WHERE stored = 1 AND (?1 IS NULL OR account_id = ?1)",
            [account_id],
            |r| r.get(0),
        )
    }

    /// Rough bytes this account uses in the database (bodies + metadata).
    pub fn account_db_bytes(&self, account_id: i64) -> Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(SUM(LENGTH(body_text) + COALESCE(LENGTH(body_html), 0) + LENGTH(snippet) + 600), 0)
             FROM messages WHERE account_id = ?1",
            [account_id],
            |r| r.get(0),
        )
    }

    pub fn set_account_notify(&self, account_id: i64, mode: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE accounts SET notify = ?2 WHERE id = ?1",
            params![account_id, mode],
        )?;
        Ok(())
    }

    pub fn set_messages_total(&self, account_id: i64, total: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE accounts SET messages_total = ?2 WHERE id = ?1",
            params![account_id, total],
        )?;
        Ok(())
    }

    pub fn set_backfill_state(&self, account_id: i64, state: &str) -> Result<()> {
        debug_assert!(BACKFILL_STATES.contains(&state));
        self.conn.execute(
            "UPDATE accounts SET backfill_state = ?2 WHERE id = ?1",
            params![account_id, state],
        )?;
        Ok(())
    }

    /// Persist the history-download cursor after each page so it resumes
    /// after a restart.
    pub fn set_backfill_progress(&self, account_id: i64, page: Option<&str>, done: i64, total: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE accounts SET backfill_page = ?2, backfill_done = ?3, backfill_total = ?4 WHERE id = ?1",
            params![account_id, page, done, total],
        )?;
        Ok(())
    }

    pub fn delete_account(&self, account_id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM accounts WHERE id = ?1", [account_id])?;
        Ok(())
    }

    pub fn set_history_id(&self, account_id: i64, history_id: &str, now_ms: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE accounts SET history_id = ?2, last_sync_at = ?3 WHERE id = ?1",
            params![account_id, history_id, now_ms],
        )?;
        Ok(())
    }

    pub fn clear_history_id(&self, account_id: i64) -> Result<()> {
        self.conn
            .execute("UPDATE accounts SET history_id = NULL WHERE id = ?1", [account_id])?;
        Ok(())
    }
}
