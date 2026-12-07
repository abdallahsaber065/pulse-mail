use super::*;

fn msg(id: &str, thread: &str, date: i64, labels: &[&str], subject: &str) -> NewMessage {
    NewMessage {
        id: id.into(),
        thread_id: thread.into(),
        internal_date: date,
        from_name: "Alice".into(),
        from_email: "alice@example.com".into(),
        subject: subject.into(),
        snippet: format!("snippet of {subject}"),
        body_text: format!("body of {subject}"),
        label_ids: labels.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn setup() -> (Store, i64) {
    let s = Store::open_in_memory().unwrap();
    let a = s.upsert_account("me@example.com", 1).unwrap();
    (s, a.id)
}

#[test]
fn migrations_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let v1 = Store::open(&path).unwrap().schema_version().unwrap();
    let v2 = Store::open(&path).unwrap().schema_version().unwrap();
    assert_eq!(v1, migrations::MIGRATIONS.len() as i64);
    assert_eq!(v1, v2);
}

#[test]
fn account_upsert_and_history() {
    let (s, id) = setup();
    let again = s.upsert_account("me@example.com", 2).unwrap();
    assert_eq!(again.id, id);
    s.set_history_id(id, "12345", 10).unwrap();
    let a = s.primary_account().unwrap().unwrap();
    assert_eq!(a.history_id.as_deref(), Some("12345"));
    s.clear_history_id(id).unwrap();
    assert_eq!(s.primary_account().unwrap().unwrap().history_id, None);
}

#[test]
fn account_name_uses_own_sent_mail_and_preserves_user_choice() {
    let (mut s, id) = setup();
    let other = s.upsert_account("other@example.com", 1).unwrap().id;
    for (account, mid, name, email, date, labels) in [
        (id, "s1", "Alex Saber", "ME@EXAMPLE.COM", 1, vec!["SENT"]),
        (id, "s2", "Alex Saber", "me@example.com", 2, vec!["SENT"]),
        (id, "s3", "Old Name", "me@example.com", 3, vec!["SENT"]),
        (id, "s4", "Someone Else", "stranger@example.com", 4, vec!["SENT"]),
        (id, "s5", "Incoming", "me@example.com", 5, vec!["INBOX"]),
        (other, "s6", "Wrong Account", "me@example.com", 6, vec!["SENT"]),
        (id, "s7", "me@example.com", "me@example.com", 7, vec!["SENT"]),
    ] {
        let mut m = msg(mid, mid, date, &labels, "Synthetic fixture");
        m.from_name = name.into();
        m.from_email = email.into();
        s.upsert_metadata(account, &m).unwrap();
    }
    assert!(s.fill_account_name_from_sent(id).unwrap());
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "Alex Saber");
    assert!(!s.fill_account_name_from_sent(id).unwrap());
    s.set_account_settings(
        id,
        &AccountSettings {
            display_name: Some("My choice".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!s.set_account_name_if_empty(id, "Late Gmail result").unwrap());
    assert!(!s.fill_account_name_from_sent(id).unwrap());
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "My choice");
    assert_eq!(s.account(other).unwrap().unwrap().display_name, "");
}

#[test]
fn account_name_ties_use_recency_then_name_and_handle_unicode() {
    let (mut s, id) = setup();
    assert!(!s.fill_account_name_from_sent(id).unwrap());
    for (mid, name, date) in [("s1", "Old Name", 1), ("s2", "  زيد\n أحمد  ", 2), ("s3", "علي", 2)] {
        let mut m = msg(mid, mid, date, &["SENT"], "Synthetic fixture");
        m.from_name = name.into();
        m.from_email = "me@example.com".into();
        s.upsert_metadata(id, &m).unwrap();
    }
    assert!(s.fill_account_name_from_sent(id).unwrap());
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "زيد أحمد");
    assert!(!s.set_account_name_if_empty(999, "Missing account").unwrap());
}

#[test]
fn inferred_account_names_are_bounded_and_blank_names_are_ignored() {
    let (s, id) = setup();
    assert!(!s.set_account_name_if_empty(id, " \n\t ").unwrap());
    assert!(s.set_account_name_if_empty(id, &"🔐".repeat(100)).unwrap());
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "🔐".repeat(80));
}

#[test]
fn google_profile_replaces_inference_but_preserves_custom_names() {
    let (s, id) = setup();
    s.set_account_name_if_empty(id, "Name from sent mail").unwrap();
    assert!(s.set_google_profile(id, " Google Name ", None).unwrap());
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "Google Name");
    s.set_account_settings(
        id,
        &AccountSettings {
            display_name: Some("My choice".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(s.set_google_profile(id, "New Google Name", None).unwrap());
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "My choice");
    s.set_account_settings(
        id,
        &AccountSettings {
            display_name: Some("".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "New Google Name");
    s.set_google_profile(id, "", None).unwrap();
    assert_eq!(s.account(id).unwrap().unwrap().display_name, "New Google Name");
    assert!(!s.set_google_profile(999, "Name", None).unwrap());
}

#[test]
fn google_profile_photo_roundtrips_and_survives_an_unavailable_photo() {
    let (s, id) = setup();
    let other = s.upsert_account("other@example.com", 1).unwrap().id;
    let data = "data:image/png;base64,iVBORw0KGgo=";
    assert!(s.account(id).unwrap().unwrap().avatar_data.is_none());
    s.set_google_profile(id, "Google Name", Some(data)).unwrap();
    assert_eq!(s.accounts().unwrap()[0].avatar_data.as_deref(), Some(data));
    s.set_google_profile(id, "Google Name", None).unwrap();
    assert_eq!(s.account(id).unwrap().unwrap().avatar_data.as_deref(), Some(data));
    assert!(s.account(other).unwrap().unwrap().avatar_data.is_none());
}

#[test]
fn google_profile_migration_preserves_existing_names_and_mail() {
    let conn = Connection::open_in_memory().unwrap();
    for sql in &migrations::MIGRATIONS[..9] {
        conn.execute_batch(sql).unwrap();
    }
    conn.pragma_update(None, "user_version", 9).unwrap();
    conn.execute(
        "INSERT INTO accounts(id, email, created_at, display_name) VALUES (1, 'me@example.com', 1, 'My existing name')",
        [],
    )
    .unwrap();
    conn.execute("INSERT INTO messages(account_id, id, thread_id, internal_date, body_text) VALUES (1, 'm1', 't1', 1, 'Offline fixture')", []).unwrap();
    let s = Store::init(conn).unwrap();
    assert_eq!(s.account(1).unwrap().unwrap().display_name, "My existing name");
    assert!(s.account(1).unwrap().unwrap().avatar_data.is_none());
    assert_eq!(s.get_thread(1, "t1").unwrap()[0].body_text, "Offline fixture");
    s.set_google_profile(1, "Google Name", None).unwrap();
    assert_eq!(s.account(1).unwrap().unwrap().display_name, "My existing name");
}

#[test]
fn threads_group_latest_message_and_unread() {
    let (mut s, id) = setup();
    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX"], "Hello"))
        .unwrap();
    s.upsert_message(id, &msg("m2", "t1", 200, &["INBOX", "UNREAD"], "Re: Hello"))
        .unwrap();
    s.upsert_message(id, &msg("m3", "t2", 150, &["INBOX", "STARRED"], "Other"))
        .unwrap();
    s.upsert_message(id, &msg("m4", "t3", 300, &["SENT"], "Sent one"))
        .unwrap();

    let threads = s.list_threads(Some(id), "INBOX", 50, 0).unwrap();
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0].thread_id, "t1");
    assert_eq!(threads[0].last_message_id, "m2");
    assert_eq!(threads[0].message_count, 2);
    assert!(threads[0].unread);
    assert!(threads[1].starred);

    let thread = s.get_thread(id, "t1").unwrap();
    assert_eq!(thread.len(), 2);
    assert_eq!(thread[0].id, "m1");
    assert!(thread[1].label_ids.contains(&"UNREAD".to_string()));
}

#[test]
fn label_changes_and_delete() {
    let (mut s, id) = setup();
    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX", "UNREAD"], "Hi"))
        .unwrap();
    assert!(s.set_message_labels(id, "m1", &["INBOX".into()]).unwrap());
    assert!(!s.list_threads(Some(id), "INBOX", 10, 0).unwrap()[0].unread);
    assert!(!s.set_message_labels(id, "missing", &["INBOX".into()]).unwrap());

    s.delete_message(id, "m1").unwrap();
    assert!(!s.has_message(id, "m1").unwrap());
    assert!(s.list_threads(Some(id), "INBOX", 10, 0).unwrap().is_empty());
}

#[test]
fn full_text_search_with_prefix_and_injection_safety() {
    let (mut s, id) = setup();
    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX"], "Quarterly invoice"))
        .unwrap();
    s.upsert_message(id, &msg("m2", "t2", 200, &["INBOX"], "Lunch plans"))
        .unwrap();
    let hits = s.search(Some(id), "invo", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].last_message_id, "m1");
    // FTS operators in user input must not error
    assert!(s.search(Some(id), "\"unbalanced OR NEAR(", 10).is_ok());
    assert!(s.search(Some(id), "   ", 10).unwrap().is_empty());
    // updates keep the index in sync
    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX"], "Renamed"))
        .unwrap();
    assert!(s.search(Some(id), "invoice", 10).unwrap().is_empty());
}

#[test]
fn search_pagination_pages_through_threads_consistently() {
    let (mut s, id) = setup();
    for (i, (mid, tid)) in [("m1", "t1"), ("m2", "t2"), ("m3", "t3"), ("m4", "t4")]
        .into_iter()
        .enumerate()
    {
        s.upsert_message(id, &msg(mid, tid, 100 + i as i64, &["INBOX"], "Invoice page test"))
            .unwrap();
    }
    let all = s.search(Some(id), "invoice page", 10).unwrap();
    assert_eq!(all.len(), 4, "newest first");
    assert_eq!(all[0].last_message_id, "m4");
    // Pages must tile the full result without gaps or repeats.
    let page1 = s.search_page(Some(id), "invoice page", 2, 0).unwrap();
    let page2 = s.search_page(Some(id), "invoice page", 2, 2).unwrap();
    let paged: Vec<String> = page1
        .iter()
        .chain(page2.iter())
        .map(|t| t.last_message_id.clone())
        .collect();
    assert_eq!(paged, all.iter().map(|t| t.last_message_id.clone()).collect::<Vec<_>>());
    // An offset past the end is empty, and per-thread message counts survive paging.
    assert!(s.search_page(Some(id), "invoice page", 2, 4).unwrap().is_empty());
    s.upsert_message(id, &msg("m5", "t4", 500, &["INBOX"], "Invoice page test two"))
        .unwrap();
    let with_cnt = s.search_page(Some(id), "invoice page", 10, 0).unwrap();
    let t4 = with_cnt.iter().find(|t| t.thread_id == "t4").unwrap();
    assert_eq!(t4.message_count, 2);
}

#[test]
fn search_operators_and_server_helpers() {
    let (mut s, id) = setup();
    let mut a = msg("m1", "t1", 100, &["INBOX", "UNREAD"], "Invoice March");
    a.has_attachments = true;
    s.upsert_message(id, &a).unwrap();
    let mut b = msg("m2", "t2", 200, &["INBOX", "STARRED"], "Invoice April");
    b.from_name = "Bob".into();
    b.from_email = "bob@corp.test".into();
    s.upsert_message(id, &b).unwrap();
    s.upsert_message(id, &msg("m3", "t3", 300, &["TRASH"], "Invoice trash"))
        .unwrap();

    let ids = |q: &str| {
        s.search(Some(id), q, 10)
            .unwrap()
            .into_iter()
            .map(|t| t.last_message_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("invoice"), ["m2", "m1"], "trash excluded, newest first");
    assert_eq!(ids("from:bob invoice"), ["m2"]);
    assert_eq!(ids("is:unread"), ["m1"]);
    assert_eq!(ids("is:starred"), ["m2"]);
    assert_eq!(ids("has:attachment invoice"), ["m1"]);
    assert_eq!(ids(r#"subject:"invoice april""#), ["m2"]);
    assert!(ids("in:sent invoice").is_empty(), "server-only query");

    let missing = s.missing_ids(id, &["m1".into(), "zz".into()]).unwrap();
    assert_eq!(missing, ["zz"]);
    s.upsert_message(id, &msg("m4", "t1", 400, &["SENT"], "Re: Invoice March"))
        .unwrap();
    let rows = s.threads_for_messages(id, &["m1".into(), "m2".into()]).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].last_message_id, "m4", "thread shows its newest message");
    assert_eq!(rows[0].message_count, 2);
}

#[test]
fn local_unread_counts() {
    let (mut s, id) = setup();
    s.replace_labels(
        id,
        &[LabelRow {
            id: "INBOX".into(),
            name: "INBOX".into(),
            kind: "system".into(),
            unread: 0,
            total: 0,
        }],
    )
    .unwrap();
    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX", "UNREAD"], "a"))
        .unwrap();
    s.upsert_message(id, &msg("m2", "t2", 100, &["INBOX"], "b")).unwrap();
    assert_eq!(s.list_labels(id).unwrap()[0].unread, 1);
}

#[test]
fn optimize_keeps_search_working() {
    let (mut s, id) = setup();
    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX"], "invoice tomorrow"))
        .unwrap();
    s.optimize().unwrap();
    // The maintenance pass must not break FTS or further writes.
    s.upsert_message(id, &msg("m2", "t2", 200, &["INBOX"], "second invoice"))
        .unwrap();
    s.optimize().unwrap();
    let hits = s.search(Some(id), "invoice", 10).unwrap();
    assert_eq!(hits.len(), 2);
}

#[test]
fn list_unsubscribe_roundtrip() {
    let (mut s, id) = setup();
    let mut full = msg("m1", "t1", 100, &["INBOX"], "deal");
    full.list_unsubscribe = Some("<https://shop.test/leave>, <mailto:leave@shop.test>".into());
    s.upsert_message(id, &full).unwrap();
    // A metadata refresh without the header must not clear a stored value.
    let meta = msg("m1", "t1", 100, &["INBOX"], "deal");
    s.upsert_metadata(id, &meta).unwrap();
    assert_eq!(
        s.get_thread(id, "t1").unwrap()[0].list_unsubscribe.as_deref(),
        Some("<https://shop.test/leave>, <mailto:leave@shop.test>")
    );
    // No header anywhere -> None.
    s.upsert_message(id, &msg("m2", "t2", 100, &["INBOX"], "x")).unwrap();
    assert_eq!(s.get_thread(id, "t2").unwrap()[0].list_unsubscribe, None);
}

#[test]
fn metadata_then_body_then_metadata_keeps_body() {
    let (mut s, id) = setup();
    let mut meta = msg("m1", "t1", 100, &["INBOX", "UNREAD"], "Hi");
    meta.body_text = String::new();
    s.upsert_metadata(id, &meta).unwrap();
    assert_eq!(s.ids_without_body(id, "t1").unwrap(), vec!["m1".to_string()]);
    assert_eq!(s.inbox_ids_without_body(id, 10).unwrap().len(), 1);
    assert!(!s.get_thread(id, "t1").unwrap()[0].body_loaded);

    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX", "UNREAD"], "Hi"))
        .unwrap();
    assert!(s.get_thread(id, "t1").unwrap()[0].body_loaded);

    // a later metadata refresh (labels changed) must not drop the body
    s.upsert_metadata(id, &msg("m1", "t1", 100, &["INBOX"], "Hi")).unwrap();
    let m = &s.get_thread(id, "t1").unwrap()[0];
    assert!(m.body_loaded);
    assert_eq!(m.body_text, "body of Hi");
    assert!(!m.unread);
    assert_eq!(s.message_count(id).unwrap(), 1);
}

#[test]
fn modify_thread_labels_archive_star_read() {
    let (mut s, id) = setup();
    s.upsert_message(id, &msg("m1", "t1", 100, &["INBOX", "UNREAD"], "a"))
        .unwrap();
    s.upsert_message(id, &msg("m2", "t1", 200, &["INBOX", "UNREAD"], "b"))
        .unwrap();
    let n = s
        .modify_thread_labels(id, "t1", &["STARRED".into()], &["UNREAD".into(), "INBOX".into()])
        .unwrap();
    assert_eq!(n, 2);
    assert!(s.list_threads(Some(id), "INBOX", 10, 0).unwrap().is_empty());
    let starred = s.list_threads(Some(id), "STARRED", 10, 0).unwrap();
    assert_eq!(starred.len(), 1);
    assert!(!starred[0].unread && starred[0].starred);
    // undo
    s.modify_thread_labels(id, "t1", &["INBOX".into(), "UNREAD".into()], &["STARRED".into()])
        .unwrap();
    assert!(s.list_threads(Some(id), "INBOX", 10, 0).unwrap()[0].unread);
}

#[test]
fn attachments_and_image_allowlist() {
    let (mut s, id) = setup();
    let mut m = msg("m1", "t1", 1, &["INBOX"], "Files");
    m.attachments = vec![
        NewAttachment {
            part: 0,
            filename: "logo.png".into(),
            mime: "image/png".into(),
            size: 3,
            content_id: Some("logo@x".into()),
            inline: true,
            data: Some(vec![1, 2, 3]),
        },
        NewAttachment {
            part: 1,
            filename: "r.pdf".into(),
            mime: "application/pdf".into(),
            size: 9,
            content_id: None,
            inline: false,
            data: None,
        },
    ];
    s.upsert_message(id, &m).unwrap();
    let t = s.get_thread(id, "t1").unwrap();
    assert_eq!(t[0].attachments.len(), 1);
    assert_eq!(t[0].attachments[0].filename, "r.pdf");
    assert_eq!(
        s.inline_images(id, "m1").unwrap(),
        vec![("logo@x".into(), "image/png".into(), vec![1, 2, 3])]
    );
    // re-upsert replaces, doesn't duplicate
    s.upsert_message(id, &m).unwrap();
    assert_eq!(s.attachments(id, "m1", true).unwrap().len(), 2);

    assert!(!s.images_allowed_from(id, "News@Shop.test").unwrap());
    s.set_images_allowed(id, "News@Shop.test", true).unwrap();
    assert!(s.images_allowed_from(id, "news@shop.test").unwrap());
    s.set_images_allowed(id, "news@shop.test", false).unwrap();
    assert!(!s.images_allowed_from(id, "news@shop.test").unwrap());
}

#[test]
fn settings_roundtrip() {
    let (s, _) = setup();
    assert_eq!(s.get_setting("close_behavior").unwrap(), None);
    s.set_setting("close_behavior", "hide").unwrap();
    s.set_setting("close_behavior", "destroy").unwrap();
    assert_eq!(s.get_setting("close_behavior").unwrap().as_deref(), Some("destroy"));
}

#[test]
fn accounts_window_backfill_and_unified_inbox() {
    let mut s = Store::open_in_memory().unwrap();
    let a = s.upsert_account("a@example.com", 1).unwrap();
    let b = s.upsert_account("b@example.com", 2).unwrap();
    assert_eq!(a.backfill_state, "setup");
    assert_eq!(s.accounts().unwrap().len(), 2);
    s.set_account_window(a.id, "1y").unwrap();
    s.set_backfill_progress(a.id, Some("tok"), 40, 100).unwrap();
    let a2 = s.account(a.id).unwrap().unwrap();
    assert_eq!(
        (a2.sync_window.as_str(), a2.backfill_done, a2.backfill_page.as_deref()),
        ("1y", 40, Some("tok"))
    );
    s.set_account_window(a.id, "all").unwrap();
    let a3 = s.account(a.id).unwrap().unwrap();
    assert_eq!(
        (a3.backfill_done, a3.backfill_page, a3.backfill_state.as_str()),
        (0, None, "setup")
    );
    s.set_backfill_state(a.id, "running").unwrap();
    s.set_account_window(a.id, "30d").unwrap();
    assert_eq!(s.account(a.id).unwrap().unwrap().backfill_state, "pending");

    s.upsert_message(a.id, &msg("m1", "t1", 10, &["INBOX", "UNREAD"], "hi"))
        .unwrap();
    s.upsert_message(b.id, &msg("m1", "t1", 20, &["INBOX"], "hi")).unwrap();
    let all = s.list_threads(None, "INBOX", 10, 0).unwrap();
    assert_eq!(all.len(), 2, "same Gmail ids in two accounts stay separate");
    assert_eq!(all[0].account_id, b.id);
    assert_eq!(s.list_threads(Some(a.id), "INBOX", 10, 0).unwrap().len(), 1);
    assert_eq!(s.inbox_unread().unwrap(), vec![(a.id, 1)]);
    assert!(s.db_size().unwrap() > 0);
}

#[test]
fn inbox_tabs_important_and_otp_feedback() {
    let mut s = Store::open_in_memory().unwrap();
    let a = s.upsert_account("a@example.com", 1).unwrap();
    s.upsert_message(
        a.id,
        &msg(
            "p1",
            "t1",
            10,
            &["INBOX", "UNREAD", "CATEGORY_PERSONAL", "IMPORTANT"],
            "hi",
        ),
    )
    .unwrap();
    s.upsert_message(
        a.id,
        &msg("n1", "t2", 20, &["INBOX", "UNREAD"], "no category = primary"),
    )
    .unwrap();
    s.upsert_message(a.id, &msg("x1", "t3", 30, &["INBOX", "CATEGORY_PROMOTIONS"], "sale"))
        .unwrap();
    s.upsert_message(
        a.id,
        &msg("u1", "t4", 40, &["INBOX", "UNREAD", "CATEGORY_UPDATES"], "receipt"),
    )
    .unwrap();
    let ids = |cat: &str| -> Vec<String> {
        s.list_threads_in(Some(a.id), "INBOX", Some(cat), 50, 0)
            .unwrap()
            .into_iter()
            .map(|t| t.thread_id)
            .collect()
    };
    assert_eq!(ids("CATEGORY_PERSONAL"), vec!["t2".to_string(), "t1".to_string()]);
    assert_eq!(ids("CATEGORY_PROMOTIONS"), vec!["t3".to_string()]);
    assert!(ids("CATEGORY_FORUMS").is_empty());
    let all = s.list_threads(Some(a.id), "INBOX", 50, 0).unwrap();
    assert_eq!(all.len(), 4);
    assert!(all.iter().find(|t| t.thread_id == "t1").unwrap().important);
    assert!(!all.iter().find(|t| t.thread_id == "t2").unwrap().important);
    let counts = s.category_counts(Some(a.id)).unwrap();
    let get = |c: &str| counts.iter().find(|(x, _, _)| x == c).map(|(_, u, t)| (*u, *t));
    assert_eq!(get("CATEGORY_PERSONAL"), Some((2, 2)));
    assert_eq!(get("CATEGORY_PROMOTIONS"), Some((0, 1)));
    assert_eq!(get("CATEGORY_UPDATES"), Some((1, 1)));

    // "Not a code" twice for a sender vetoes its codes from then on.
    let mut otp = msg("o1", "t5", 50, &["INBOX"], "code");
    otp.from_email = "Alerts@Shop.example".into();
    otp.otp_code = Some("482913".into());
    otp.otp_score = 70;
    s.upsert_message(a.id, &otp).unwrap();
    assert_eq!(s.get_thread(a.id, "t5").unwrap()[0].otp_code.as_deref(), Some("482913"));
    s.otp_feedback(a.id, "alerts@shop.example", false, Some("o1")).unwrap();
    assert_eq!(
        s.get_thread(a.id, "t5").unwrap()[0].otp_code,
        None,
        "cleared on feedback"
    );
    s.otp_feedback(a.id, "alerts@shop.example", false, None).unwrap();
    assert_eq!(s.otp_bias(a.id, "ALERTS@shop.example").unwrap(), -60);
    s.upsert_message(a.id, &otp).unwrap();
    assert_eq!(
        s.get_thread(a.id, "t5").unwrap()[0].otp_code,
        None,
        "vetoed for this sender"
    );
    // A copy nudges it back up, capped.
    for _ in 0..10 {
        s.otp_feedback(a.id, "alerts@shop.example", true, None).unwrap();
    }
    assert_eq!(s.otp_bias(a.id, "alerts@shop.example").unwrap(), 20);
}

#[test]
fn history_queue_sizes_and_stored_files() {
    let mut s = Store::open_in_memory().unwrap();
    let a = s.upsert_account("a@example.com", 1).unwrap();
    s.upsert_message(a.id, &msg("m1", "t1", 10, &["INBOX"], "hi")).unwrap();
    let ids: Vec<String> = ["m1", "m2", "m3"].iter().map(|x| x.to_string()).collect();
    assert_eq!(s.queue_missing(a.id, &ids).unwrap(), 2, "cached ids are not queued");
    assert_eq!(s.queue_missing(a.id, &ids).unwrap(), 0, "idempotent");
    assert_eq!(s.queue_len(a.id).unwrap(), 2);
    let take = s.queue_take(a.id, 1).unwrap();
    s.queue_remove(a.id, &take).unwrap();
    assert_eq!(s.queue_len(a.id).unwrap(), 1);
    // a new range clears the queue and the phase
    s.set_backfill_phase(a.id, "index").unwrap();
    s.set_account_window(a.id, "all").unwrap();
    assert_eq!(s.queue_len(a.id).unwrap(), 0);
    assert_eq!(s.account(a.id).unwrap().unwrap().backfill_phase, "");

    let mut big = msg("m4", "t4", 20, &["INBOX"], "files");
    big.size = 5_000_000;
    big.has_attachments = true;
    big.attachments = vec![NewAttachment {
        part: 0,
        filename: "a.pdf".into(),
        mime: "application/pdf".into(),
        size: 4_900_000,
        ..Default::default()
    }];
    s.upsert_metadata(
        a.id,
        &NewMessage {
            size: 5_000_000,
            has_attachments: true,
            ..big.clone()
        },
    )
    .unwrap();
    let est = s.size_estimate(a.id, 0).unwrap();
    assert_eq!((est.sized, est.total_bytes, est.text_bytes), (1, 5_000_000, 80_000));
    assert_eq!(
        s.body_candidates(a.id, 0, 1_000_000, 10).unwrap(),
        Vec::<String>::new(),
        "too big for the policy"
    );
    assert_eq!(s.body_candidates(a.id, 0, 0, 10).unwrap(), vec!["m4".to_string()]);
    s.upsert_message(a.id, &big).unwrap();
    assert_eq!(
        s.file_candidates(a.id, 0, 10_000_000, 10).unwrap(),
        vec!["m4".to_string()]
    );
    assert!(s.file_candidates(a.id, 0, 1_000_000, 10).unwrap().is_empty());
    s.mark_stored(a.id, "m4", 0).unwrap();
    assert!(s.attachment_stored(a.id, "m4", 0).unwrap());
    assert_eq!(s.stored_attachment_bytes(Some(a.id)).unwrap(), 4_900_000);
    // re-caching the body keeps the stored flag
    s.upsert_message(a.id, &big).unwrap();
    assert!(s.file_candidates(a.id, 0, 0, 10).unwrap().is_empty());

    s.set_account_settings(
        a.id,
        &AccountSettings {
            attach_mode: Some("all".into()),
            signature: Some("-- A".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let acc = s.account(a.id).unwrap().unwrap();
    assert_eq!(
        (acc.attach_mode.as_str(), acc.signature.as_str(), acc.attach_max_mb),
        ("all", "-- A", 10)
    );
}

#[test]
fn search_contacts_and_accounts() {
    let mut s = Store::open_in_memory().unwrap();
    let a = s.upsert_account("main@example.com", 1).unwrap();
    let mut m1 = msg("m1", "t1", 100, &["INBOX"], "hi");
    m1.from_email = "friend@example.com".into();
    m1.from_name = "Best Friend".into();
    s.upsert_message(a.id, &m1).unwrap();

    let res_empty = s.search_contacts(Some(a.id), "", 10).unwrap();
    assert!(res_empty.iter().any(|c| c.email == "main@example.com"));
    assert!(res_empty.iter().any(|c| c.email == "friend@example.com"));

    let res_query = s.search_contacts(Some(a.id), "friend", 10).unwrap();
    assert_eq!(res_query.len(), 1);
    assert_eq!(res_query[0].name, "Best Friend");

    let res_name = s.search_contacts(Some(a.id), "best", 10).unwrap();
    assert_eq!(res_name.len(), 1);
    assert_eq!(res_name[0].email, "friend@example.com");
}

#[test]
fn list_threads_pushdown_and_search_thread_aggregates() {
    let mut s = Store::open_in_memory().unwrap();
    let a1 = s.upsert_account("one@example.com", 1).unwrap().id;
    let a2 = s.upsert_account("two@example.com", 1).unwrap().id;

    // Thread with an older unread+starred message and a newer read message.
    s.upsert_message(a1, &msg("m1", "t1", 10, &["INBOX", "UNREAD", "STARRED"], "alpha topic"))
        .unwrap();
    s.upsert_message(a1, &msg("m2", "t1", 20, &["INBOX", "IMPORTANT"], "alpha topic"))
        .unwrap();
    // Second account using the same thread_id must stay isolated.
    s.upsert_message(a2, &msg("m3", "t1", 30, &["INBOX"], "alpha topic"))
        .unwrap();
    // Promotions thread for category tab check.
    s.upsert_message(a1, &msg("m4", "t2", 15, &["INBOX", "CATEGORY_PROMOTIONS"], "promo"))
        .unwrap();

    let unified = s.list_threads(None, "INBOX", 10, 0).unwrap();
    assert_eq!(unified.len(), 3);
    assert_eq!(unified[0].account_id, a2);
    let t1_a1 = unified
        .iter()
        .find(|r| r.account_id == a1 && r.thread_id == "t1")
        .unwrap();
    assert_eq!(t1_a1.message_count, 2);
    assert!(t1_a1.unread, "thread is unread if any message is unread");
    assert!(t1_a1.starred, "thread is starred if any message is starred");
    assert!(t1_a1.important, "thread is important if any message is important");

    // Pagination
    let page2 = s.list_threads(None, "INBOX", 1, 1).unwrap();
    assert_eq!(page2.len(), 1);
    assert_eq!((page2[0].account_id, page2[0].thread_id.as_str()), (a1, "t1"));
    let page3 = s.list_threads(None, "INBOX", 1, 2).unwrap();
    assert_eq!(page3.len(), 1);
    assert_eq!(page3[0].thread_id, "t2");

    // Category filter
    let primary = s
        .list_threads_in(Some(a1), "INBOX", Some("CATEGORY_PERSONAL"), 10, 0)
        .unwrap();
    assert_eq!(primary.len(), 1);
    assert_eq!(primary[0].thread_id, "t1");

    // Search must also report thread-level unread/starred and isolate accounts.
    let hits = s.search_page(None, "alpha", 10, 0).unwrap();
    assert_eq!(hits.len(), 2);
    let hit_a1 = hits.iter().find(|r| r.account_id == a1).unwrap();
    assert!(hit_a1.unread);
    assert!(hit_a1.starred);
    assert!(hit_a1.important);
    let hit_a2 = hits.iter().find(|r| r.account_id == a2).unwrap();
    assert!(!hit_a2.unread);
}

#[test]
fn get_thread_batches_non_inline_attachments() {
    let mut s = Store::open_in_memory().unwrap();
    let a = s.upsert_account("a@example.com", 1).unwrap().id;

    let mut m1 = msg("m1", "t1", 10, &["INBOX"], "files");
    m1.has_attachments = true;
    m1.attachments = vec![
        NewAttachment {
            part: 0,
            filename: "inline.png".into(),
            mime: "image/png".into(),
            size: 100,
            inline: true,
            content_id: Some("cid1".into()),
            ..Default::default()
        },
        NewAttachment {
            part: 1,
            filename: "doc1.pdf".into(),
            mime: "application/pdf".into(),
            size: 500,
            ..Default::default()
        },
    ];
    let mut m2 = msg("m2", "t1", 20, &["INBOX"], "files");
    m2.has_attachments = true;
    m2.attachments = vec![NewAttachment {
        part: 0,
        filename: "doc2.pdf".into(),
        mime: "application/pdf".into(),
        size: 700,
        ..Default::default()
    }];
    s.upsert_message(a, &m1).unwrap();
    s.upsert_message(a, &m2).unwrap();

    let thread = s.get_thread(a, "t1").unwrap();
    assert_eq!(thread.len(), 2);
    assert_eq!(thread[0].attachments.len(), 1);
    assert_eq!(thread[0].attachments[0].filename, "doc1.pdf");
    assert_eq!(thread[1].attachments.len(), 1);
    assert_eq!(thread[1].attachments[0].filename, "doc2.pdf");
}

#[test]
fn lru_body_eviction_and_maintenance() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    let mut s = Store::open(&path).unwrap();
    let a = s.upsert_account("a@example.com", 1).unwrap().id;
    let big_body = "x".repeat(40_000);

    for (id, tid, date, labels) in [
        ("m_old", "t_old", 100, vec!["INBOX"]),
        ("m_touched", "t_touched", 200, vec!["INBOX"]),
        ("m_starred", "t_starred", 50, vec!["INBOX", "STARRED"]),
        ("m_unread", "t_unread", 60, vec!["INBOX", "UNREAD"]),
        ("m_recent", "t_recent", 10_000, vec!["INBOX"]),
    ] {
        let mut m = msg(id, tid, date, &labels, &format!("Subj {id}"));
        m.body_text = big_body.clone();
        m.body_html = Some(format!("<p>{big_body}</p>"));
        s.upsert_message(a, &m).unwrap();
    }
    // Touch m_touched so m_old is strictly least-recently-opened.
    s.touch_thread(a, "t_touched", 5_000).unwrap();

    // Force budget low enough to evict old read non-starred bodies.
    let evicted = s.evict_bodies_to_budget(50_000, 9_000).unwrap();
    assert_eq!(
        evicted, 2,
        "both m_old and m_touched should evict while protected rows stay"
    );

    assert!(!s.message_body(a, "m_old").unwrap().unwrap().3);
    assert!(!s.message_body(a, "m_touched").unwrap().unwrap().3);
    assert!(s.message_body(a, "m_starred").unwrap().unwrap().3, "starred preserved");
    assert!(s.message_body(a, "m_unread").unwrap().unwrap().3, "unread preserved");
    assert!(s.message_body(a, "m_recent").unwrap().unwrap().3, "recent preserved");

    // Metadata + FTS search on subject still works after body eviction.
    assert_eq!(s.search(Some(a), "Subj m_old", 10).unwrap().len(), 1);
    assert!(s.quick_check().unwrap());
    s.rebuild_fts().unwrap();
    s.shrink_memory().unwrap();
    let (before, after) = s.compact_cache().unwrap();
    assert!(after <= before);
}

#[test]
fn upsert_label_inserts_and_updates_label() {
    let mut s = Store::open_in_memory().unwrap();
    let a = s.upsert_account("a@example.com", 1).unwrap().id;
    let label = LabelRow {
        id: "Label_42".into(),
        name: "Invoices".into(),
        kind: "user".into(),
        unread: 0,
        total: 0,
    };
    s.upsert_label(a, &label).unwrap();
    let updated = LabelRow {
        name: "Invoices / 2026".into(),
        unread: 2,
        total: 5,
        ..label
    };
    s.upsert_label(a, &updated).unwrap();
    s.upsert_message(a, &msg("m1", "t1", 100, &["Label_42", "UNREAD"], "Invoice #1"))
        .unwrap();
    let list = s.list_labels(a).unwrap();
    let found = list.iter().find(|l| l.id == "Label_42").unwrap();
    assert_eq!(found.name, "Invoices / 2026");
    assert_eq!(found.unread, 1);
    assert_eq!(found.total, 5);
}

#[test]
fn wal_read_only_and_batch_modify() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wal.db");
    let mut writer = Store::open(&path).unwrap();
    let reader = Store::open_read_only(&path).unwrap();

    let a = writer.upsert_account("a@example.com", 1).unwrap().id;
    writer
        .upsert_message(a, &msg("m1", "t1", 100, &["INBOX", "UNREAD"], "First"))
        .unwrap();
    writer
        .upsert_message(a, &msg("m2", "t2", 200, &["INBOX", "UNREAD"], "Second"))
        .unwrap();

    // Dedicated read-only connection sees committed WAL writes immediately.
    let inbox = reader.list_threads(Some(a), "INBOX", 50, 0).unwrap();
    assert_eq!(inbox.len(), 2);
    assert!(inbox.iter().all(|t| t.unread));

    // Read-only connection rejects writes.
    assert!(reader.set_setting("k", "v").is_err());

    // Batch label update marks both threads read + starred in one transaction.
    let changed = writer
        .modify_threads_labels_batch(a, &["t1".into(), "t2".into()], &["STARRED".into()], &["UNREAD".into()])
        .unwrap();
    assert_eq!(changed, 2);

    let after = reader.list_threads(Some(a), "INBOX", 50, 0).unwrap();
    assert!(after.iter().all(|t| !t.unread && t.starred));
}
