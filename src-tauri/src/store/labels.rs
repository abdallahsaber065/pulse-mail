//! Labels, inbox category counts, and OTP sender feedback.
use super::*;

impl Store {
    // ---- labels ---------------------------------------------------------

    pub fn replace_labels(&mut self, account_id: i64, labels: &[LabelRow]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM labels WHERE account_id = ?1", [account_id])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO labels(account_id, id, name, kind, unread, total) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for l in labels {
                stmt.execute(params![account_id, l.id, l.name, l.kind, l.unread, l.total])?;
            }
        }
        tx.commit()
    }

    pub fn upsert_label(&self, account_id: i64, l: &LabelRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO labels(account_id, id, name, kind, unread, total) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account_id, id) DO UPDATE SET name = excluded.name, kind = excluded.kind,
               unread = excluded.unread, total = excluded.total",
            params![account_id, l.id, l.name, l.kind, l.unread, l.total],
        )?;
        Ok(())
    }

    /// Inbox tabs for an account (None = all): (category, unread threads, threads).
    pub fn category_counts(&self, account_id: Option<i64>) -> Result<Vec<(String, i64, i64)>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "WITH inbox AS (
                SELECT m.account_id, m.thread_id, m.is_unread, {cat} AS cat
                FROM messages m
                JOIN message_labels ml ON ml.account_id = m.account_id AND ml.message_id = m.id AND ml.label_id = 'INBOX'
                WHERE (?1 IS NULL OR m.account_id = ?1)
             )
             SELECT cat, COUNT(DISTINCT CASE WHEN is_unread = 1 THEN account_id || ':' || thread_id END),
                    COUNT(DISTINCT account_id || ':' || thread_id)
             FROM inbox GROUP BY cat",
            cat = CATEGORY_EXPR
        ))?;
        stmt.query_map([account_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect()
    }

    /// Learned adjustment for codes from this sender (+ copied, - "not a code").
    pub fn otp_bias(&self, account_id: i64, sender: &str) -> Result<i32> {
        otp_bias(&self.conn, account_id, sender)
    }

    /// Record feedback on a detected code. `useful = false` also clears the
    /// code / link of `message_id`.
    pub fn otp_feedback(&self, account_id: i64, sender: &str, useful: bool, message_id: Option<&str>) -> Result<()> {
        let delta = if useful { 10 } else { -30 };
        self.conn.execute(
            "INSERT INTO otp_feedback(account_id, sender, score) VALUES (?1, lower(?2), ?3)
             ON CONFLICT(account_id, sender) DO UPDATE SET score = MAX(-90, MIN(20, score + ?3))",
            params![account_id, sender, delta],
        )?;
        if !useful && let Some(id) = message_id {
            self.conn.execute(
                "UPDATE messages SET otp_code = NULL, otp_link = NULL, otp_score = 0 WHERE account_id = ?1 AND id = ?2",
                params![account_id, id],
            )?;
        }
        Ok(())
    }

    /// Cached messages to re-run OTP detection on, in rowid order.
    pub fn otp_rescan_batch(&self, after_rowid: i64, limit: i64) -> Result<Vec<OtpRescanRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.rowid, m.account_id, m.id, m.subject, m.from_email,
                    CASE WHEN m.body_loaded = 1 THEN m.body_text ELSE m.snippet END, m.body_html, m.body_loaded,
                    EXISTS (SELECT 1 FROM message_labels c WHERE c.account_id = m.account_id AND c.message_id = m.id
                            AND c.label_id = 'CATEGORY_PROMOTIONS'),
                    m.otp_code, m.otp_link, m.otp_score
             FROM messages m WHERE m.rowid > ?1 ORDER BY m.rowid LIMIT ?2",
        )?;
        stmt.query_map(params![after_rowid, limit], |r| {
            Ok(OtpRescanRow {
                rowid: r.get(0)?,
                account_id: r.get(1)?,
                id: r.get(2)?,
                subject: r.get(3)?,
                from: r.get(4)?,
                text: r.get(5)?,
                html: r.get(6)?,
                body_loaded: r.get(7)?,
                promotional: r.get(8)?,
                current_code: r.get(9)?,
                current_link: r.get(10)?,
                current_score: r.get(11)?,
            })
        })?
        .collect()
    }

    /// Batch-update re-run OTP results inside a single transaction to avoid disk thrashing.
    pub fn set_otp_batch(&mut self, updates: &[OtpRescanUpdate]) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "UPDATE messages SET otp_code = ?3, otp_link = ?4, otp_score = ?5 WHERE account_id = ?1 AND id = ?2",
            )?;
            for u in updates {
                let bias = otp_bias(&tx, u.account_id, &u.from)?;
                let keep = u.score + bias >= crate::otp::STORE_THRESHOLD;
                stmt.execute(params![
                    u.account_id,
                    u.id,
                    u.code.as_deref().filter(|_| keep),
                    u.link.as_deref().filter(|_| keep),
                    u.score,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Store a re-run OTP result (feedback still applies).
    pub fn set_otp(
        &mut self,
        account_id: i64,
        id: &str,
        from: &str,
        code: Option<&str>,
        link: Option<&str>,
        score: i32,
    ) -> Result<()> {
        let bias = otp_bias(&self.conn, account_id, from)?;
        let keep = score + bias >= crate::otp::STORE_THRESHOLD;
        self.conn.execute(
            "UPDATE messages SET otp_code = ?3, otp_link = ?4, otp_score = ?5 WHERE account_id = ?1 AND id = ?2",
            params![account_id, id, code.filter(|_| keep), link.filter(|_| keep), score],
        )?;
        Ok(())
    }

    /// Labels with unread counts computed from the local cache (always fresh,
    /// unlike Gmail's counters which are only refreshed on a labels fetch).
    pub fn list_labels(&self, account_id: i64) -> Result<Vec<LabelRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.id, l.name, l.kind,
                    (SELECT COUNT(*) FROM message_labels ml JOIN messages m
                       ON m.account_id = ml.account_id AND m.id = ml.message_id
                     WHERE ml.account_id = l.account_id AND ml.label_id = l.id AND m.is_unread = 1) AS unread,
                    l.total
             FROM labels l WHERE l.account_id = ?1
             ORDER BY l.kind DESC, l.name COLLATE NOCASE",
        )?;
        stmt.query_map([account_id], |r| {
            Ok(LabelRow {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                unread: r.get(3)?,
                total: r.get(4)?,
            })
        })?
        .collect()
    }
}
