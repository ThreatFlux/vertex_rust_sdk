# Migrating timestamps to Jiff (1.0)

Version 1.0.0 replaced chrono with [Jiff](https://docs.rs/jiff). This guide is for
code that upgrades from 0.x.

## Public types

The creation, update and expiry times of context caches and Claude's
`MessageResponse::created_at` use `threatflux_vertex_rust_sdk::Timestamp`, a
re-export of `jiff::Timestamp`. Create a value in one of these ways:

- `Timestamp::now()`
- Parse an RFC 3339 string.
- `Timestamp::from_second`, which can fail.

## Differences from chrono

- `as_second()` truncates fractional instants before the Unix epoch toward zero.
  chrono's `timestamp()` rounded them down.
- A leap second of 60 is accepted and becomes 59. Its fractional digits are kept.
- Invalid dates and times without an offset are refused.

The JSON format is still RFC 3339. Offsets and nanoseconds are read, and values are
written in UTC with their fractional precision.

## Removed dependency

The unused `gcp_auth` dependency was removed. No sign-in method changed.
