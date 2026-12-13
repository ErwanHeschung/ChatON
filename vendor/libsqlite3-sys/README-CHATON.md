# libsqlite3-sys 0.36.0, patched for ChatON

`core` and `app/src-tauri` replace crates.io's libsqlite3-sys with this copy
(`[patch.crates-io]`). One change: the bundled build compiles
[SQLite3 Multiple Ciphers](https://github.com/utelle/SQLite3MultipleCiphers)
(crate `sqlite3mc-src`, pinned) instead of plain SQLite, so the local
database is encrypted (`spec/security.md`) without OpenSSL, which would clash
with the BoringSSL inside WebRTC. The change is in `build.rs`, marked `ChatON`.
`sqlite3/sqlite3.c` and `sqlcipher/` are removed: never compiled here.

`sqlite3mc-src` 207.1.0 was checked byte for byte against the upstream release
(`sqlite3mc-2.7.1-sqlite-3.54.1-amalgamation.zip`): `sqlite3mc_amalgamation.c`,
`.h` and `sqlite3ext.h` are identical.

To update: when nostr-sqlite moves to another rusqlite, copy that version's
libsqlite3-sys here, redo the `build.rs` change and the build-dependency, and
recheck a new `sqlite3mc-src` against its upstream release.
