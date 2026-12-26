# Where Paseo's code went

The map says which part of the port belongs to which part of Paseo 0.22.4. When Paseo changes, it shows where to look here.
It names folders and files, never lines.

| File | What is in it |
| --- | --- |
| [map.txt](map.txt) | The parts, such as "Claude" or "Chat", with Paseo's files and ours for each |
| [exact-copies.tsv](exact-copies.tsv) | What was taken from one file of Paseo without changing it |
| [paseo-files.txt](paseo-files.txt) | The names of Paseo's files, so that the check needs no copy of Paseo |

## Look something up

```sh
node scripts/upstream-map.mjs look-up packages/app/src/types/stream.ts
```

It prints the part, our folders for it, and copies of that file. Without paths it reads one from each line of its input,
such as the output of `git diff --name-only` in a clone of Paseo. "No part" means that the file is new in Paseo or was
moved.

## The map

```text
## App

### Notifications
note A sentence that the look-up shows too.
paseo packages/app/src/push-notifications/
paseo packages/app/src/utils/os-notifications*
ours  clients/paseo-notifications/
```

`##` starts an area and `###` a part. A path is one of three things:

- `folder/`: everything in the folder
- `folder/file.rs`: this file
- `folder/start*`: everything that starts like this, folders included

`coming` in place of `ours` is for what somebody is still working on. The line may fit nothing, so the map is right
before and after that work goes in. Once it fits a file, the check asks for `ours` instead, but does not fail. Take the
line out if the work is given up. Paseo's side has no such word.

**If several fit a file, the longest decides.** The order of the lines means nothing. So `connections/relay*` can belong
to another part than the rest of `connections/`.

| Area | Parts |
| --- | --- |
| Daemon, Shared, App | Ported, or on the way |
| Later | [Come in the last phase](https://github.com/kentwaitfor/paseo-rust-gpui/issues/758) |
| Left out | [Are not ported](https://github.com/kentwaitfor/paseo-rust-gpui/issues/759), or are only about building Paseo |
| Only ours | Have nothing like them in Paseo |

A part counts as ported once its code is in `main`. So "Usage of accounts" stays under Later until the screens for it are
there, and then moves to App.

Name folders where you can, so that new files need no new line. Some folders hold files of many parts, such as Paseo's
`packages/app/src/utils` and our `crates/paseo-daemon/src/adapters`. There, name the files. Never give such a folder of
Paseo to one part as a whole, because new files in it would then go unnoticed.

## When the check fails

`node scripts/upstream-map.mjs` checks the map. Each fault says what to do.

| Fault | What to do |
| --- | --- |
| A file or folder belongs to no part | Add the line that the message shows, below the part that it is about. The part it names is only a guess from the name |
| A line fits no file here | The file or folder moved or is gone. Correct the line, or take it out |
| A line decides about no file | Longer lines cover all of it. Take it out |
| A copy is not here | Correct its path in `exact-copies.tsv`, or take the line out |
| The list has to be made again | See below |

The check can't notice a file in the wrong part. Only reading helps there, so correct the map when you see one.

## Exact copies

The columns are our file, Paseo's file, the ID that Git gives to Paseo's file in 0.22.4, and how it was taken:

- `whole`: our file is the same, byte for byte
- `part`: our file holds a piece of Paseo's file, such as a list or a text
- `built`: our file is what Paseo's build makes of this file and others

If `git rev-parse <version>:<path>` gives another ID in a clone of Paseo, the copy has to be looked at again.

## Make the list

A folder that is left out as a whole is one line with the number of its files. All others are there with each file.
`%40` stands for `@`, because a name such as `icon%402x.png` would look like an email address to the search for private details.

```sh
git clone --filter=blob:none --no-checkout https://github.com/getpaseo/paseo <folder>
git -C <folder> ls-tree -r --name-only v0.22.4 | node scripts/upstream-map.mjs list > paseo-files.new
mv paseo-files.new docs/upstream/paseo-files.txt
```
