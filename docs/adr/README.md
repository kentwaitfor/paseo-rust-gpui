# Decision records

One page for each lasting choice about how the port is built. [The plan](../port-plan.md) keeps the decisions it already
lists. New ones, and changes to those, are written here.

## Form

A record is a file `<date>-<short-title>.md` in this folder, such as `2026-12-24-keep-terminals-in-their-own-process.md`.
The date is the day it was first proposed. The name never changes, so links to it keep working. Start from
[template.md](template.md) and keep its five headings.

The line under the title says where the record stands:

| Line | Meaning |
| --- | --- |
| `Status: proposed` | Open for discussion. Nothing may rely on it |
| `Status: accepted` | Decided. The code follows it, or is on the way there |
| `Status: rejected, because <reason>` | Decided against, and kept so that the question need not come up again |
| `Status: replaced by [<title>](<file>)` | A newer record has the answer |

`grep -r '^Status:' docs/adr` lists them all. `node scripts/check.mjs` checks the form.

## Who decides

Everybody may propose a record, in the way [CONTRIBUTING.md](../../CONTRIBUTING.md) describes. The maintainer decides, in
words, in the issue or the pull request. A record that is merged as `proposed` is still only a proposal.
