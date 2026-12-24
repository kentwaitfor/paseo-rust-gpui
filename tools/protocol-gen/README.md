# protocol-gen

Builds the Rust message types from the published `@getpaseo/protocol` package. Needs Node 22.18 or later and `rustfmt`.

```sh
npm ci
npm run generate    # rewrites crates/paseo-protocol/src/generated
npm run compare     # checks the Rust crate against the original validator, message by message
npm run typecheck
```

`npm run compare` makes valid and damaged messages of every kind and fails if the two sides disagree. It uses seeds 1 and 8. Add `-- --seed 2` for a different set.

On a malformed web address, such as `from-the-future`, Paseo's validator throws where it should refuse the message. The comparison counts that as a refusal, so the port has to refuse it too, and shows how many there were as `threw`. Seed 8 makes one.

Fields that the daemon sends but its schema leaves out are listed in `UNDECLARED` in `src/load.ts`.

To move to a new Paseo release, change the pinned version in `package.json`, then generate and compare again.
