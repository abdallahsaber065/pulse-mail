//! Database maintenance: optimize, shrink_memory, compact_cache, FTS rebuild, LRU body eviction.
use super::*;

impl Store {
    /// Cheap maintenance after a write-heavy sync pass: refresh SQLite's
    /// query-plan statistics and merge pending FTS5 segments (ROADMAP H3).
    /// Both are no-ops (or near) when there is nothing to consolidate.
    pub fn optimize(&self) -> Result<()> {
        self.conn.execute_batch(
            "PRAGMA optimize;
             INSERT INTO messages_fts(messages_fts) VALUES ('merge');",
        )?;
        Ok(())
    }

    /// Fast SQLite B-tree integrity check (single result row: true = "ok").
    pub fn quick_check(&self) -> Result<bool> {
        let status: String = self.conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        Ok(status.eq_ignore_ascii_case("ok"))
    }

    /// Ask SQLite to release unused page-cache memory back to the OS allocator
    /// (called when the window stays hidden in the tray).
    pub fn shrink_memory(&self) -> Result<()> {
        self.conn.execute_batch("PRAGMA shrink_memory;")?;
        Ok(())
    }

    /// Flush committed WAL frames into the main database file before shutting
    /// down for an in-app update so the new version opens cleanly.
    pub fn checkpoint_wal(&self) -> Result<()> {
        self.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")?;
        Ok(())
    }

    /// Checkpoint WAL, compact freed pages with VACUUM, and refresh stats.
    /// Returns `(before_bytes, after_bytes)`.
    pub fn compact_cache(&self) -> Result<(i64, i64)> {
        let before = self.db_size()?;
        self.conn.execute_batch(
            "PRAGMA wal_checkpoint(TRUNCATE);
             VACUUM;
             PRAGMA optimize;",
        )?;
        let after = self.db_size()?;
        Ok((before, after))
    }

    /// Rebuild the FTS5 full-text search index from the `messages` table.
    pub fn rebuild_fts(&self) -> Result<()> {
        self.conn.execute_batch(
            "INSERT INTO messages_fts(messages_fts) VALUES ('rebuild');
             PRAGMA optimize;",
        )?;
        Ok(())
    }

    /// Record when a thread was opened so LRU body eviction keeps recent reads.
    pub fn touch_thread(&self, account_id: i64, thread_id: &str, now_ms: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE messages SET last_opened_at = ?3 WHERE account_id = ?1 AND thread_id = ?2",
            params![account_id, thread_id, now_ms],
        )?;
        Ok(())
    }

    /// Bytes currently sitting in SQLite's freelist (reusable or reclaimable via VACUUM).
    pub fn freelist_bytes(&self) -> Result<i64> {
        self.conn.query_row(
            "SELECT freelist_count * page_size FROM pragma_freelist_count(), pragma_page_size()",
            [],
            |r| r.get(0),
        )
    }

    /// Evict cached message bodies (HTML + full text, keeping metadata, snippet,
    /// and subject/sender/snippet FTS) in LRU order until active database +
    /// attachment storage is under 90% of `budget_bytes`. Never evicts starred,
    /// unread, or messages newer than `min_keep_after_ms`.
    /// Returns the number of evicted messages.
    pub fn evict_bodies_to_budget(&mut self, budget_bytes: i64, min_keep_after_ms: i64) -> Result<usize> {
        let total = self.db_size()? + self.stored_attachment_bytes(None)?;
        if total <= budget_bytes {
            return Ok(0);
        }
        let target = budget_bytes.saturating_mul(9) / 10;
        let mut active_bytes = self.db_size()? - self.freelist_bytes()? + self.stored_attachment_bytes(None)?;
        if active_bytes <= target {
            // File only looks big because of freelist pages; reclaim them.
            let _ = self.compact_cache()?;
            return Ok(0);
        }

        let mut evicted = 0usize;
        loop {
            if active_bytes <= target {
                break;
            }
            let batch: Vec<(i64, String, i64)> = {
                let mut stmt = self.conn.prepare_cached(
                    "SELECT account_id, id,
                            MAX(0, LENGTH(body_text) + COALESCE(LENGTH(body_html), 0) - LENGTH(snippet)) AS est_bytes
                     FROM messages
                     WHERE body_loaded = 1
                       AND is_starred = 0
                       AND is_unread = 0
                       AND internal_date < ?1
                     ORDER BY last_opened_at ASC, internal_date ASC
                     LIMIT 100",
                )?;
                stmt.query_map([min_keep_after_ms], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<Result<_>>()?
            };
            if batch.is_empty() {
                break;
            }
            let tx = self.conn.transaction()?;
            {
                let mut upd = tx.prepare_cached(
                    "UPDATE messages SET body_html = NULL, body_text = snippet, body_loaded = 0
                     WHERE account_id = ?1 AND id = ?2",
                )?;
                let mut del_inline = tx.prepare_cached(
                    "DELETE FROM attachments WHERE account_id = ?1 AND message_id = ?2 AND inline = 1",
                )?;
                for (acct, id, est) in &batch {
                    upd.execute(params![acct, id])?;
                    del_inline.execute(params![acct, id])?;
                    active_bytes = (active_bytes - *est).max(0);
                    evicted += 1;
                    if active_bytes <= target {
                        break;
                    }
                }
            }
            tx.commit()?;
        }

        if evicted > 0 {
            let _ = self.compact_cache()?;
        }
        Ok(evicted)
    }
}
