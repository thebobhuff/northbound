//! Built-in demo mailbox + calendars so the app and MCP server can be demoed
//! with zero credentials. Clearly fake data, seeded only into an empty store.

use crate::model::*;
use crate::store::Store;
use anyhow::Result;
use chrono::{Duration, TimeZone, Utc};

pub const DEMO_ACCOUNT: &str = "demo";

pub fn seed_demo(store: &Store) -> Result<()> {
    store.upsert_account(&Account {
        id: DEMO_ACCOUNT.into(),
        display_name: "Demo Account".into(),
        email: "you@example.com".into(),
        kind: AccountKind::Demo,
    })?;
    for (name, total, unread) in [
        ("Inbox", 5, 2),
        ("Sent", 1, 0),
        ("Drafts", 0, 0),
        ("Archive", 0, 0),
        ("Spam", 0, 0),
        ("Trash", 0, 0),
        ("Projects", 0, 0),
        ("Projects/2026", 0, 0),
    ] {
        store.upsert_folder(&Folder {
            account_id: DEMO_ACCOUNT.into(),
            name: name.into(),
            total,
            unread,
        })?;
    }

    let now = Utc::now();
    let msgs = vec![
        Message {
            id: "demo-1".into(),
            account_id: DEMO_ACCOUNT.into(),
            folder: "Inbox".into(),
            remote_id: None,
            sender: "design-team@example.com".into(),
            recipients: vec!["you@example.com".into()],
            subject: "Q3 launch page — HTML newsletter draft".into(),
            date: now - Duration::hours(1),
            body_text: "Hi! The launch page draft is attached in HTML. Highlights inside.".into(),
            body_html: Some(
                "<h2>Launch highlights</h2><p>Hi there,</p>\
                 <p>The <b>Q3 launch page</b> is ready for review. Key points:</p>\
                 <ul><li>New <i>animated</i> hero section</li>\
                 <li>Pricing table refreshed</li>\
                 <li>Read the <a href=\"https://example.com/launch\">full brief</a></li></ul>\
                 <blockquote>Design sign-off needed by Friday.</blockquote>\
                 <p><script>alert('this script is stripped by the sanitizer')</script>Thanks!</p>"
                    .into(),
            ),
            is_read: false,
            is_flagged: true,
            has_attachments: false,
        },
        Message {
            id: "demo-2".into(),
            account_id: DEMO_ACCOUNT.into(),
            folder: "Inbox".into(),
            remote_id: None,
            sender: "manager@example.com".into(),
            recipients: vec!["you@example.com".into()],
            subject: "Team sync moved to Teams".into(),
            date: now - Duration::hours(3),
            body_text: "Tomorrow's sync is a Teams meeting now — invite is on your calendar. Please RSVP.".into(),
            body_html: None,
            is_read: false,
            is_flagged: false,
            has_attachments: false,
        },
        Message {
            id: "demo-3".into(),
            account_id: DEMO_ACCOUNT.into(),
            folder: "Inbox".into(),
            remote_id: None,
            sender: "travel@example.com".into(),
            recipients: vec!["you@example.com".into()],
            subject: "Your trip itinerary".into(),
            date: now - Duration::days(1),
            body_text: "Flight confirmed. Check-in opens 24h before departure.".into(),
            body_html: Some("<p>Flight <b>confirmed</b>.</p><p>Check-in opens 24h before departure.</p>".into()),
            is_read: true,
            is_flagged: false,
            has_attachments: true,
        },
        Message {
            id: "demo-4".into(),
            account_id: DEMO_ACCOUNT.into(),
            folder: "Inbox".into(),
            remote_id: None,
            sender: "you@example.com".into(),
            recipients: vec!["design-team@example.com".into()],
            subject: "Re: Q3 launch page".into(),
            date: now - Duration::days(2),
            body_text: "Looks great — ship it.".into(),
            body_html: None,
            is_read: true,
            is_flagged: false,
            has_attachments: false,
        },
        Message {
            id: "demo-5".into(),
            account_id: DEMO_ACCOUNT.into(),
            folder: "Sent".into(),
            remote_id: None,
            sender: "you@example.com".into(),
            recipients: vec!["manager@example.com".into()],
            subject: "Weekly update".into(),
            date: now - Duration::days(2),
            body_text: "Weekly update attached in the thread.".into(),
            body_html: None,
            is_read: true,
            is_flagged: false,
            has_attachments: false,
        },
    ];
    for m in &msgs {
        store.upsert_message(m)?;
    }

    store.upsert_calendar(&Calendar {
        id: "demo-gcal".into(),
        account_id: DEMO_ACCOUNT.into(),
        name: "Personal (Google)".into(),
        source: CalendarSource::Google,
        color: "#34a853".into(),
    })?;
    store.upsert_calendar(&Calendar {
        id: "demo-m365".into(),
        account_id: DEMO_ACCOUNT.into(),
        name: "Work (M365)".into(),
        source: CalendarSource::Microsoft365,
        color: "#4f7cff".into(),
    })?;

    let today = Utc
        .with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
        .unwrap();
    use chrono::Datelike;
    let events = vec![
        CalendarEvent {
            id: "demo-ev-1".into(),
            calendar_id: "demo-m365".into(),
            title: "Team sync (Teams)".into(),
            start: today + Duration::hours(10),
            end: today + Duration::hours(11),
            all_day: false,
            location: None,
            description: Some("Weekly sync. Teams meeting — join link is on this event.".into()),
            organizer: Some("manager@example.com".into()),
            attendees: vec![Attendee {
                email: "you@example.com".into(),
                name: None,
                response: ResponseStatus::NeedsAction,
            }],
            my_response: ResponseStatus::NeedsAction,
            teams_join_url: Some("https://teams.microsoft.com/l/meetup-join/example".into()),
            is_online_meeting: true,
        },
        CalendarEvent {
            id: "demo-ev-2".into(),
            calendar_id: "demo-gcal".into(),
            title: "Dentist".into(),
            start: today + Duration::hours(14),
            end: today + Duration::hours(15),
            all_day: false,
            location: Some("Spring Dental".into()),
            description: None,
            organizer: None,
            attendees: vec![],
            my_response: ResponseStatus::Organizer,
            teams_join_url: None,
            is_online_meeting: false,
        },
        CalendarEvent {
            id: "demo-ev-3".into(),
            calendar_id: "demo-m365".into(),
            title: "Design review".into(),
            start: today + Duration::days(1) + Duration::hours(16),
            end: today + Duration::days(1) + Duration::hours(17),
            all_day: false,
            location: Some("Room 4".into()),
            description: Some("Bring the launch mockups.".into()),
            organizer: Some("design-team@example.com".into()),
            attendees: vec![],
            my_response: ResponseStatus::Accepted,
            teams_join_url: None,
            is_online_meeting: false,
        },
    ];
    for e in &events {
        store.upsert_event(e)?;
    }

    // A SHARED calendar (shared with the user by someone else) — part of the
    // unified view with its own toggle and color like any other calendar.
    store.upsert_calendar(&Calendar {
        id: "demo-family".into(),
        account_id: DEMO_ACCOUNT.into(),
        name: "Family (shared)".into(),
        source: CalendarSource::Google,
        color: "#e8a33d".into(),
    })?;
    store.upsert_event(&CalendarEvent {
        id: "demo-ev-4".into(),
        calendar_id: "demo-family".into(),
        title: "School concert".into(),
        start: today + Duration::hours(18),
        end: today + Duration::hours(19),
        all_day: false,
        location: Some("School auditorium".into()),
        description: Some("Shared family calendar event.".into()),
        organizer: Some("jesse@example.com".into()),
        attendees: vec![],
        my_response: ResponseStatus::Accepted,
        teams_join_url: None,
        is_online_meeting: false,
    })?;

    // Demo contacts for the People view.
    for (id, name, email, org, groups) in [
        ("demo-contact-1", "Pat Manager", "manager@example.com", Some("Example Corp"), vec!["Team"]),
        ("demo-contact-2", "Dana Designer", "design-team@example.com", Some("Example Corp"), vec!["Team", "Design"]),
        ("demo-contact-3", "Travel Desk", "travel@example.com", None, vec!["Vendors"]),
    ] {
        store.upsert_contact(&crate::contacts::Contact {
            id: id.into(),
            name: name.into(),
            emails: vec![email.into()],
            phones: vec![],
            org: org.map(|o| o.into()),
            notes: String::new(),
            groups: groups.into_iter().map(|g| g.into()).collect(),
            source: "local".into(),
            remote_id: None,
            custom: Default::default(),
            updated_at: now,
        })?;
    }

    // A demo signature for the demo account (auto-appended to new mail).
    let _ = store.set_signature(
        crate::signatures::Signature {
            account_id: DEMO_ACCOUNT.into(),
            name: "Default".into(),
            html: "<p>— Demo User<br>Sent from Northbound</p>".into(),
            is_default: true,
        },
        true,
    );
    Ok(())
}
