# paseo-protocol

The messages that Paseo clients and daemons exchange, as Rust types. They match Paseo 0.22.4.

- `src/generated` is written by `tools/protocol-gen`. Do not edit it by hand.
- `codec::decode` checks a message against the original's rules and then reads it. `codec::encode` writes one.
- Items of an unknown kind inside a list are skipped, as the original does. Anywhere else they fail the message.

`cargo test -p paseo-protocol` reads every message recorded in `parity/captures`, writes it back and compares the two.

Known difference: `activity_log.timestamp` accepts ISO dates only. The original accepts whatever JavaScript's `Date` can parse.
