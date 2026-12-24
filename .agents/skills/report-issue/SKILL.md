---
name: report-issue
description: "Report a bug or suggest a change to paseo-rust-gpui: sort out whether it belongs here, check for an existing issue, and fill in the Bug or Proposal form without private details. Security problems go to a private report."
---

# Report an issue

A good issue saves its reader from asking back. Anybody can write one, with or without write access.

## Is this the right place?

| What it is | Where it goes |
| --- | --- |
| Somebody could be harmed by it: leaked keys, a way around a permission, running code from afar | The private report in [SECURITY.md](../../../SECURITY.md). Write nothing about it in public, not even a hint |
| The original Paseo 0.22.4 does the same | Not a bug here, because the port copies it. Real faults in it belong to [Paseo](https://github.com/getpaseo/paseo), once you have seen them there without this port |
| The port does something wrong, or differently from Paseo 0.22.4 | **Bug** form |
| An idea, a missing part, a task, unclear documentation | **Proposal** form |

Two pages may already have the answer: [the scope list](../../../docs/scope/README.md) says what is ported when, and
[the plan](../../../docs/port-plan.md) says what was decided.

## Has somebody reported it?

```sh
gh issue list --repo kentwaitfor/paseo-rust-gpui --state all --search "terminal empty restart"
```

Try two or three different words. If you find it, a comment with your new facts helps more than a second issue.

## Collect the facts

For a bug: the commit (`git rev-parse --short HEAD`), the system, and the shortest way to make it happen again. Try that
way once more before you write it down. Keep to test folders and made-up projects: AGENTS.md explains why the person's own
Paseo and live AI providers are off limits.

For a proposal: what is hard today and for whom. The idea comes second, and it may be rough.

An AI tool marks what it only suspects, says so when a fact is missing, and asks the person instead of guessing.

## Fill in the form

The questions are in [`.github/ISSUE_TEMPLATE`](../../../.github/ISSUE_TEMPLATE). The title is a plain sentence without
`fix:` or a tag, such as "Terminal stays empty after the daemon restarts".

Logs often carry names, folder paths and keys. Quote only the lines that show the problem and replace such values, for
example with `<path>`. Then search the draft:

```sh
PR_TITLE="Terminal stays empty ..." PR_BODY="$(cat issue.md)" node scripts/private-details.mjs
```

It was made for pull requests and says so in its output, but it reads any text. It misses some things, so check against
"Public text" in [AGENTS.md](../../../AGENTS.md) yourself.

## Send it

An AI tool shows the finished title and text first, and sends nothing before the person agrees.

- **In the browser, for everybody:** open the [bug form](https://github.com/kentwaitfor/paseo-rust-gpui/issues/new?template=bug.yml)
  or the [proposal form](https://github.com/kentwaitfor/paseo-rust-gpui/issues/new?template=proposal.yml) and paste the
  answers. GitHub sets the label.
- **With `gh`:** it knows no forms. Put each question of the form as a `###` heading above its answer, and run
  `gh issue create --repo kentwaitfor/paseo-rust-gpui --title "..." --body-file issue.md`. Add `--label bug` or
  `--label enhancement` only if you have the rights to set labels.

Set no other label. `accepted` is the maintainer's answer, and a pull request has to wait for it, even if the fix is
ready. Give the person the link, and tell them that this is the next step.
