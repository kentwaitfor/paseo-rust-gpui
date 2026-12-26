//! What an agent gets.

use paseo_content::changes::Kind;
use paseo_content::diff::{Body, File, Hunk, Line, Side, Spot};
use paseo_protocol::{
    ReviewAttachment, ReviewAttachmentComment, ReviewAttachmentCommentContext,
    ReviewAttachmentCommentSide, ReviewAttachmentContextLine, ReviewAttachmentContextLineType,
    ReviewAttachmentMode,
};

use crate::comment::Comment;

/// How many lines before and after its own go with a comment.
const AROUND: usize = 3;

/// The changes that the comments are about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub folder: String,
    pub mode: ReviewAttachmentMode,
    pub base: Option<String>,
}

/// None if no comment has its line any more. Those that do not have one are left out.
pub fn attachment<'a>(
    about: &About,
    comments: &[Comment],
    files: impl Iterator<Item = &'a File> + Clone,
) -> Option<ReviewAttachment> {
    let comments = comments.iter().filter_map(|comment| {
        let mut files = files.clone();
        let file = files.find(|file| file.path == comment.spot.path)?;
        Some(ReviewAttachmentComment {
            file_path: comment.spot.path.clone(),
            side: match comment.spot.side {
                Side::Old => ReviewAttachmentCommentSide::Old,
                Side::New => ReviewAttachmentCommentSide::New,
            },
            line_number: comment.spot.number.cast_signed(),
            body: comment.text.clone(),
            context: context(file, &comment.spot)?,
        })
    });
    let comments: Vec<_> = comments.collect();
    if comments.is_empty() {
        return None;
    }
    let base = about.base.as_deref().unwrap_or_default().trim();
    Some(ReviewAttachment {
        r#type: Default::default(),
        mime_type: Default::default(),
        cwd: about.folder.clone(),
        mode: about.mode,
        base_ref: Some((!base.is_empty()).then(|| base.to_owned())),
        comments,
    })
}

fn context(file: &File, spot: &Spot) -> Option<ReviewAttachmentCommentContext> {
    let Body::Hunks(hunks) = &file.body else {
        return None;
    };
    hunks.iter().find_map(|hunk| {
        let lines: Vec<_> = lines(hunk).collect();
        let at = lines.iter().position(|(numbers, _)| {
            let [old, new] = numbers;
            let number = match spot.side {
                Side::Old => old,
                Side::New => new,
            };
            *number == Some(spot.number)
        })?;
        let near = at.saturating_sub(AROUND)..(at + AROUND + 1).min(lines.len());
        let is_header = |line: &&Line| line.kind == Kind::Header;
        let header = hunk.lines.iter().find(is_header);
        Some(ReviewAttachmentCommentContext {
            hunk_header: header.map_or("@@", |line| &line.text).to_owned(),
            target_line: wire(lines[at])?,
            lines: lines[near].iter().copied().filter_map(wire).collect(),
        })
    })
}

type Numbered<'a> = ([Option<u64>; 2], &'a Line);

fn lines(hunk: &Hunk) -> impl Iterator<Item = Numbered<'_>> {
    hunk.numbers().zip(&hunk.lines)
}

fn wire(([old, new], line): Numbered<'_>) -> Option<ReviewAttachmentContextLine> {
    Some(ReviewAttachmentContextLine {
        old_line_number: old.map(u64::cast_signed),
        new_line_number: new.map(u64::cast_signed),
        r#type: match line.kind {
            Kind::Header => return None,
            Kind::Added => ReviewAttachmentContextLineType::Add,
            Kind::Removed => ReviewAttachmentContextLineType::Remove,
            Kind::Context => ReviewAttachmentContextLineType::Context,
        },
        content: line.text.clone(),
    })
}
