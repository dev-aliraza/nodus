//! Doc cards on the board (spec 24): putting a file's card up, or finding
//! the one it has, moving and opening it, and taking it off. The file is
//! never touched here; the core reads and follows it.

use std::path::{Component, Path, PathBuf};

use nodus_domain::{
    BoardDoc, BoardNode, DocAnchor, DocBy, DocComment, DocReply, MAX_COMMENT, MAX_REPLIES, MAX_THREADS, anchor_line,
    claude_title, cut_comment, is_markdown, js,
};
use nodus_store::BoardState;
use serde::Deserialize;
use serde_json::Map;

use crate::geometry::{Point, Size, dock_rect, find_free_spot};
use crate::notes::obstacles;
use crate::{Board, BoardError};

/// DOC-031: the bounds of an open doc's text, once resized.
pub const DOC_MIN_W: f64 = 420.0;
pub const DOC_MAX_W: f64 = 2400.0;
pub const DOC_MIN_H: f64 = 320.0;
pub const DOC_MAX_H: f64 = 1800.0;

const DOC_SIZE: Size = Size {
    w: BoardDoc::W,
    h: BoardDoc::H,
};

/// Why a doc couldn't be put up or changed, in the words the window shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocError {
    #[error("path is required")]
    NoPath,
    /// DOC-005.
    #[error("{0} isn’t a markdown file (.md)")]
    NotMarkdown(String),
    /// DOC-005.
    #[error("{0} is outside this project")]
    Outside(String),
    /// DOC-001.
    #[error("That path is too long")]
    TooLong,
    /// DOC-001.
    #[error("This board already has 200 docs")]
    TooMany,
    /// DOC-004.
    #[error("That doc is gone")]
    Gone,
    /// DOC-004.
    #[error("That comment is gone")]
    CommentGone,
    /// DOC-112, DOC-115: a comment or a reply of nothing.
    #[error("Say something in text")]
    NothingSaid,
    /// DOC-110.
    #[error("This doc already has 200 comments")]
    TooManyComments,
    /// DOC-110.
    #[error("This thread already has 50 replies")]
    TooManyReplies,
}

/// Whether a doc's card was put up just now, or was there already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocCard {
    New,
    Existing,
}

impl DocCard {
    /// As the tools answer it (DOC-130): `new` or `existing`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Existing => "existing",
        }
    }
}

/// A file's card, as [`Board::put_doc`] leaves it.
#[derive(Debug, Clone, PartialEq)]
pub struct PutDoc {
    pub doc: BoardDoc,
    pub card: DocCard,
}

/// What `docs:change` may change about a doc (DOC-004).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct DocPatch {
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub w: Option<f64>,
    #[serde(default)]
    pub h: Option<f64>,
    #[serde(default)]
    pub expanded: Option<bool>,
}

/// `path`'s parts with `.` and `..` worked out, none for one that climbs
/// above where it starts.
fn lexical(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::Normal(name) => out.push(name),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

/// The real place of a path that may not be there yet: its nearest
/// ancestor that is, symbolic links resolved, and the rest after it.
fn resolved(path: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(at) {
            return Some(rest.iter().rev().fold(real, |p, name| p.join(name)));
        }
        rest.push(at.file_name()?.to_owned());
        at = at.parent()?;
    }
}

/// DOC-005: a doc's path as a board keeps it, relative to the project's
/// `folder` with `/` between its parts: a relative path as given, or an
/// absolute one inside the folder. It must name a markdown file and stay
/// inside the folder, `..` and symbolic links included.
pub fn doc_path(folder: &Path, given: &str) -> Result<String, DocError> {
    let given = js::trim(given);
    if given.is_empty() {
        return Err(DocError::NoPath);
    }
    let outside = || DocError::Outside(given.to_owned());
    let as_given = Path::new(given);
    let relative = if as_given.is_absolute() {
        let real_folder = std::fs::canonicalize(folder).ok();
        lexical_absolute(as_given)
            .and_then(|p| {
                p.strip_prefix(folder)
                    .ok()
                    .map(Path::to_path_buf)
                    .or_else(|| {
                        real_folder
                            .as_deref()
                            .and_then(|f| p.strip_prefix(f).ok())
                            .map(Path::to_path_buf)
                    })
                    .or_else(|| {
                        resolved(&p).and_then(|r| r.strip_prefix(real_folder.as_deref()?).ok().map(Path::to_path_buf))
                    })
            })
            .ok_or_else(outside)?
    } else {
        lexical(as_given).ok_or_else(outside)?
    };
    let parts: Vec<String> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let path = parts.join("/");
    if path.is_empty() {
        return Err(outside());
    }
    if !is_markdown(&path) {
        return Err(DocError::NotMarkdown(given.to_owned()));
    }
    if js::utf16_len(&path) > BoardDoc::MAX_PATH {
        return Err(DocError::TooLong);
    }
    // Symbolic links on the way may lead out of the folder.
    if let (Ok(real_folder), Some(real)) = (std::fs::canonicalize(folder), resolved(&folder.join(&relative)))
        && (!real.starts_with(&real_folder) || real == real_folder)
    {
        return Err(outside());
    }
    Ok(path)
}

/// An absolute path with `.` and `..` worked out.
fn lexical_absolute(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

/// The doc that holds `path` on a board, if one does (DOC-001).
pub fn doc_of_path<'a>(board: &'a BoardState, path: &str) -> Option<&'a BoardDoc> {
    board.docs.values().find(|d| d.path == path)
}

/// Where a new doc goes: `at` (its top left), moved to the nearest spot
/// clear of what's on the board and the dock (NOTE-005).
pub fn place_doc(board: &BoardState, at: Point) -> Point {
    let obstacles = obstacles(board, None);
    let at = Point {
        x: js::round(at.x),
        y: js::round(at.y),
    };
    let spot = find_free_spot(at, &obstacles, Some(dock_rect(board.archive)), DOC_SIZE);
    Point {
        x: js::round(spot.x),
        y: js::round(spot.y),
    }
}

/// Puts a file's card on a board in hand (DOC-001, DOC-005), or finds the
/// one it has. `path` is already as [`doc_path`] gives it.
pub fn put_doc(
    board: &mut BoardState,
    path: &str,
    at: Point,
    from: Option<&str>,
    now: f64,
) -> Result<PutDoc, DocError> {
    if let Some(doc) = doc_of_path(board, path) {
        return Ok(PutDoc {
            doc: doc.clone(),
            card: DocCard::Existing,
        });
    }
    if board.docs.values().count() >= BoardDoc::MAX {
        return Err(DocError::TooMany);
    }
    let spot = place_doc(board, at);
    let doc = BoardDoc {
        id: uuid::Uuid::new_v4().to_string(),
        path: path.to_owned(),
        x: spot.x,
        y: spot.y,
        expanded: None,
        w: None,
        h: None,
        session_id: None,
        from: from.filter(|f| !f.is_empty()).map(str::to_owned),
        comments: Vec::new(),
        created_at: now,
        extra: Map::new(),
    };
    board.docs.insert(doc.id.clone(), doc.clone());
    Ok(PutDoc {
        doc,
        card: DocCard::New,
    })
}

/// `docs:change` on a board in hand: moved (rounded), opened or folded,
/// resized within bounds (DOC-001, DOC-031).
pub fn change_doc(board: &mut BoardState, id: &str, patch: &DocPatch) -> Result<BoardDoc, DocError> {
    let doc = board.docs.get_mut(id).ok_or(DocError::Gone)?;
    patch_doc(doc, patch);
    Ok(doc.clone())
}

/// A patch on a doc in hand: its spot rounded, its open size rounded and
/// kept within DOC-001's bounds, `expanded` left out unless it's open.
pub fn patch_doc(doc: &mut BoardDoc, patch: &DocPatch) {
    let finite = |v: Option<f64>| v.filter(|n| n.is_finite());
    if let Some(x) = finite(patch.x) {
        doc.x = js::round(x);
    }
    if let Some(y) = finite(patch.y) {
        doc.y = js::round(y);
    }
    if let Some(w) = finite(patch.w) {
        doc.w = Some(js::round(w.clamp(DOC_MIN_W, DOC_MAX_W)));
    }
    if let Some(h) = finite(patch.h) {
        doc.h = Some(js::round(h.clamp(DOC_MIN_H, DOC_MAX_H)));
    }
    if let Some(expanded) = patch.expanded {
        doc.expanded = expanded.then_some(true);
    }
}

/// DOC-027: takes docs off a board in hand, with the links and group places
/// they held. Their files stay as they are.
pub fn remove_docs(board: &mut BoardState, ids: &[String]) -> Vec<BoardDoc> {
    let gone: Vec<BoardDoc> = ids.iter().filter_map(|id| board.docs.shift_remove(id)).collect();
    if !gone.is_empty() {
        crate::shapes::prune_links(board);
        crate::frames::prune_groups(board);
    }
    // DOC-027: its Claude's node goes with it, as a view's brain's does;
    // its transcript stays, hidden from discovery.
    for claude in gone.iter().filter_map(|d| d.session_id.as_deref()) {
        if board.nodes.shift_remove(claude).is_some() && !board.hidden.iter().any(|h| h == claude) {
            board.hidden.push(claude.to_owned());
        }
    }
    gone
}

/// DOC-002, DOC-081: a doc's Claude's node, kept in the board's cards but
/// not drawn (DOC-083), and the doc given its session. Gives the session
/// the doc had before, to put back if this one can't start; none when the
/// doc is gone.
pub fn give_claude(board: &mut BoardState, doc_id: &str, session_id: &str, now: f64) -> Option<Option<String>> {
    let doc = board.docs.get_mut(doc_id)?;
    let mut node = BoardNode {
        session_id: session_id.to_owned(),
        kind: None,
        x: doc.x,
        y: doc.y,
        archived: false,
        title: Some(claude_title(&doc.path)),
        parents: None,
        created_by_app: Some(true),
        run_of: None,
        expanded: None,
        view_of: None,
        // DOC-080: in auto mode, as the board's sessions and brains are.
        auto_mode: Some(true),
        from_view: None,
        created_at: now,
        w: None,
        h: None,
        archived_at: None,
        section_id: None,
        extra: Map::new(),
    };
    node.set_doc_of(Some(doc_id));
    let previous = doc.session_id.replace(session_id.to_owned());
    board.nodes.insert(session_id.to_owned(), node);
    Some(previous)
}

/// A doc's Claude that couldn't start: its node goes, and the doc gets
/// back the session it had before (DOC-081).
pub fn take_back_claude(board: &mut BoardState, doc_id: &str, session_id: &str, previous: Option<String>) {
    board.nodes.shift_remove(session_id);
    if let Some(doc) = board.docs.get_mut(doc_id)
        && doc.session_id.as_deref() == Some(session_id)
    {
        doc.session_id = previous;
    }
}

/// DOC-080: a doc's Claude's node, while the doc and its node are there.
pub fn claude_node<'a>(board: &'a BoardState, doc_id: &str) -> Option<&'a BoardNode> {
    let id = board.docs.get(doc_id)?.session_id.as_deref()?;
    board.nodes.get(id).filter(|n| n.doc_of().as_deref() == Some(doc_id))
}

/// DOC-115: the doc whose Claude a session is, while it's that doc's.
pub fn doc_of_claude<'a>(board: &'a BoardState, session_id: &str) -> Option<&'a BoardDoc> {
    let doc = board.docs.get(&board.nodes.get(session_id)?.doc_of()?)?;
    (doc.session_id.as_deref() == Some(session_id)).then_some(doc)
}

/// A comment or a reply as it's kept (DOC-110): trimmed, up to 4000 units,
/// and not nothing.
fn said(text: &str) -> Result<String, DocError> {
    let text = js::trim(text);
    if text.is_empty() {
        return Err(DocError::NothingSaid);
    }
    Ok(cut_comment(text, MAX_COMMENT))
}

/// `docs:comment` on a board in hand (DOC-110, DOC-112): a new thread on
/// the words `anchor` holds, after the others.
pub fn add_comment(
    board: &mut BoardState,
    doc_id: &str,
    anchor: &DocAnchor,
    text: &str,
    now: f64,
) -> Result<DocComment, DocError> {
    let doc = board.docs.get_mut(doc_id).ok_or(DocError::Gone)?;
    let text = said(text)?;
    let anchor = anchor.kept();
    if anchor.text.is_empty() {
        return Err(DocError::NothingSaid);
    }
    if doc.comments.len() >= MAX_THREADS {
        return Err(DocError::TooManyComments);
    }
    let comment = DocComment {
        id: uuid::Uuid::new_v4().to_string(),
        anchor,
        text,
        at: now,
        replies: Vec::new(),
    };
    doc.comments.push(comment.clone());
    Ok(comment)
}

/// `docs:reply` on a board in hand (DOC-110, DOC-112, DOC-115): a reply
/// at the end of a thread, the user's or its Claude's.
pub fn reply_to_comment(
    board: &mut BoardState,
    doc_id: &str,
    comment_id: &str,
    by: DocBy,
    text: &str,
    now: f64,
) -> Result<DocComment, DocError> {
    let doc = board.docs.get_mut(doc_id).ok_or(DocError::Gone)?;
    let comment = doc
        .comments
        .iter_mut()
        .find(|c| c.id == comment_id)
        .ok_or(DocError::CommentGone)?;
    let text = said(text)?;
    if comment.replies.len() >= MAX_REPLIES {
        return Err(DocError::TooManyReplies);
    }
    comment.replies.push(DocReply { by, text, at: now });
    Ok(comment.clone())
}

/// `docs:resolve` on a board in hand (DOC-116): the thread goes.
pub fn resolve_comment(board: &mut BoardState, doc_id: &str, comment_id: &str) -> Result<(), DocError> {
    let doc = board.docs.get_mut(doc_id).ok_or(DocError::Gone)?;
    let before = doc.comments.len();
    doc.comments.retain(|c| c.id != comment_id);
    if doc.comments.len() == before {
        return Err(DocError::CommentGone);
    }
    Ok(())
}

/// DOC-114: each thread's words found again in `text`, the doc's text as
/// saved, and its `line` kept where they are now. Whether any moved.
pub fn place_comments(board: &mut BoardState, doc_id: &str, text: &str) -> bool {
    let Some(doc) = board.docs.get_mut(doc_id) else {
        return false;
    };
    let mut moved = false;
    for comment in &mut doc.comments {
        if let Some(line) = anchor_line(text, &comment.anchor)
            && line != comment.anchor.line
        {
            comment.anchor.line = line;
            moved = true;
        }
    }
    moved
}

impl Board {
    /// The project's folder, where its docs' paths start (SESS-119).
    pub fn doc_folder(&self, project_id: &str) -> Result<PathBuf, BoardError> {
        Ok(PathBuf::from(self.project(project_id)?.repo_path))
    }

    /// The shared step every way in uses (DOC-064, DOC-070, DOC-130,
    /// DOC-132): puts the file's card on the board with its top left at
    /// `at`, moved to the nearest free spot, or, when the file has a card
    /// already, gives that one.
    pub fn put_doc(&self, project_id: &str, path: &str, at: Point, from: Option<&str>) -> Result<PutDoc, BoardError> {
        let path = doc_path(&self.doc_folder(project_id)?, path)?;
        let now = self.now();
        Ok(self
            .store
            .update(|state| put_doc(state.board_mut(project_id), &path, at, from, now))?)
    }

    /// `docs:change` (DOC-004).
    pub fn change_doc(&self, project_id: &str, id: &str, patch: &DocPatch) -> Result<BoardDoc, BoardError> {
        self.project(project_id)?;
        Ok(self
            .store
            .update(|state| change_doc(state.board_mut(project_id), id, patch))?)
    }

    /// `docs:remove` (DOC-027): the cards go; the files stay.
    pub fn remove_docs(&self, project_id: &str, ids: &[String]) -> Vec<BoardDoc> {
        self.store.update(|state| remove_docs(state.board_mut(project_id), ids))
    }

    /// `docs:comment` (DOC-112): a new thread on the doc.
    pub fn add_comment(
        &self,
        project_id: &str,
        doc_id: &str,
        anchor: &DocAnchor,
        text: &str,
    ) -> Result<DocComment, BoardError> {
        self.project(project_id)?;
        let now = self.now();
        Ok(self
            .store
            .update(|state| add_comment(state.board_mut(project_id), doc_id, anchor, text, now))?)
    }

    /// `docs:reply` (DOC-112) and `reply_to_comment` (DOC-115).
    pub fn reply_to_comment(
        &self,
        project_id: &str,
        doc_id: &str,
        comment_id: &str,
        by: DocBy,
        text: &str,
    ) -> Result<DocComment, BoardError> {
        self.project(project_id)?;
        let now = self.now();
        Ok(self
            .store
            .update(|state| reply_to_comment(state.board_mut(project_id), doc_id, comment_id, by, text, now))?)
    }

    /// `docs:resolve` (DOC-116).
    pub fn resolve_comment(&self, project_id: &str, doc_id: &str, comment_id: &str) -> Result<(), BoardError> {
        self.project(project_id)?;
        Ok(self
            .store
            .update(|state| resolve_comment(state.board_mut(project_id), doc_id, comment_id))?)
    }

    /// DOC-114: the doc's threads' lines, as its text is saved.
    pub fn place_comments(&self, project_id: &str, doc_id: &str, text: &str) {
        let has = self.store.read(|state| {
            state
                .board(project_id)?
                .docs
                .get(doc_id)
                .map(|d| !d.comments.is_empty())
        });
        if has == Some(true) {
            self.store
                .update(|state| place_comments(state.board_mut(project_id), doc_id, text));
        }
    }

    /// DOC-115: the doc whose Claude a session is, and its project.
    pub fn doc_of_claude(&self, session_id: &str) -> Option<(String, BoardDoc)> {
        self.store.read(|state| {
            let project_id = state.project_id_for_session(session_id)?;
            let doc = doc_of_claude(state.board(project_id)?, session_id)?;
            Some((project_id.to_owned(), doc.clone()))
        })
    }

    /// A doc on the board, by id.
    pub fn doc(&self, project_id: &str, id: &str) -> Option<BoardDoc> {
        self.store
            .read(|state| state.board(project_id).and_then(|b| b.docs.get(id).cloned()))
    }

    /// The board's docs, oldest first.
    pub fn docs(&self, project_id: &str) -> Vec<BoardDoc> {
        let mut docs: Vec<BoardDoc> = self
            .store
            .read(|state| state.board(project_id).map(|b| b.docs.values().cloned().collect()))
            .unwrap_or_default();
        docs.sort_by(|a, b| {
            a.created_at
                .partial_cmp(&b.created_at)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        docs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nodus_domain::{BoardLink, LinkEnd};

    fn at(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    #[test]
    fn doc_005_keeps_paths_relative_and_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("repo");
        std::fs::create_dir_all(folder.join("docs/specs")).unwrap();
        let ok = |given: &str| doc_path(&folder, given);
        assert_eq!(ok("docs/specs/24.md").unwrap(), "docs/specs/24.md");
        assert_eq!(ok(" ./docs/../CLAUDE.md ").unwrap(), "CLAUDE.md");
        assert_eq!(
            ok("new/folder/intent.MD").unwrap(),
            "new/folder/intent.MD",
            "it needn't be there yet"
        );
        let abs = folder.join("docs/a.markdown");
        assert_eq!(ok(abs.to_str().unwrap()).unwrap(), "docs/a.markdown");
        assert_eq!(ok("docs/a.txt"), Err(DocError::NotMarkdown("docs/a.txt".into())));
        assert_eq!(ok("../other.md"), Err(DocError::Outside("../other.md".into())));
        let elsewhere = dir.path().join("other.md");
        assert_eq!(
            ok(elsewhere.to_str().unwrap()),
            Err(DocError::Outside(elsewhere.to_string_lossy().into_owned()))
        );
        assert_eq!(ok("  "), Err(DocError::NoPath));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), folder.join("out")).unwrap();
            assert_eq!(ok("out/x.md"), Err(DocError::Outside("out/x.md".into())));
        }
        let long = format!("{}x.md", "a/".repeat(600));
        assert_eq!(ok(&long), Err(DocError::TooLong));
    }

    #[test]
    fn doc_001_a_board_holds_a_file_once() {
        let mut board = BoardState::default();
        let first = put_doc(&mut board, "docs/a.md", at(1000.4, 600.6), None, 5.0).unwrap();
        assert_eq!(first.card, DocCard::New);
        assert_eq!((first.doc.x, first.doc.y, first.doc.created_at), (1000.0, 601.0, 5.0));
        assert_eq!(first.doc.id.len(), 36);
        assert_eq!(first.doc.id, first.doc.id.to_lowercase());
        let again = put_doc(&mut board, "docs/a.md", at(0.0, 0.0), Some("s1"), 9.0).unwrap();
        assert_eq!(
            again,
            PutDoc {
                doc: first.doc.clone(),
                card: DocCard::Existing
            }
        );
        assert_eq!(board.docs.values().count(), 1);
        // The next goes clear of the first.
        let second = put_doc(&mut board, "docs/b.md", at(1000.0, 600.0), Some("s1"), 6.0).unwrap();
        assert!(!nodus_domain::Rect::eq(&second.doc.rect(), &first.doc.rect()));
        assert!(!crate::geometry::intersects(second.doc.rect(), first.doc.rect(), 0.0));
        assert_eq!(second.doc.from.as_deref(), Some("s1"));
    }

    #[test]
    fn doc_001_keeps_at_most_200() {
        let mut board = BoardState::default();
        for i in 0..200 {
            put_doc(&mut board, &format!("d{i}.md"), at(0.0, 0.0), None, 1.0).unwrap();
        }
        assert_eq!(
            put_doc(&mut board, "one-more.md", at(0.0, 0.0), None, 1.0),
            Err(DocError::TooMany)
        );
        assert_eq!(
            put_doc(&mut board, "d7.md", at(0.0, 0.0), None, 1.0).unwrap().card,
            DocCard::Existing
        );
    }

    #[test]
    fn doc_004_changes_where_it_is_and_its_open_size() {
        let mut board = BoardState::default();
        let id = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0)
            .unwrap()
            .doc
            .id;
        let patch = DocPatch {
            x: Some(10.6),
            y: Some(f64::NAN),
            w: Some(9000.0),
            h: Some(100.0),
            expanded: Some(true),
        };
        let doc = change_doc(&mut board, &id, &patch).unwrap();
        assert_eq!(
            (doc.x, doc.y, doc.w, doc.h, doc.expanded),
            (11.0, 2000.0, Some(2400.0), Some(320.0), Some(true))
        );
        let folded = change_doc(
            &mut board,
            &id,
            &DocPatch {
                expanded: Some(false),
                ..DocPatch::default()
            },
        )
        .unwrap();
        assert_eq!(folded.expanded, None);
        assert_eq!(
            change_doc(&mut board, "nope", &DocPatch::default()),
            Err(DocError::Gone)
        );
    }

    #[test]
    fn doc_027_removing_a_card_takes_its_links_and_group_place() {
        let mut board = BoardState::default();
        let a = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0)
            .unwrap()
            .doc
            .id;
        let b = put_doc(&mut board, "b.md", at(2400.0, 2000.0), None, 1.0)
            .unwrap()
            .doc
            .id;
        let c = put_doc(&mut board, "c.md", at(2800.0, 2000.0), None, 1.0)
            .unwrap()
            .doc
            .id;
        assert!(crate::shapes::holds(&board, &a));
        assert_eq!(
            crate::shapes::item_rect(&board, &a),
            Some(board.docs.get(&a).unwrap().rect())
        );
        crate::shapes::save_links(
            &mut board,
            &[BoardLink {
                id: "l1".into(),
                from: LinkEnd::on(a.clone()),
                to: LinkEnd::on(b.clone()),
                color: nodus_domain::InkColor::Graphite,
                label: String::new(),
                by: None,
                transfer: None,
                created_at: 1.0,
                style: Default::default(),
                extra: Map::new(),
            }],
            1.0,
        );
        crate::frames::save_groups(
            &mut board,
            &[nodus_domain::BoardGroup {
                id: "g1".into(),
                members: vec![a.clone(), b.clone(), c.clone()],
                created_at: 1.0,
                extra: Map::new(),
            }],
            1.0,
        );
        assert_eq!(board.links.values().count(), 1, "docs hold links");
        assert_eq!(
            board.groups.values().next().unwrap().members.len(),
            3,
            "and join groups"
        );
        let gone = remove_docs(&mut board, std::slice::from_ref(&a));
        assert_eq!(gone.len(), 1);
        assert!(board.links.values().next().is_none());
        assert_eq!(board.groups.values().next().unwrap().members, [b, c]);
    }

    #[test]
    fn doc_002_doc_081_its_claude_is_a_node_not_drawn() {
        let mut board = BoardState::default();
        let doc = put_doc(&mut board, "docs/work/billing/spec.md", at(2000.0, 2000.0), None, 1.0)
            .unwrap()
            .doc;
        assert_eq!(give_claude(&mut board, &doc.id, "s1", 7.0), Some(None));
        let node = claude_node(&board, &doc.id).unwrap();
        assert_eq!(
            nodus_domain::json::to_string(node).unwrap(),
            format!(
                r#"{{"sessionId":"s1","x":{x},"y":{y},"archived":false,"title":"billing/spec.md’s Claude","createdByApp":true,"autoMode":true,"createdAt":7,"docOf":"{id}"}}"#,
                x = doc.x,
                y = doc.y,
                id = doc.id
            )
        );
        assert!(node.off_board(), "DOC-083");
        assert!(
            crate::notes::active_cards(&board).next().is_none(),
            "not among the active cards"
        );
        // One that can't start goes, and the doc gets back what it had.
        assert_eq!(give_claude(&mut board, &doc.id, "s2", 8.0), Some(Some("s1".into())));
        take_back_claude(&mut board, &doc.id, "s2", Some("s1".into()));
        assert!(!board.nodes.contains_key("s2"));
        assert_eq!(claude_node(&board, &doc.id).unwrap().session_id, "s1");
        assert_eq!(give_claude(&mut board, "gone", "s3", 9.0), None);
    }

    #[test]
    fn doc_027_its_claude_goes_with_it_and_its_transcript_stays_hidden() {
        let mut board = BoardState::default();
        let doc = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0).unwrap().doc;
        give_claude(&mut board, &doc.id, "s1", 2.0);
        let gone = remove_docs(&mut board, std::slice::from_ref(&doc.id));
        assert_eq!(gone[0].session_id.as_deref(), Some("s1"));
        assert!(board.nodes.is_empty());
        assert_eq!(board.hidden, ["s1"], "its transcript isn't discovered as a card");
    }

    fn anchor(words: &str, line: usize) -> DocAnchor {
        DocAnchor {
            text: words.into(),
            before: "Charge ".into(),
            after: " by seat.".into(),
            line,
        }
    }

    #[test]
    fn doc_110_doc_112_comments_are_kept_with_the_board() {
        let mut board = BoardState::default();
        let doc = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0).unwrap().doc;
        let c = add_comment(&mut board, &doc.id, &anchor(" teams ", 5), "  Per seat?  ", 10.0).unwrap();
        assert_eq!(
            (c.text.as_str(), c.anchor.text.as_str(), c.at),
            ("Per seat?", "teams", 10.0)
        );
        assert_eq!(c.id.len(), 36, "a v4 UUID");
        assert_eq!(board.docs.get(&doc.id).unwrap().comments, std::slice::from_ref(&c));
        // Kept in state.json with the doc, oldest first.
        let raw = serde_json::to_value(board.docs.get(&doc.id).unwrap()).unwrap();
        assert_eq!(raw["comments"][0]["anchor"]["line"], 5);
        // Cut to its sizes; nothing said is no comment.
        let long = add_comment(
            &mut board,
            &doc.id,
            &anchor(&"w".repeat(400), 1),
            &"x".repeat(5000),
            11.0,
        )
        .unwrap();
        assert_eq!((long.anchor.text.len(), long.text.len()), (300, 4000));
        assert_eq!(
            add_comment(&mut board, &doc.id, &anchor("teams", 5), " \n ", 12.0),
            Err(DocError::NothingSaid)
        );
        assert_eq!(
            add_comment(&mut board, "gone", &anchor("teams", 5), "x", 12.0),
            Err(DocError::Gone)
        );
        // At most 200 threads.
        board.docs.get_mut(&doc.id).unwrap().comments = vec![c.clone(); 200];
        assert_eq!(
            add_comment(&mut board, &doc.id, &anchor("teams", 5), "x", 12.0),
            Err(DocError::TooManyComments)
        );
    }

    #[test]
    fn doc_112_doc_115_doc_116_replies_and_resolving() {
        let mut board = BoardState::default();
        let doc = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0).unwrap().doc;
        let c = add_comment(&mut board, &doc.id, &anchor("teams", 5), "@Claude per seat?", 10.0).unwrap();
        let t = reply_to_comment(&mut board, &doc.id, &c.id, DocBy::Claude, "Per seat.", 11.0).unwrap();
        let t2 = reply_to_comment(&mut board, &doc.id, &c.id, DocBy::You, "Thanks", 12.0).unwrap();
        assert_eq!(t.replies.len(), 1);
        assert_eq!(
            t2.replies.iter().map(|r| (r.by, r.text.as_str())).collect::<Vec<_>>(),
            [(DocBy::Claude, "Per seat."), (DocBy::You, "Thanks")]
        );
        assert_eq!(
            reply_to_comment(&mut board, &doc.id, "nope", DocBy::Claude, "x", 13.0),
            Err(DocError::CommentGone)
        );
        assert_eq!(
            reply_to_comment(&mut board, &doc.id, &c.id, DocBy::Claude, "", 13.0),
            Err(DocError::NothingSaid)
        );
        assert_eq!(DocError::NothingSaid.to_string(), "Say something in text");
        // At most 50 replies.
        for i in 0..48 {
            reply_to_comment(&mut board, &doc.id, &c.id, DocBy::You, &i.to_string(), 14.0).unwrap();
        }
        assert_eq!(
            reply_to_comment(&mut board, &doc.id, &c.id, DocBy::You, "51st", 15.0),
            Err(DocError::TooManyReplies)
        );
        // DOC-116: resolving removes the thread.
        resolve_comment(&mut board, &doc.id, &c.id).unwrap();
        assert!(board.docs.get(&doc.id).unwrap().comments.is_empty());
        assert_eq!(resolve_comment(&mut board, &doc.id, &c.id), Err(DocError::CommentGone));
        // DOC-027: the doc's comments go with it.
        add_comment(&mut board, &doc.id, &anchor("teams", 5), "x", 16.0).unwrap();
        let gone = remove_docs(&mut board, std::slice::from_ref(&doc.id));
        assert_eq!(gone[0].comments.len(), 1);
    }

    #[test]
    fn doc_114_a_threads_line_follows_its_words_when_saved() {
        let mut board = BoardState::default();
        let doc = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0).unwrap().doc;
        add_comment(&mut board, &doc.id, &anchor("teams", 5), "x", 10.0).unwrap();
        let gone = add_comment(&mut board, &doc.id, &anchor("refunds", 2), "y", 11.0).unwrap();
        let text = "# A\n\nNew intro.\n\n\n\nCharge teams by seat.";
        assert!(place_comments(&mut board, &doc.id, text));
        let comments = &board.docs.get(&doc.id).unwrap().comments;
        assert_eq!(comments[0].anchor.line, 7);
        assert_eq!(comments[1].anchor.line, 2, "words gone: its line stays");
        assert_eq!(comments[1].id, gone.id);
        assert!(!place_comments(&mut board, &doc.id, text), "nothing moved");
    }

    #[test]
    fn doc_115_a_claude_knows_its_doc() {
        let mut board = BoardState::default();
        let doc = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0).unwrap().doc;
        assert!(doc_of_claude(&board, "s1").is_none());
        give_claude(&mut board, &doc.id, "s1", 2.0);
        assert_eq!(
            doc_of_claude(&board, "s1").map(|d| d.id.as_str()),
            Some(doc.id.as_str())
        );
        // A Claude the doc no longer has isn't its Claude.
        board.docs.get_mut(&doc.id).unwrap().session_id = Some("s2".into());
        assert!(doc_of_claude(&board, "s1").is_none());
    }

    #[test]
    fn doc_023_a_doc_is_an_obstacle_for_what_goes_up_next() {
        let mut board = BoardState::default();
        let doc = put_doc(&mut board, "a.md", at(2000.0, 2000.0), None, 1.0).unwrap().doc;
        assert!(obstacles(&board, None).contains(&doc.rect()));
    }
}
