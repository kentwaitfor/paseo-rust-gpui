---
name: record-decision
description: "Write, change or review an architecture decision record (ADR) of paseo-rust-gpui in docs/adr. Helps to tell whether a choice needs one, to compare the options fairly, and to get the maintainer's decision."
---

# Record a decision

A record answers the question that comes up a year later: "Why is it like this, and may I change it?"
[docs/adr/README.md](../../../docs/adr/README.md) has the format and says who decides. This page is about writing a good
one.

## Does it need a record?

Yes, if undoing it later would touch many files, stored data or other people's work. Examples: a new boundary between
domains, a file format, a library that everything will lean on, a new way to connect a provider, or a lasting difference
from Paseo 0.22.4.

No, if it copies what Paseo does, if [the plan](../../../docs/port-plan.md) or an earlier record settles it, or if one
pull request could undo it. The description of the pull request is enough then.

## From question to decision

1. **Agree that the question is open.** A contributor starts with a proposal through
   [report-issue](../report-issue/SKILL.md) and waits for the `accepted` label. The maintainer can simply ask for a record.
2. **Read what exists**: the records, the decisions in the plan, and what [the trials](../../../docs/findings.md) showed.
3. **Copy [the template](../../../docs/adr/template.md)** to `docs/adr/<today>-<short-title>.md`. The status is `proposed`.
4. **Write it**, with the advice below.
5. **Run `node scripts/check.mjs`.** It checks the form of the records, not their sense.
6. **Open a pull request** with [open-pull-request](../open-pull-request/SKILL.md), titled like
   `docs: propose keeping terminals in their own process`. The discussion happens there.
7. **Wait for the maintainer.** If they accept or reject it in words, change the status in the same pull request. No
   approval by others, no silence and no finished code can stand in for that.

An AI tool may do all of this except decide. If the person it works for is not the maintainer, their yes is not the
maintainer's yes.

## Writing it well

- One question per record. If half of the answer could change without the other half, write two.
- Put in the facts that matter and where they come from: a measurement, a trial, a line in the documentation. Mark a
  guess as a guess.
- Give the options you turned down their best case. If nobody looked at any others, say that. Making some up afterwards
  is worse than a gap.
- Name the price of the choice. If there seems to be none, something is missing.
- "How to check it" names a test, a check or something a reviewer can see. "Be careful" is not a check.
- Leave out the steps for building it. They belong in pull requests and get old quickly.
- Write "the maintainer" or "a contributor", not names, and link only to pages that everybody can open.

## Changing one

Correct a wrong path or name directly. For a new answer to the old question, write a new record. Once it is accepted, the
old one gets the status `replaced by` with a link, and its text stays as it was. If the decision came from the plan, link
the new record from the plan's table.

## Reviewing one

Ask three things. Could somebody who was not there explain the choice? Would a supporter of another option feel
treated fairly? Would we notice if the code stopped following it? Report what is missing and leave the status alone.
