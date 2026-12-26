//! Stable, editable temporal values shared by the PostgreSQL and TDS grids.
use time::{OffsetDateTime, PrimitiveDateTime, Time};

// SQL expects a two-digit hour. Keep whole seconds free of a decimal point
// and retain millisecond, microsecond or nanosecond precision as needed.
pub fn clock(t: Time) -> String {
    let (h, m, s, ns) = t.as_hms_nano();
    let base = format!("{h:02}:{m:02}:{s:02}");
    if ns == 0 {
        base
    } else if ns.is_multiple_of(1_000_000) {
        format!("{base}.{:03}", ns / 1_000_000)
    } else if ns.is_multiple_of(1_000) {
        format!("{base}.{:06}", ns / 1_000)
    } else {
        format!("{base}.{ns:09}")
    }
}

pub fn timestamp(t: PrimitiveDateTime) -> String {
    format!("{} {}", t.date(), clock(t.time()))
}

pub fn sql_server_offset(t: OffsetDateTime) -> String {
    let minutes = t.offset().whole_minutes();
    let sign = if minutes < 0 { '-' } else { '+' };
    let magnitude = minutes.unsigned_abs();
    format!(
        "{} {} {sign}{:02}:{:02}",
        t.date(),
        clock(t.time()),
        magnitude / 60,
        magnitude % 60
    )
}
