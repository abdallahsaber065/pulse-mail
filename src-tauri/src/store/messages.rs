//! Messages, threads, attachments, FTS search, and image sender allowlist.
use super::*;

impl Store {
    // ---- messages -------------------------------------------------------

    pub fn upsert_message(&mut self, account_id: i64, m: &NewMessage) -> Result<()> {
        let tx = self.conn.transaction()?;
        let (otp_code, otp_link) = otp_after_feedback(&tx, account_id, m)?;
        let unread = m.label_ids.iter().any(|l| l == "UNREAD");
        let starred = m.label_ids.iter().any(|l| l == "STARRED");
        tx.execute(
            "INSERT INTO messages(account_id, id, thread_id, internal_date, from_name, from_email, to_list,
                                  subject, snippet, body_text, body_html, is_unread, is_starred,
                                  has_attachments, otp_code, body_loaded,
                                  cc_list, reply_to, rfc_message_id, rfc_references, size, otp_score, otp_link,
                                  list_unsubscribe)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 1, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)
             ON CONFLICT(account_id, id) DO UPDATE SET
                thread_id = excluded.thread_id, internal_date = excluded.internal_date,
                from_name = excluded.from_name, from_email = excluded.from_email, to_list = excluded.to_list,
                subject = excluded.subject, snippet = excluded.snippet, body_text = excluded.body_text,
                body_html = excluded.body_html, is_unread = excluded.is_unread, is_starred = excluded.is_starred,
                has_attachments = excluded.has_attachments, otp_code = excluded.otp_code,
                body_loaded = 1, cc_list = excluded.cc_list, reply_to = excluded.reply_to,
                rfc_message_id = excluded.rfc_message_id, rfc_references = excluded.rfc_references,
                size = CASE WHEN excluded.size > 0 THEN excluded.size ELSE messages.size END,
                otp_score = excluded.otp_score, otp_link = excluded.otp_link,
                list_unsubscribe = excluded.list_unsubscribe",
            params![
                account_id,
                m.id,
                m.thread_id,
                m.internal_date,
                m.from_name,
                m.from_email,
                m.to_list,
                m.subject,
                m.snippet,
                m.body_text,
                m.body_html,
                unread,
                starred,
                m.has_attachments,
                otp_code,
                m.cc_list,
                m.reply_to,
                m.rfc_message_id,
                m.rfc_references,
                m.size,
                m.otp_score,
                otp_link,
                m.list_unsubscribe
            ],
        )?;
        write_labels(&tx, account_id, &m.id, &m.label_ids)?;
        // Keep the "saved on this PC" flag of attachments that are unchanged.
        let kept: Vec<u32> = {
            let mut stmt = tx.prepare_cached(
                "SELECT part FROM attachments WHERE account_id = ?1 AND message_id = ?2 AND stored = 1",
            )?;
            stmt.query_map(params![account_id, m.id], |r| r.get(0))?
                .collect::<Result<_>>()?
        };
        tx.execute(
            "DELETE FROM attachments WHERE account_id = ?1 AND message_id = ?2",
            params![account_id, m.id],
        )?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR REPLACE INTO attachments(account_id, message_id, part, filename, mime, size, content_id, inline, data, stored)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            for a in &m.attachments {
                let stored = kept.contains(&a.part);
                stmt.execute(params![
                    account_id,
                    m.id,
                    a.part,
                    a.filename,
                    a.mime,
                    a.size,
                    a.content_id,
                    a.inline,
                    a.data,
                    stored
                ])?;
            }
        }
        tx.commit()
    }

    /// Insert or refresh a message from `format=metadata` (headers, snippet,
    /// labels). Never overwrites a body that is already cached.
    pub fn upsert_metadata(&mut self, account_id: i64, m: &NewMessage) -> Result<()> {
        let tx = self.conn.transaction()?;
        let (otp_code, _) = otp_after_feedback(&tx, account_id, m)?;
        let unread = m.label_ids.iter().any(|l| l == "UNREAD");
        let starred = m.label_ids.iter().any(|l| l == "STARRED");
        tx.execute(
            "INSERT INTO messages(account_id, id, thread_id, internal_date, from_name, from_email, to_list,
                                  subject, snippet, body_text, is_unread, is_starred, otp_code, body_loaded,
                                  size, has_attachments, otp_score, list_unsubscribe)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10, ?11, ?12, 0, ?13, ?14, ?15, ?16)
             ON CONFLICT(account_id, id) DO UPDATE SET
                thread_id = excluded.thread_id, internal_date = excluded.internal_date,
                from_name = excluded.from_name, from_email = excluded.from_email, to_list = excluded.to_list,
                subject = excluded.subject, snippet = excluded.snippet,
                is_unread = excluded.is_unread, is_starred = excluded.is_starred,
                otp_score = CASE WHEN messages.otp_code IS NULL THEN excluded.otp_score ELSE messages.otp_score END,
                otp_code = COALESCE(messages.otp_code, excluded.otp_code),
                size = CASE WHEN excluded.size > 0 THEN excluded.size ELSE messages.size END,
                has_attachments = CASE WHEN messages.body_loaded = 1 THEN messages.has_attachments
                                       ELSE excluded.has_attachments END,
                list_unsubscribe = COALESCE(excluded.list_unsubscribe, messages.list_unsubscribe)",
            params![
                account_id,
                m.id,
                m.thread_id,
                m.internal_date,
                m.from_name,
                m.from_email,
                m.to_list,
                m.subject,
                m.snippet,
                unread,
                starred,
                otp_code,
                m.size,
                m.has_attachments,
                m.otp_score,
                m.list_unsubscribe
            ],
        )?;
        write_labels(&tx, account_id, &m.id, &m.label_ids)?;
        tx.commit()
    }

    /// Message ids in a thread whose body hasn't been downloaded yet.
    pub fn ids_without_body(&self, account_id: i64, thread_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id FROM messages WHERE account_id = ?1 AND thread_id = ?2 AND body_loaded = 0
             ORDER BY internal_date DESC",
        )?;
        stmt.query_map(params![account_id, thread_id], |r| r.get(0))?.collect()
    }

    /// Newest INBOX messages still missing a body (for prefetch).
    pub fn inbox_ids_without_body(&self, account_id: i64, limit: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.id FROM messages m
             JOIN message_labels ml ON ml.account_id = m.account_id AND ml.message_id = m.id AND ml.label_id = 'INBOX'
             WHERE m.account_id = ?1 AND m.body_loaded = 0
             ORDER BY m.internal_date DESC LIMIT ?2",
        )?;
        stmt.query_map(params![account_id, limit], |r| r.get(0))?.collect()
    }

    pub fn message_count(&self, account_id: i64) -> Result<i64> {
        self.conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE account_id = ?1",
            [account_id],
            |r| r.get(0),
        )
    }

    /// Add/remove labels on every message of a thread (optimistic local
    /// update before the Gmail call). Returns how many messages changed.
    pub fn modify_thread_labels(
        &mut self,
        account_id: i64,
        thread_id: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let rows: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT m.id, (SELECT group_concat(label_id, ' ') FROM message_labels ml
                                WHERE ml.account_id = m.account_id AND ml.message_id = m.id)
                 FROM messages m WHERE m.account_id = ?1 AND m.thread_id = ?2",
            )?;
            stmt.query_map(params![account_id, thread_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_>>()?
        };
        for (id, labels) in &rows {
            let mut set: Vec<String> = labels
                .as_deref()
                .unwrap_or_default()
                .split(' ')
                .filter(|l| !l.is_empty() && !remove.iter().any(|r| r == l))
                .map(str::to_owned)
                .collect();
            for a in add {
                if !set.contains(a) {
                    set.push(a.clone());
                }
            }
            let unread = set.iter().any(|l| l == "UNREAD");
            let starred = set.iter().any(|l| l == "STARRED");
            tx.execute(
                "UPDATE messages SET is_unread = ?3, is_starred = ?4 WHERE account_id = ?1 AND id = ?2",
                params![account_id, id, unread, starred],
            )?;
            write_labels(&tx, account_id, id, &set)?;
        }
        tx.commit()?;
        Ok(rows.len())
    }

    /// Add/remove labels across many threads in a single SQLite transaction.
    pub fn modify_threads_labels_batch(
        &mut self,
        account_id: i64,
        thread_ids: &[String],
        add: &[String],
        remove: &[String],
    ) -> Result<usize> {
        if thread_ids.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        let mut changed = 0usize;
        for thread_id in thread_ids {
            let rows: Vec<(String, Option<String>)> = {
                let mut stmt = tx.prepare_cached(
                    "SELECT m.id, (SELECT group_concat(label_id, ' ') FROM message_labels ml
                                    WHERE ml.account_id = m.account_id AND ml.message_id = m.id)
                     FROM messages m WHERE m.account_id = ?1 AND m.thread_id = ?2",
                )?;
                stmt.query_map(params![account_id, thread_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_>>()?
            };
            for (id, labels) in &rows {
                let mut set: Vec<String> = labels
                    .as_deref()
                    .unwrap_or_default()
                    .split(' ')
                    .filter(|l| !l.is_empty() && !remove.iter().any(|r| r == l))
                    .map(str::to_owned)
                    .collect();
                for a in add {
                    if !set.contains(a) {
                        set.push(a.clone());
                    }
                }
                let unread = set.iter().any(|l| l == "UNREAD");
                let starred = set.iter().any(|l| l == "STARRED");
                tx.execute(
                    "UPDATE messages SET is_unread = ?3, is_starred = ?4 WHERE account_id = ?1 AND id = ?2",
                    params![account_id, id, unread, starred],
                )?;
                write_labels(&tx, account_id, id, &set)?;
                changed += 1;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Apply a label change from history sync without refetching the body.
    pub fn set_message_labels(&mut self, account_id: i64, message_id: &str, label_ids: &[String]) -> Result<bool> {
        let tx = self.conn.transaction()?;
        let unread = label_ids.iter().any(|l| l == "UNREAD");
        let starred = label_ids.iter().any(|l| l == "STARRED");
        let changed = tx.execute(
            "UPDATE messages SET is_unread = ?3, is_starred = ?4 WHERE account_id = ?1 AND id = ?2",
            params![account_id, message_id, unread, starred],
        )?;
        if changed > 0 {
            write_labels(&tx, account_id, message_id, label_ids)?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Thread id of a cached message.
    pub fn message_thread(&self, account_id: i64, message_id: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT thread_id FROM messages WHERE account_id = ?1 AND id = ?2",
                params![account_id, message_id],
                |r| r.get(0),
            )
            .optional()
    }

    /// All message ids in a thread.
    pub fn message_ids_for_thread(&self, account_id: i64, thread_id: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM messages WHERE account_id = ?1 AND thread_id = ?2")?;
        let rows = stmt.query_map(params![account_id, thread_id], |r| r.get(0))?;
        rows.collect()
    }

    /// Search frequent contacts matching a prefix in name or email.
    /// If prefix is empty, returns the top most frequent contacts.
    pub fn search_contacts(
        &self,
        account_id: Option<i64>,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<ContactSuggestion>> {
        let clean = prefix.trim();
        let pattern = format!("%{clean}%");
        let mut stmt = self.conn.prepare(
            "WITH candidates AS (
                SELECT from_name AS name, from_email AS email, COUNT(*) AS cnt, MAX(internal_date) AS latest,
                       CASE WHEN ?1 IS NULL OR account_id = ?1 THEN 2 ELSE 1 END AS acct_weight
                FROM messages
                WHERE from_email != ''
                  AND (?2 = '' OR from_email LIKE ?3 OR from_name LIKE ?3)
                GROUP BY from_email
                UNION ALL
                SELECT display_name AS name, email, 100 AS cnt, 9999999999999 AS latest, 3 AS acct_weight
                FROM accounts
                WHERE email != ''
                  AND (?2 = '' OR email LIKE ?3 OR display_name LIKE ?3)
            )
            SELECT name, email, MAX(cnt) AS frequency
            FROM candidates
            GROUP BY lower(email)
            ORDER BY MAX(acct_weight) DESC, frequency DESC, MAX(latest) DESC
            LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![account_id, clean, pattern, limit as i64], |r| {
            Ok(ContactSuggestion {
                name: r.get(0)?,
                email: r.get(1)?,
                frequency: r.get(2)?,
            })
        })?;
        rows.collect()
    }

    pub fn has_message(&self, account_id: i64, message_id: &str) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT 1 FROM messages WHERE account_id = ?1 AND id = ?2",
                params![account_id, message_id],
                |_| Ok(()),
            )
            .optional()
            .map(|o| o.is_some())
    }

    pub fn delete_message(&self, account_id: i64, message_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM messages WHERE account_id = ?1 AND id = ?2",
            params![account_id, message_id],
        )?;
        Ok(())
    }

    /// Threads carrying `label_id`, newest first. `account_id` None = every
    /// account (the unified inbox).
    pub fn list_threads(
        &self,
        account_id: Option<i64>,
        label_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ThreadRow>> {
        self.list_threads_in(account_id, label_id, None, limit, offset)
    }

    /// Like [`Store::list_threads`], limited to one Gmail inbox tab
    /// (`CATEGORY_PERSONAL` also takes mail without any category label).
    pub fn list_threads_in(
        &self,
        account_id: Option<i64>,
        label_id: &str,
        category: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ThreadRow>> {
        // Two-phase pushdown: group only narrow keys + flags to apply LIMIT/OFFSET
        // before hydrating the winning threads' metadata (never reads body_text/body_html).
        let mut stmt = self.conn.prepare_cached(
            "WITH hits AS (
                SELECT m.account_id AS acct, m.thread_id AS tid,
                       MAX(m.internal_date) AS last_date,
                       COUNT(*) AS cnt,
                       MAX(m.is_unread) AS any_unread,
                       MAX(m.is_starred) AS any_starred
                FROM messages m
                JOIN message_labels ml ON ml.account_id = m.account_id AND ml.message_id = m.id
                WHERE (?1 IS NULL OR m.account_id = ?1) AND ml.label_id = ?2
                  AND (?5 IS NULL OR COALESCE((SELECT c.label_id FROM message_labels c
                                WHERE c.account_id = m.account_id AND c.message_id = m.id
                                  AND c.label_id IN ('CATEGORY_SOCIAL', 'CATEGORY_PROMOTIONS', 'CATEGORY_UPDATES', 'CATEGORY_FORUMS')
                                LIMIT 1), 'CATEGORY_PERSONAL') = ?5)
                GROUP BY m.account_id, m.thread_id
                ORDER BY last_date DESC, acct, tid
                LIMIT ?3 OFFSET ?4
             )
             SELECT h.tid, m.id, m.subject, m.from_name, m.from_email, m.snippet, m.internal_date,
                    h.cnt, h.any_unread, h.any_starred, m.otp_code, h.acct,
                    EXISTS (SELECT 1 FROM message_labels mi
                            JOIN messages t ON t.account_id = mi.account_id AND t.id = mi.message_id
                            WHERE mi.account_id = h.acct AND mi.label_id = 'IMPORTANT' AND t.thread_id = h.tid)
             FROM hits h
             JOIN messages m ON m.account_id = h.acct AND m.id = (
                SELECT m2.id
                FROM messages m2
                JOIN message_labels ml2 ON ml2.account_id = m2.account_id AND ml2.message_id = m2.id
                WHERE m2.account_id = h.acct AND m2.thread_id = h.tid AND ml2.label_id = ?2
                  AND (?5 IS NULL OR COALESCE((SELECT c.label_id FROM message_labels c
                                WHERE c.account_id = m2.account_id AND c.message_id = m2.id
                                  AND c.label_id IN ('CATEGORY_SOCIAL', 'CATEGORY_PROMOTIONS', 'CATEGORY_UPDATES', 'CATEGORY_FORUMS')
                                LIMIT 1), 'CATEGORY_PERSONAL') = ?5)
                ORDER BY m2.internal_date DESC, m2.rowid DESC
                LIMIT 1
             )
             ORDER BY h.last_date DESC, h.acct, h.tid",
        )?;
        stmt.query_map(params![account_id, label_id, limit, offset, category], map_thread)?
            .collect()
    }

    /// Search cached mail with a Gmail-style query (words, phrases and the
    /// operators `from:`, `subject:`, `is:unread/read/starred`,
    /// `has:attachment`), one row per thread (its newest match).
    /// `account_id` None = all. Queries needing the server return nothing.
    pub fn search(&self, account_id: Option<i64>, query: &str, limit: i64) -> Result<Vec<ThreadRow>> {
        self.search_page(account_id, query, limit, 0)
    }

    pub fn search_page(&self, account_id: Option<i64>, query: &str, limit: i64, offset: i64) -> Result<Vec<ThreadRow>> {
        let q = query::parse(query);
        if q.is_empty() || !q.local_ok {
            return Ok(Vec::new());
        }
        let unread: Option<i64> = q.unread.map(i64::from);
        // Two phases so the page limit pushes down: `hits` keeps only narrow
        // columns (account, thread, last match date) grouped over the matches,
        // so a broad prefix query no longer materializes every matching full
        // row with window functions before the LIMIT; `lm` then re-applies the
        // same filters restricted to the selected `(account_id, thread_id)` pairs.
        let mut stmt = self.conn.prepare_cached(
            "WITH hits AS (
                SELECT m.account_id AS acct, m.thread_id AS tid, MAX(m.internal_date) AS last_date
                FROM messages m
                WHERE (?1 IS NULL OR m.account_id = ?1)
                  AND (?2 = '' OR m.rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?2))
                  AND (?4 IS NULL OR m.is_unread = ?4)
                  AND (?5 = 0 OR m.is_starred = 1)
                  AND (?6 = 0 OR m.has_attachments = 1)
                  AND NOT EXISTS (SELECT 1 FROM message_labels ml
                                  WHERE ml.account_id = m.account_id AND ml.message_id = m.id
                                    AND ml.label_id IN ('SPAM', 'TRASH'))
                GROUP BY m.account_id, m.thread_id
                ORDER BY last_date DESC
                LIMIT ?3 OFFSET ?7
             ),
             lm AS (
                SELECT m.id, m.account_id, m.thread_id, m.subject, m.from_name, m.from_email,
                       m.snippet, m.internal_date, m.otp_code,
                       ROW_NUMBER() OVER (PARTITION BY m.account_id, m.thread_id ORDER BY m.internal_date DESC, m.rowid DESC) AS rn,
                       COUNT(*) OVER (PARTITION BY m.account_id, m.thread_id) AS cnt,
                       MAX(m.is_unread)  OVER (PARTITION BY m.account_id, m.thread_id) AS any_unread,
                       MAX(m.is_starred) OVER (PARTITION BY m.account_id, m.thread_id) AS any_starred
                FROM messages m
                JOIN hits h ON h.acct = m.account_id AND h.tid = m.thread_id
                WHERE (?2 = '' OR m.rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?2))
                  AND (?4 IS NULL OR m.is_unread = ?4)
                  AND (?5 = 0 OR m.is_starred = 1)
                  AND (?6 = 0 OR m.has_attachments = 1)
                  AND NOT EXISTS (SELECT 1 FROM message_labels ml
                                  WHERE ml.account_id = m.account_id AND ml.message_id = m.id
                                    AND ml.label_id IN ('SPAM', 'TRASH'))
             )
             SELECT thread_id, id, subject, from_name, from_email, snippet, internal_date,
                    cnt, any_unread, any_starred, otp_code, account_id,
                    EXISTS (SELECT 1 FROM message_labels mi
                            JOIN messages t ON t.account_id = mi.account_id AND t.id = mi.message_id
                            WHERE mi.account_id = lm.account_id AND mi.label_id = 'IMPORTANT' AND t.thread_id = lm.thread_id)
             FROM lm WHERE rn = 1
             ORDER BY internal_date DESC, account_id, thread_id",
        )?;
        stmt.query_map(
            params![account_id, q.fts, limit, unread, q.starred, q.attachment, offset],
            map_thread,
        )?
        .collect()
    }

    /// Of `ids`, the ones not cached for this account (server search fills them in).
    pub fn missing_ids(&self, account_id: i64, ids: &[String]) -> Result<Vec<String>> {
        let json = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
        let mut stmt = self.conn.prepare_cached(
            "SELECT j.value FROM json_each(?2) j
             WHERE NOT EXISTS (SELECT 1 FROM messages m WHERE m.account_id = ?1 AND m.id = j.value)",
        )?;
        stmt.query_map(params![account_id, json], |r| r.get(0))?.collect()
    }

    /// Thread rows (newest message of each thread) for the threads that
    /// contain any of `message_ids`; used to show server search results.
    pub fn threads_for_messages(&self, account_id: i64, message_ids: &[String]) -> Result<Vec<ThreadRow>> {
        let json = serde_json::to_string(message_ids).unwrap_or_else(|_| "[]".into());
        let mut stmt = self.conn.prepare_cached(
            "WITH lm AS (
                SELECT m.id, m.account_id, m.thread_id, m.subject, m.from_name, m.from_email,
                       m.snippet, m.internal_date, m.otp_code,
                       ROW_NUMBER() OVER (PARTITION BY m.thread_id ORDER BY m.internal_date DESC, m.rowid DESC) AS rn,
                       COUNT(*)     OVER (PARTITION BY m.thread_id) AS cnt,
                       MAX(m.is_unread)  OVER (PARTITION BY m.thread_id) AS any_unread,
                       MAX(m.is_starred) OVER (PARTITION BY m.thread_id) AS any_starred
                FROM messages m
                WHERE m.account_id = ?1 AND m.thread_id IN (
                    SELECT thread_id FROM messages WHERE account_id = ?1 AND id IN (SELECT value FROM json_each(?2)))
             )
             SELECT thread_id, id, subject, from_name, from_email, snippet, internal_date,
                    cnt, any_unread, any_starred, otp_code, account_id,
                    EXISTS (SELECT 1 FROM message_labels mi
                            JOIN messages t ON t.account_id = mi.account_id AND t.id = mi.message_id
                            WHERE mi.account_id = lm.account_id AND mi.label_id = 'IMPORTANT' AND t.thread_id = lm.thread_id)
             FROM lm WHERE rn = 1
             ORDER BY internal_date DESC",
        )?;
        stmt.query_map(params![account_id, json], map_thread)?.collect()
    }

    /// Unread INBOX threads per account (for the tray badge and the rail).
    pub fn inbox_unread(&self) -> Result<Vec<(i64, i64)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.account_id, COUNT(DISTINCT m.thread_id)
             FROM messages m
             JOIN message_labels ml ON ml.account_id = m.account_id AND ml.message_id = m.id AND ml.label_id = 'INBOX'
             WHERE m.is_unread = 1
             GROUP BY m.account_id",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Messages newer than `since_ms` that have no body yet (offline copies).
    pub fn ids_without_body_since(&self, account_id: i64, since_ms: i64, limit: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id FROM messages WHERE account_id = ?1 AND body_loaded = 0 AND internal_date >= ?2
             ORDER BY internal_date DESC LIMIT ?3",
        )?;
        stmt.query_map(params![account_id, since_ms, limit], |r| r.get(0))?
            .collect()
    }

    /// Size of the database file in bytes (page_count * page_size).
    pub fn db_size(&self) -> Result<i64> {
        self.conn.query_row(
            "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
            [],
            |r| r.get(0),
        )
    }

    pub fn get_thread(&self, account_id: i64, thread_id: &str) -> Result<Vec<MessageRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, thread_id, internal_date, from_name, from_email, to_list, subject, snippet,
                    body_text, body_html, is_unread, is_starred, has_attachments, otp_code, body_loaded,
                    (SELECT group_concat(label_id, ' ') FROM message_labels ml
                      WHERE ml.account_id = m.account_id AND ml.message_id = m.id),
                    cc_list, reply_to, rfc_message_id, rfc_references, otp_link, list_unsubscribe
             FROM messages m WHERE account_id = ?1 AND thread_id = ?2
             ORDER BY internal_date ASC",
        )?;
        let mut rows = stmt
            .query_map(params![account_id, thread_id], |r| {
                let labels: Option<String> = r.get(15)?;
                Ok(MessageRow {
                    id: r.get(0)?,
                    thread_id: r.get(1)?,
                    internal_date: r.get(2)?,
                    from_name: r.get(3)?,
                    from_email: r.get(4)?,
                    to_list: r.get(5)?,
                    subject: r.get(6)?,
                    snippet: r.get(7)?,
                    body_text: r.get(8)?,
                    body_html: r.get(9)?,
                    unread: r.get(10)?,
                    starred: r.get(11)?,
                    has_attachments: r.get(12)?,
                    otp_code: r.get(13)?,
                    otp_link: r.get(20)?,
                    body_loaded: r.get(14)?,
                    label_ids: labels
                        .map(|s| s.split(' ').map(str::to_owned).collect())
                        .unwrap_or_default(),
                    cc_list: r.get(16)?,
                    reply_to: r.get(17)?,
                    rfc_message_id: r.get(18)?,
                    rfc_references: r.get(19)?,
                    list_unsubscribe: r.get(21)?,
                    attachments: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        if !rows.is_empty() {
            let mut att_stmt = self.conn.prepare_cached(
                "SELECT a.message_id, a.part, a.filename, a.mime, a.size, a.inline, a.stored
                 FROM attachments a
                 JOIN messages m ON m.account_id = a.account_id AND m.id = a.message_id
                 WHERE m.account_id = ?1 AND m.thread_id = ?2 AND a.inline = 0
                 ORDER BY a.message_id, a.part",
            )?;
            let mut by_msg: std::collections::HashMap<String, Vec<AttachmentRow>> = std::collections::HashMap::new();
            let att_rows = att_stmt.query_map(params![account_id, thread_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    AttachmentRow {
                        part: r.get(1)?,
                        filename: r.get(2)?,
                        mime: r.get(3)?,
                        size: r.get(4)?,
                        inline: r.get(5)?,
                        stored: r.get(6)?,
                    },
                ))
            })?;
            for item in att_rows {
                let (mid, att) = item?;
                by_msg.entry(mid).or_default().push(att);
            }
            for m in &mut rows {
                if let Some(atts) = by_msg.remove(&m.id) {
                    m.attachments = atts;
                }
            }
        }
        Ok(rows)
    }

    /// Attachment list of a message (optionally including inline images).
    pub fn attachments(&self, account_id: i64, message_id: &str, with_inline: bool) -> Result<Vec<AttachmentRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT part, filename, mime, size, inline, stored FROM attachments
             WHERE account_id = ?1 AND message_id = ?2 AND (?3 OR inline = 0) ORDER BY part",
        )?;
        stmt.query_map(params![account_id, message_id, with_inline], |r| {
            Ok(AttachmentRow {
                part: r.get(0)?,
                filename: r.get(1)?,
                mime: r.get(2)?,
                size: r.get(3)?,
                inline: r.get(4)?,
                stored: r.get(5)?,
            })
        })?
        .collect()
    }

    /// Cached inline images of a message: (content id, mime, bytes).
    pub fn inline_images(&self, account_id: i64, message_id: &str) -> Result<Vec<(String, String, Vec<u8>)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT content_id, mime, data FROM attachments
             WHERE account_id = ?1 AND message_id = ?2 AND content_id IS NOT NULL AND data IS NOT NULL",
        )?;
        stmt.query_map(params![account_id, message_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect()
    }

    /// One message's cached body for rendering.
    pub fn message_body(&self, account_id: i64, message_id: &str) -> Result<Option<CachedBody>> {
        self.conn
            .query_row(
                "SELECT from_email, body_html, body_text, body_loaded FROM messages WHERE account_id = ?1 AND id = ?2",
                params![account_id, message_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
    }

    pub fn images_allowed_from(&self, account_id: i64, email: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM image_senders WHERE account_id = ?1 AND email = ?2",
                params![account_id, email.to_ascii_lowercase()],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn set_images_allowed(&self, account_id: i64, email: &str, allowed: bool) -> Result<()> {
        let email = email.to_ascii_lowercase();
        if allowed {
            self.conn.execute(
                "INSERT OR IGNORE INTO image_senders(account_id, email) VALUES (?1, ?2)",
                params![account_id, email],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM image_senders WHERE account_id = ?1 AND email = ?2",
                params![account_id, email],
            )?;
        }
        Ok(())
    }

    pub fn thread_id_of(&self, account_id: i64, message_id: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT thread_id FROM messages WHERE account_id = ?1 AND id = ?2",
                params![account_id, message_id],
                |r| r.get(0),
            )
            .optional()
    }
}
