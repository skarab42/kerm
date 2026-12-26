use std::collections::BTreeMap;

use jiff::{Zoned, civil::date, tz::TimeZone};
use kerm_chat_api::models::{
    post::{PostPriority, PostPriorityLevel},
    scheduled::ScheduledPost,
};
use uuid::Uuid;

use super::{
    ScheduleCommandArg, SchedulePresetKind, ScheduleTimeParseError, ScheduledStore,
    build_schedule_presets, parse_schedule_command_arg, parse_schedule_time,
};

fn utc_zoned(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Result<Zoned, jiff::Error> {
    date(year, month, day)
        .at(hour, minute, 0, 0)
        .to_zoned(TimeZone::UTC)
}

fn sample_api_post(
    id: u128,
    scheduled_at: u64,
    delete_at: Option<u64>,
    processed_at: u64,
    error_code: &str,
) -> ScheduledPost {
    ScheduledPost {
        id: Uuid::from_u128(id),
        user_id: Uuid::from_u128(10),
        channel_id: Uuid::from_u128(20),
        root_id: None,
        message: format!("msg-{id}"),
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        priority: None,
        create_at: 100,
        update_at: 200,
        delete_at,
        scheduled_at,
        processed_at,
        error_code: error_code.to_owned(),
    }
}

#[test]
fn store_filters_deleted_and_processed_but_keeps_failed_sorted_ascending() {
    let mut store = ScheduledStore::new();
    store.set_from_api(vec![
        sample_api_post(2, 2_000, None, 0, ""),
        sample_api_post(1, 1_000, None, 0, ""),
        sample_api_post(3, 500, Some(999), 0, ""), // deleted
        sample_api_post(4, 600, None, 700, ""),    // processed cleanly
        sample_api_post(5, 1_500, None, 1_600, "unable_to_send"), // failed -> keep
    ]);

    assert_eq!(store.len(), 3);
    let ids: Vec<Uuid> = store.sorted_entries().into_iter().map(|e| e.id).collect();
    assert_eq!(
        ids,
        vec![Uuid::from_u128(1), Uuid::from_u128(5), Uuid::from_u128(2)]
    );
    assert!(
        store
            .get(Uuid::from_u128(5))
            .is_some_and(super::ScheduledPostEntry::has_error)
    );
    assert!(
        store
            .get(Uuid::from_u128(1))
            .is_some_and(|e| !e.has_error())
    );
}

#[test]
fn scheduled_entry_from_api_normalizes_channel_priority_and_strips_thread_priority() {
    let mut channel_post = sample_api_post(10, 1_000, None, 0, "");
    channel_post.priority = Some(PostPriority {
        priority: PostPriorityLevel::Important,
        requested_ack: true,
        persistent_notifications: true,
    });
    let channel_entry = super::ScheduledPostEntry::from_api(channel_post);
    assert_eq!(
        channel_entry.priority,
        Some(PostPriority {
            priority: PostPriorityLevel::Important,
            requested_ack: true,
            persistent_notifications: false,
        })
    );

    let mut thread_post = sample_api_post(11, 2_000, None, 0, "");
    thread_post.root_id = Some(Uuid::from_u128(99));
    thread_post.priority = Some(PostPriority {
        priority: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    });
    let thread_entry = super::ScheduledPostEntry::from_api(thread_post);
    assert_eq!(thread_entry.priority, None);
}

#[test]
fn presets_omit_today_evening_after_18h_and_compute_next_monday() -> Result<(), jiff::Error> {
    // Wednesday 2026-12-16 14:00 UTC -> includes TodayEvening (18:00)
    let afternoon = utc_zoned(2026, 12, 16, 14, 0)?;
    let presets = build_schedule_presets(&afternoon);
    let kinds: Vec<SchedulePresetKind> = presets.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        vec![
            SchedulePresetKind::In30Minutes,
            SchedulePresetKind::In1Hour,
            SchedulePresetKind::TodayEvening,
            SchedulePresetKind::TomorrowMorning,
            SchedulePresetKind::NextMonday,
        ]
    );
    let next_mon = utc_zoned(2026, 12, 21, 9, 0)?.timestamp().as_millisecond();
    assert_eq!(
        presets[4].scheduled_at_ms,
        u64::try_from(next_mon).unwrap_or(0)
    );

    // Wednesday 2026-12-16 19:00 UTC -> omits TodayEvening
    let night = utc_zoned(2026, 12, 16, 19, 0)?;
    let night_kinds: Vec<SchedulePresetKind> = build_schedule_presets(&night)
        .into_iter()
        .map(|p| p.kind)
        .collect();
    assert_eq!(
        night_kinds,
        vec![
            SchedulePresetKind::In30Minutes,
            SchedulePresetKind::In1Hour,
            SchedulePresetKind::TomorrowMorning,
            SchedulePresetKind::NextMonday,
        ]
    );
    Ok(())
}

#[test]
fn parse_schedule_time_handles_relative_hhmm_tomorrow_and_iso() -> Result<(), jiff::Error> {
    let now = utc_zoned(2026, 12, 16, 14, 0)?;
    let expect_ms = |y, m, d, h, min| -> Result<u64, jiff::Error> {
        let ms = utc_zoned(y, m, d, h, min)?.timestamp().as_millisecond();
        Ok(u64::try_from(ms).unwrap_or(0))
    };
    let cases = [
        ("+30m", (2026, 12, 16, 14, 30)),
        ("in 2h", (2026, 12, 16, 16, 0)),
        ("+1d", (2026, 12, 17, 14, 0)),
        ("18:30", (2026, 12, 16, 18, 30)),
        ("09:00", (2026, 12, 17, 9, 0)),
        ("tomorrow 08:15", (2026, 12, 17, 8, 15)),
        ("demain 08:15", (2026, 12, 17, 8, 15)),
        ("2026-12-20 09:00", (2026, 12, 20, 9, 0)),
        ("2026-12-20T09:00", (2026, 12, 20, 9, 0)),
    ];
    for (input, (y, m, d, h, min)) in cases {
        assert_eq!(
            parse_schedule_time(input, &now),
            Ok(expect_ms(y, m, d, h, min)?)
        );
    }
    assert_eq!(
        parse_schedule_time("2026-12-16 13:59", &now),
        Err(ScheduleTimeParseError::InThePast)
    );
    assert_eq!(
        parse_schedule_time("+0m", &now),
        Err(ScheduleTimeParseError::InThePast)
    );
    assert_eq!(
        parse_schedule_time("not-a-time", &now),
        Err(ScheduleTimeParseError::InvalidFormat)
    );
    Ok(())
}

#[test]
fn parse_schedule_time_rejects_out_of_range_relative_offsets_without_panicking()
-> Result<(), jiff::Error> {
    let now = utc_zoned(2026, 12, 16, 14, 0)?;
    for input in [
        "+99999999d",
        "+999999999h",
        "in 99999999999m",
        "+9223372036854775807d",
    ] {
        assert_eq!(
            parse_schedule_time(input, &now),
            Err(ScheduleTimeParseError::InvalidFormat),
            "expected InvalidFormat for {input}"
        );
    }
    Ok(())
}

#[test]
fn parse_schedule_command_arg_splits_time_and_message() -> Result<(), jiff::Error> {
    let now = utc_zoned(2026, 12, 16, 14, 0)?;
    assert_eq!(
        parse_schedule_command_arg("   ", &now),
        Ok(ScheduleCommandArg::Empty)
    );
    assert!(matches!(
        parse_schedule_command_arg("+30m", &now),
        Ok(ScheduleCommandArg::TimeOnly { .. })
    ));
    assert_eq!(
        parse_schedule_command_arg("+30m Hello team", &now),
        Ok(ScheduleCommandArg::TimeAndMessage {
            scheduled_at_ms: parse_schedule_time("+30m", &now).unwrap_or_default(),
            message: "Hello team".to_owned(),
        })
    );
    assert_eq!(
        parse_schedule_command_arg("in 2h Deploy now", &now),
        Ok(ScheduleCommandArg::TimeAndMessage {
            scheduled_at_ms: parse_schedule_time("in 2h", &now).unwrap_or_default(),
            message: "Deploy now".to_owned(),
        })
    );
    assert_eq!(
        parse_schedule_command_arg("2026-12-20 09:00 Monday kickoff", &now),
        Ok(ScheduleCommandArg::TimeAndMessage {
            scheduled_at_ms: parse_schedule_time("2026-12-20 09:00", &now).unwrap_or_default(),
            message: "Monday kickoff".to_owned(),
        })
    );
    assert_eq!(
        parse_schedule_command_arg("tomorrow 09:00 Good morning", &now),
        Ok(ScheduleCommandArg::TimeAndMessage {
            scheduled_at_ms: parse_schedule_time("tomorrow 09:00", &now).unwrap_or_default(),
            message: "Good morning".to_owned(),
        })
    );
    Ok(())
}
