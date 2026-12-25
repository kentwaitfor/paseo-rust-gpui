//! The messages in which daemons before 0.15.0 tell of changes.

use paseo_content::changes::Kind;
use paseo_content::diff::{Body, Change, File, Hunk, Line, Piece, Span};
use paseo_protocol::{
    CheckoutCommitsListResponsePayloadCommitsItemFilesItem as AboutFile,
    CheckoutCommitsListResponsePayloadCommitsItemFilesItemStatus as FileStatus,
    CheckoutDiffGetResponsePayloadError, CheckoutDiffGetResponsePayloadErrorCode,
    CheckoutDiffGetResponsePayloadFilesItem as WireFile,
    CheckoutDiffGetResponsePayloadFilesItemHunksItem as WireHunk,
    CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItem as WireLine,
    CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItemType as WireKind,
    CheckoutDiffGetResponsePayloadFilesItemStatus as WireStatus, DiffErrorCode,
    SessionOutboundMessage,
};

use crate::changes::Problem;
use crate::revision::Told;

pub(crate) fn read(message: &SessionOutboundMessage) -> Option<Told> {
    let (files, error, is_too_large) = match message {
        SessionOutboundMessage::SubscribeCheckoutDiffResponse(answer) => {
            let payload = &answer.payload;
            (&payload.files, &payload.error, payload.diff_too_large)
        }
        SessionOutboundMessage::CheckoutDiffUpdate(update) => {
            let payload = &update.payload;
            (&payload.files, &payload.error, payload.diff_too_large)
        }
        _ => return None,
    };
    Some(match error {
        Some(error) => Told::Failed(problem(error)),
        None => Told::Files {
            files: files.iter().map(|wire| file(wire).into()).collect(),
            is_too_large: is_too_large == Some(true),
        },
    })
}

fn problem(error: &CheckoutDiffGetResponsePayloadError) -> Problem {
    let code = match error.code {
        CheckoutDiffGetResponsePayloadErrorCode::NOTGITREPO => DiffErrorCode::NOTGITREPO,
        _ => DiffErrorCode::UNKNOWN,
    };
    Problem::new(code, &error.message)
}

/// A changed file from a message, also one of a single commit.
pub fn file(wire: &WireFile) -> File {
    File {
        path: wire.path.clone(),
        old_path: wire.old_path.clone(),
        change: if wire.is_new {
            Change::Added
        } else if wire.is_deleted {
            Change::Deleted
        } else {
            Change::Modified
        },
        additions: wire.additions.0 as u64,
        deletions: wire.deletions.0 as u64,
        body: match wire.status {
            Some(WireStatus::Binary) => Body::Binary,
            Some(WireStatus::TooLarge) => Body::TooLarge,
            Some(WireStatus::Ok) | None => Body::Hunks(wire.hunks.iter().map(hunk).collect()),
        },
    }
}

/// What to show of a file in a commit when the daemon has no text of it.
pub fn file_without_text(about: &AboutFile) -> File {
    File {
        path: about.path.clone(),
        old_path: None,
        change: match about.status {
            Some(FileStatus::Added) => Change::Added,
            Some(FileStatus::Deleted) => Change::Deleted,
            Some(FileStatus::Modified | FileStatus::Renamed) | None => Change::Modified,
        },
        additions: about.additions.0 as u64,
        deletions: about.deletions.0 as u64,
        body: Body::Binary,
    }
}

fn hunk(wire: &WireHunk) -> Hunk {
    let span = |start: f64, count: f64| Span {
        start: start as u64,
        count: count as u64,
    };
    Hunk {
        old: span(wire.old_start.0, wire.old_count.0),
        new: span(wire.new_start.0, wire.new_count.0),
        lines: wire.lines.iter().map(line).collect(),
    }
}

fn line(wire: &WireLine) -> Line {
    let tokens = wire.tokens.iter().flatten();
    let pieces = tokens
        .filter(|token| !token.text.is_empty())
        .map(|token| Piece {
            length: token.text.len(),
            style: token.style.clone(),
        });
    let pieces: Vec<_> = pieces.collect();
    let text: String = wire
        .tokens
        .iter()
        .flatten()
        .map(|token| &*token.text)
        .collect();
    Line {
        kind: match wire.r#type {
            WireKind::Add => Kind::Added,
            WireKind::Remove => Kind::Removed,
            WireKind::Context => Kind::Context,
            WireKind::Header => Kind::Header,
        },
        // Colors that belong to another text say nothing about this one.
        pieces: if text == wire.content { pieces } else { vec![] },
        text: wire.content.clone(),
    }
}
