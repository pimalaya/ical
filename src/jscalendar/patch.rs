//! # PatchObject
//!
//! The RFC 8984 1.4.9 patch: an unordered set of JSON pointers onto the values
//! they set, with `null` meaning "remove this member".
//!
//! A recurrence override is stored as the patch that turns the series into that
//! one instance (RFC 8984 4.3.5), so converting an overriding `VEVENT` needs
//! the difference between two converted objects ([`fold`]), and reading one
//! back needs the difference applied ([`unfold`]). Both live here.

use alloc::{
    borrow::ToOwned,
    format,
    string::{String, ToString},
    vec::Vec,
};

use serde_json::{Map, Value};

use crate::{
    jscalendar::{IcalJscalendarVersion, local},
    recur::IcalRecurDateTime,
};

/// The members an RFC 8984 recurrence override patch must not touch (4.3.5).
///
/// They belong to the series rather than to one instance, so a difference
/// falling on one of them is dropped rather than written into the override.
const UNPATCHABLE: [&str; 14] = [
    "@type",
    "excludedRecurrenceRules",
    "method",
    "privacy",
    "prodId",
    "recurrenceId",
    "recurrenceIdTimeZone",
    "recurrenceOverrides",
    "recurrenceRules",
    "relatedTo",
    "replyTo",
    "sentBy",
    "timeZones",
    "uid",
];

/// The same for JSCalendar 2.0 (bis draft 3.3.4), which lets an override
/// change what it relates to.
const UNPATCHABLE_V2: [&str; 11] = [
    "@type",
    "method",
    "organizerCalendarAddress",
    "privacy",
    "prodId",
    "recurrenceId",
    "recurrenceIdTimeZone",
    "recurrenceOverrides",
    "recurrenceRule",
    "sentBy",
    "uid",
];

/// The patch that turns `series` into the occurrence `over` stands for, `id`
/// being its recurrence id.
///
/// An occurrence naming no start is read at its recurrence id, so one whose
/// start is that of its series names it, though the two do not differ.
pub(crate) fn fold(
    series: &Map<String, Value>,
    id: &str,
    over: &Map<String, Value>,
    version: IcalJscalendarVersion,
) -> Map<String, Value> {
    let mut patch = diff(series, over, version);
    let inherited = inherited(series, id);

    for member in ["start", "due"] {
        let at = over.get(member);

        if let Some(at) = at.filter(|_| at != inherited.get(member)) {
            patch.insert(member.to_owned(), at.clone());
        }
    }

    patch
}

/// The occurrence of `series` a patch describes, `id` being its recurrence id.
pub(crate) fn unfold(
    series: &Map<String, Value>,
    id: &str,
    patch: &Map<String, Value>,
) -> Map<String, Value> {
    let mut occurrence = inherited(series, id);
    apply(&mut occurrence, patch);
    occurrence
}

/// What an occurrence is before its patch: its series, the start moved onto
/// the recurrence id (RFC 8984 4.3.5).
///
/// A Task with no start recurs on its due date (4.3.3), which moves instead.
/// One with both keeps the time between the two, as an occurrence of a `VTODO`
/// does.
fn inherited(series: &Map<String, Value>, id: &str) -> Map<String, Value> {
    let date = |member: &str| series.get(member).and_then(Value::as_str);
    let mut occurrence = series.clone();

    let (start, due) = match (date("start"), date("due")) {
        (Some(start), Some(due)) => (Some(id.to_owned()), moved(due, start, id)),
        (Some(_), None) => (Some(id.to_owned()), None),
        (None, Some(_)) => (None, Some(id.to_owned())),
        (None, None) => (None, None),
    };

    for (member, at) in [("start", start), ("due", due)] {
        if let Some(at) = at {
            occurrence.insert(member.to_owned(), Value::String(at));
        }
    }

    occurrence
}

/// A date-time as far from `to` as it was from `from`.
fn moved(at: &str, from: &str, to: &str) -> Option<String> {
    let seconds = |text: &str| local::parse(text).map(|at| at.seconds());
    let at = seconds(to)? + seconds(at)? - seconds(from)?;
    Some(local::text(IcalRecurDateTime::from_seconds(at)))
}

/// The patch that turns `base` into `over`.
///
/// Nested objects are walked so the patch names the smallest member that
/// actually changed, which is what makes an override readable; an array is
/// replaced whole, since RFC 8984 forbids a pointer into one.
///
/// JSCalendar 2.0 forbids a pointer onto a participant's `calendarAddress`
/// too, so an override that readdresses one replaces it whole.
fn diff(
    base: &Map<String, Value>,
    over: &Map<String, Value>,
    version: IcalJscalendarVersion,
) -> Map<String, Value> {
    let mut patch = Map::new();
    walk(base, over, "", &mut patch);

    let unpatchable: &[&str] = match version {
        IcalJscalendarVersion::V1_0 => &UNPATCHABLE,
        IcalJscalendarVersion::V2_0 => &UNPATCHABLE_V2,
    };

    patch.retain(|pointer, _| {
        let head = pointer.split('/').next().unwrap_or(pointer);
        !unpatchable.contains(&head)
    });

    if version == IcalJscalendarVersion::V1_0 {
        return patch;
    }

    let readdressed: Vec<String> = patch
        .keys()
        .filter_map(|pointer| pointer.strip_suffix("/calendarAddress"))
        .filter(|participant| {
            participant
                .strip_prefix("participants/")
                .is_some_and(|key| !key.contains('/'))
        })
        .map(str::to_owned)
        .collect();

    for participant in readdressed {
        let prefix = format!("{participant}/");
        patch.retain(|pointer, _| !pointer.starts_with(&prefix));

        let key = unescape(&participant["participants/".len()..]);
        let whole = over
            .get("participants")
            .and_then(|participants| participants.get(&key))
            .cloned()
            .unwrap_or(Value::Null);

        patch.insert(participant, whole);
    }

    patch
}

/// Apply a patch to an object, in place.
///
/// Liberal, as everything on the import side is: a pointer whose parent does
/// not exist is skipped rather than created, which is RFC 8984's second
/// validity condition read as a rule about what to ignore.
pub(crate) fn apply(target: &mut Map<String, Value>, patch: &Map<String, Value>) {
    // NOTE: A patch is unordered, but applying it must not be, or a member and
    // its parent would race. Shorter pointers first means a parent is always
    // set before anything reaching through it.
    let mut pointers: Vec<&String> = patch.keys().collect();
    pointers.sort_by_key(|pointer| (pointer.matches('/').count(), pointer.to_string()));

    for pointer in pointers {
        set(target, pointer, patch[pointer].clone());
    }
}

/// Whether an object holds a member at a pointer.
pub(crate) fn holds(target: &Map<String, Value>, pointer: &str) -> bool {
    let Some((head, rest)) = pointer.split_once('/') else {
        return target.contains_key(&unescape(pointer));
    };

    match target.get(&unescape(head)) {
        Some(Value::Object(inner)) => holds(inner, rest),
        _ => false,
    }
}

/// Collect the differences between two objects under one pointer prefix.
fn walk(
    base: &Map<String, Value>,
    over: &Map<String, Value>,
    prefix: &str,
    patch: &mut Map<String, Value>,
) {
    for (key, value) in over {
        let pointer = join(prefix, key);

        match (base.get(key), value) {
            (Some(old), _) if old == value => continue,
            // NOTE: An object that gains or changes members is compared member
            // by member; one that is emptied, and anything that is not an
            // object, is replaced whole.
            (Some(Value::Object(old)), Value::Object(new)) if !new.is_empty() => {
                walk(old, new, &pointer, patch)
            }
            _ => {
                patch.insert(pointer, value.clone());
            }
        }
    }

    for key in base.keys() {
        if !over.contains_key(key) {
            patch.insert(join(prefix, key), Value::Null);
        }
    }
}

/// Set (or, for a null value, remove) one pointer.
fn set(target: &mut Map<String, Value>, pointer: &str, value: Value) {
    let Some((head, rest)) = pointer.split_once('/') else {
        let key = unescape(pointer);

        match value {
            Value::Null => target.remove(&key),
            value => target.insert(key, value),
        };

        return;
    };

    let Some(Value::Object(inner)) = target.get_mut(&unescape(head)) else {
        return;
    };

    set(inner, rest, value);
}

/// One pointer segment appended to a prefix.
pub(crate) fn join(prefix: &str, key: &str) -> String {
    match prefix.is_empty() {
        true => escape(key),
        false => format!("{prefix}/{}", escape(key)),
    }
}

/// Apply the RFC 6901 escapes to one pointer segment.
fn escape(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

/// Undo the RFC 6901 escapes of one pointer segment.
pub(crate) fn unescape(segment: &str) -> String {
    match segment.contains('~') {
        true => segment.replace("~1", "/").replace("~0", "~"),
        false => segment.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use serde_json::json;

    use crate::jscalendar::{
        IcalJscalendarVersion,
        patch::{apply, diff},
    };

    fn object(value: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        value.as_object().expect("an object").clone()
    }

    #[test]
    fn names_the_smallest_member_that_changed() {
        let base = object(json!({
            "title": "Weekly", "start": "2024-01-01T09:00:00",
            "locations": {"1": {"@type": "Location", "name": "Room A"}}
        }));
        let over = object(json!({
            "title": "Weekly", "start": "2024-01-08T10:00:00",
            "locations": {"1": {"@type": "Location", "name": "Room B"}}
        }));

        assert_eq!(
            diff(&base, &over, IcalJscalendarVersion::V1_0),
            object(json!({
                "start": "2024-01-08T10:00:00",
                "locations/1/name": "Room B"
            }))
        );
    }

    #[test]
    fn removes_a_member_the_override_dropped() {
        let base = object(json!({"title": "Weekly", "description": "Bring notes"}));
        let over = object(json!({"title": "Weekly"}));

        assert_eq!(
            diff(&base, &over, IcalJscalendarVersion::V1_0),
            object(json!({"description": null}))
        );
    }

    #[test]
    fn leaves_what_belongs_to_the_series_alone() {
        let base = object(json!({"uid": "a", "recurrenceRules": [{"frequency": "daily"}]}));
        let over = object(json!({"uid": "b"}));

        assert!(diff(&base, &over, IcalJscalendarVersion::V1_0).is_empty());
    }

    #[test]
    fn replaces_an_array_whole() {
        let base = object(json!({"requestStatus": ["2.0;Success"]}));
        let over = object(json!({"requestStatus": ["2.0;Success", "3.7;Invalid"]}));

        assert_eq!(
            diff(&base, &over, IcalJscalendarVersion::V1_0),
            object(json!({"requestStatus": ["2.0;Success", "3.7;Invalid"]}))
        );
    }

    #[test]
    fn round_trips_through_apply() {
        let base = object(json!({
            "title": "Weekly", "start": "2024-01-01T09:00:00", "description": "Bring notes",
            "participants": {"1": {"@type": "Participant", "name": "Ada", "roles": {"attendee": true}}}
        }));
        let over = object(json!({
            "title": "Weekly", "start": "2024-01-08T10:00:00",
            "participants": {"1": {"@type": "Participant", "name": "Grace", "roles": {"attendee": true}}}
        }));

        let mut patched = base.clone();
        apply(
            &mut patched,
            &diff(&base, &over, IcalJscalendarVersion::V1_0),
        );

        assert_eq!(patched, over);
    }

    #[test]
    fn skips_a_pointer_whose_parent_is_missing() {
        let mut target = object(json!({"title": "Weekly"}));
        apply(&mut target, &object(json!({"locations/1/name": "Room B"})));

        assert_eq!(target, object(json!({"title": "Weekly"})));
    }

    #[test]
    fn escapes_a_key_holding_a_solidus() {
        let base = object(json!({"links": {}}));
        let over = object(json!({"links": {"a/b": {"href": "https://example.com"}}}));

        let patch = diff(&base, &over, IcalJscalendarVersion::V1_0);
        assert_eq!(patch.keys().next().map(String::as_str), Some("links/a~1b"));

        let mut patched = base.clone();
        apply(&mut patched, &patch);
        assert_eq!(patched, over);
    }

    #[test]
    fn replaces_a_participant_whole_when_its_address_changes() {
        let base = object(json!({"participants": {"2": {
            "calendarAddress": "mailto:bob@example.com", "name": "Bob", "roles": {"required": true}
        }}}));
        let over = object(json!({"participants": {"2": {
            "calendarAddress": "mailto:cy@example.com", "name": "Cy", "roles": {"required": true}
        }}}));

        // NOTE: 2.0 forbids a pointer onto `participants/*/calendarAddress`
        // (bis draft 3.3.4), so the participant goes whole.
        assert_eq!(
            diff(&base, &over, IcalJscalendarVersion::V2_0),
            object(json!({"participants/2": over["participants"]["2"]}))
        );
        assert_eq!(
            diff(&base, &over, IcalJscalendarVersion::V1_0),
            object(json!({
                "participants/2/calendarAddress": "mailto:cy@example.com",
                "participants/2/name": "Cy",
            }))
        );
    }

    #[test]
    fn lets_a_two_point_zero_override_change_its_relations() {
        let base = object(json!({"relatedTo": {"a": {"@type": "Relation"}}}));
        let over = object(json!({"relatedTo": {"b": {"@type": "Relation"}}}));

        assert!(diff(&base, &over, IcalJscalendarVersion::V1_0).is_empty());
        assert_eq!(
            diff(&base, &over, IcalJscalendarVersion::V2_0),
            object(json!({"relatedTo/b": {"@type": "Relation"}, "relatedTo/a": null}))
        );
    }
}
