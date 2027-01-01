//! The workspace: the open documents, the projects they belong to and the workers that analyze
//! them (decision 0028-ide-semantic-services, §1–§6). It runs on the caller's main loop and never
//! waits for a worker.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use backseat_project::PROJECT_FILE_NAME;
use backseat_sema::CancellationFlag;
use backseat_syntax::OperatorEnvironment;
use crossbeam_channel::{Receiver, Sender};

use crate::document::{
    Document, DocumentError, DocumentId, DocumentKind, DocumentStore, DocumentVersion,
};
use crate::project::{Membership, ProjectId, ProjectInfo};
use crate::publish::{FileKey, FileName, Publication};
use crate::syntax::ProjectSyntax;
use crate::worker::{
    Answer, Command, Event, EventKind, Hooks, Input, OpenFile, Query, RequestToken, Snapshot,
    Worker,
};

/// What the caller does after a change of the workspace or an event of a worker.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Output {
    /// Publish the diagnostics of a file, replacing its earlier list.
    Publish(Publication),
    /// Answer a semantic request; `None` if it has no answer.
    Answer {
        /// The request.
        request: RequestToken,
        /// The answer.
        answer: Option<Answer>,
    },
    /// Report a problem that is not a diagnostic of the program to the client's log (decision
    /// 0028 §12): an internal error of an analysis (`E0034`) or a project that cannot be
    /// loaded.
    Log(String),
}

/// How a semantic request was taken.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Requested {
    /// The project's worker answers it later, with [`Output::Answer`].
    Pending(RequestToken),
    /// The document is not open or belongs to no analyzed project: the answer is empty.
    Unanswerable,
}

/// An open document's path and membership.
#[derive(Clone, Debug)]
struct OpenDocument {
    /// The path of the document's file, if it has one.
    path: Option<PathBuf>,
    /// What the document belongs to.
    membership: Membership,
}

impl OpenDocument {
    /// The analyzed project that the document `id` belongs to, if any.
    fn project(&self, id: &DocumentId) -> Option<ProjectId> {
        match &self.membership {
            Membership::Project { directory } => Some(ProjectId::Directory(directory.clone())),
            Membership::SingleFile => Some(ProjectId::SingleFile(id.clone())),
            Membership::SyntaxOnly => None,
        }
    }
}

/// An analyzed project.
#[derive(Debug)]
struct ProjectState {
    /// The worker; `None` if its thread could not be started.
    worker: Option<Worker>,
    /// The number of the newest analysis.
    analysis: u64,
    /// The cancellation flag of the newest analysis.
    flag: CancellationFlag,
    /// The open documents that belong to the project.
    members: BTreeSet<DocumentId>,
    /// The files of the last completed analysis.
    files: BTreeSet<FileKey>,
    /// The files whose last list, published by an analysis, has diagnostics.
    published: BTreeSet<FileKey>,
    /// The stage-1 parses of the modules of a project directory and their operator sets, for
    /// the syntax services (decision 0033, §11); `None` for a single file.
    syntax: Option<ProjectSyntax>,
}

/// The open documents, their projects and the projects' workers (decision 0028 §1–§6).
///
/// The workspace is used on one thread, the main loop of the language server. Every change
/// returns what to publish at once (the changed document's syntax diagnostics), and starts or
/// cancels the analyses of the affected projects on their workers. A worker's results arrive on
/// the channel of [`events`](Self::events); [`handle`](Self::handle) turns each into outputs.
/// See the [crate documentation](crate#projects-and-analysis).
#[derive(Debug)]
pub struct Workspace {
    /// The open documents.
    documents: DocumentStore,
    /// The path and membership of each open document.
    open: HashMap<DocumentId, OpenDocument>,
    /// The analyzed projects.
    projects: BTreeMap<ProjectId, ProjectState>,
    /// The sending end of the workers' events.
    sender: Sender<Event>,
    /// The receiving end of the workers' events.
    receiver: Receiver<Event>,
    /// The number of the next request.
    next_request: u64,
    /// The test-only hooks of the workers.
    hooks: Hooks,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    /// A workspace without open documents.
    #[must_use]
    pub fn new() -> Self {
        let (sender, receiver) = crossbeam_channel::unbounded();
        Self {
            documents: DocumentStore::new(),
            open: HashMap::new(),
            projects: BTreeMap::new(),
            sender,
            receiver,
            next_request: 0,
            hooks: Hooks::new(),
        }
    }

    /// A workspace whose workers pause and panic where `hooks` say (tests only, decision
    /// 0028 §16).
    #[cfg(any(test, feature = "test-hooks"))]
    #[must_use]
    pub fn with_hooks(hooks: Hooks) -> Self {
        let mut workspace = Self::new();
        workspace.hooks = hooks;
        workspace
    }

    /// The channel on which the workers report; pass each event to [`handle`](Self::handle).
    #[must_use]
    pub fn events(&self) -> Receiver<Event> {
        self.receiver.clone()
    }

    /// The current version of the open document `id`.
    ///
    /// # Errors
    ///
    /// [`DocumentError::NotOpen`] if `id` is not open.
    pub fn document(&self, id: &DocumentId) -> Result<&Document, DocumentError> {
        self.documents.document(id)
    }

    /// What the open document `id` belongs to, or `None` if it is not open.
    #[must_use]
    pub fn membership(&self, id: &DocumentId) -> Option<&Membership> {
        self.open.get(id).map(|document| &document.membership)
    }

    /// The analyzed projects, each with a worker.
    pub fn projects(&self) -> impl Iterator<Item = &ProjectId> {
        self.projects.keys()
    }

    /// Opens the document `id` with `text` at `version`; `path` is the path of its file, or
    /// `None` for a document without one (`untitled:`).
    ///
    /// A document named `project.bs` is opened as a project file. The outputs publish the
    /// document's syntax diagnostics; if it belongs to a project or is a single file, the
    /// project's analysis starts (or starts again), and so does that of every analyzed project
    /// whose directory contains the file.
    ///
    /// # Errors
    ///
    /// The errors of [`DocumentStore::open_as`]; the workspace stays unchanged.
    pub fn open(
        &mut self,
        id: &DocumentId,
        path: Option<PathBuf>,
        text: &str,
        version: DocumentVersion,
    ) -> Result<Vec<Output>, DocumentError> {
        let kind = if path
            .as_deref()
            .and_then(Path::file_name)
            .is_some_and(|name| name == PROJECT_FILE_NAME)
        {
            DocumentKind::ProjectFile
        } else {
            DocumentKind::SourceFile
        };
        self.documents.open_as(id.clone(), kind, text, version)?;
        let mut outputs = Vec::new();
        let membership = Membership::of(path.as_deref());
        let opened = OpenDocument { path, membership };
        let project = opened.project(id);
        self.open.insert(id.clone(), opened);
        if let Some(project) = &project {
            self.join(project, id, &mut outputs);
        }
        let affected = self.affected(id);
        for project in &affected {
            self.reload_syntax(project);
        }
        outputs.insert(0, self.syntax_publication(id));
        self.reanalyze(affected);
        Ok(outputs)
    }

    /// Replaces the text of the open document `id` with `text` at `version`.
    ///
    /// The outputs publish the document's syntax diagnostics; the analyses of its project and
    /// of every analyzed project whose directory contains the file are canceled and start
    /// again.
    ///
    /// # Errors
    ///
    /// The errors of [`DocumentStore::change`]; the workspace stays unchanged.
    pub fn change(
        &mut self,
        id: &DocumentId,
        text: &str,
        version: DocumentVersion,
    ) -> Result<Vec<Output>, DocumentError> {
        self.documents.change(id, text, version)?;
        let affected = self.affected(id);
        for project in &affected {
            self.update_syntax(project, id);
        }
        let outputs = vec![self.syntax_publication(id)];
        self.reanalyze(affected);
        Ok(outputs)
    }

    /// Closes the open document `id`.
    ///
    /// If it was the last open document of its project, the project's diagnostics are cleared
    /// (an empty list for every file that has some) and its worker stops; otherwise the project
    /// is analyzed again, with the file read from disk. The document's own list is cleared
    /// unless the project's next analysis publishes it.
    ///
    /// # Errors
    ///
    /// [`DocumentError::NotOpen`] if `id` is not open.
    pub fn close(&mut self, id: &DocumentId) -> Result<Vec<Output>, DocumentError> {
        let affected = self.affected(id);
        self.documents.close(id)?;
        let mut outputs = Vec::new();
        // The document stays known while its project is left, so that clearing names it by its
        // identifier; it is no longer in the store, so it gets an empty list.
        let closed = self.open.get(id).cloned();
        let path = closed.as_ref().and_then(|document| document.path.clone());
        let key = path
            .clone()
            .map_or_else(|| FileKey::Document(id.clone()), FileKey::Path);
        let mut kept = false;
        if let Some(project) = closed.as_ref().and_then(|document| document.project(id)) {
            kept = self.leave(&project, id, &mut outputs);
            if kept {
                kept = self
                    .projects
                    .get(&project)
                    .is_some_and(|state| state.files.contains(&key));
            }
        }
        self.open.remove(id);
        let cleared = outputs.iter().any(|output| {
            matches!(output, Output::Publish(publication) if publication.file().key().as_ref() == Some(&key))
        });
        if !kept && !cleared {
            outputs.push(Output::Publish(Publication::empty(FileName::new(
                path,
                Some(id.clone()),
            ))));
        }
        // The file is read from disk from now on.
        for project in &affected {
            self.reload_syntax(project);
        }
        self.reanalyze(affected);
        Ok(outputs)
    }

    /// Handles watched changes of the files and directories at `paths` (created, changed or
    /// deleted; decision 0028 §5).
    ///
    /// The project of every open document is found again, since a `project.bs` may have been
    /// created or deleted: a document whose project changes leaves the old one, which stops if
    /// no document is left, and joins the new one. Every analyzed project whose directory
    /// contains a changed path that is not an open document is analyzed again.
    pub fn files_changed(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> Vec<Output> {
        let mut outputs = Vec::new();
        let mut affected = BTreeSet::new();
        let ids: Vec<DocumentId> = self.open.keys().cloned().collect();
        for id in ids {
            let Some(document) = self.open.get(&id).cloned() else {
                continue;
            };
            let membership = Membership::of(document.path.as_deref());
            if membership == document.membership {
                continue;
            }
            let old = document.project(&id);
            if let Some(old) = &old
                && self.leave(old, &id, &mut outputs)
            {
                affected.insert(old.clone());
            }
            let moved = OpenDocument {
                path: document.path.clone(),
                membership,
            };
            let new = moved.project(&id);
            self.open.insert(id.clone(), moved);
            match &new {
                Some(new) => {
                    self.join(new, &id, &mut outputs);
                    affected.insert(new.clone());
                }
                None => {
                    // Syntax diagnostics only, with the document's own operator set, from now
                    // on.
                    if self.documents.set_operators(&id, None).is_ok() {
                        outputs.push(self.syntax_publication(&id));
                    }
                }
            }
        }
        let open_paths: BTreeSet<&Path> = self
            .open
            .values()
            .filter_map(|document| document.path.as_deref())
            .collect();
        for path in paths {
            // The text of an open document is its input, not the file on disk.
            if open_paths.contains(path.as_path()) {
                continue;
            }
            for project in self.projects.keys() {
                if let ProjectId::Directory(directory) = project
                    && path.starts_with(directory)
                {
                    affected.insert(project.clone());
                }
            }
        }
        for project in &affected {
            self.reload_syntax(project);
        }
        self.reanalyze(affected);
        outputs
    }

    /// Asks the worker of the project of the open document `id` to answer `query` about the
    /// document from its next completed analysis (decision 0028 §3).
    pub fn request(&mut self, id: &DocumentId, query: Query) -> Requested {
        let document = self.open.get(id);
        let project = document.and_then(|document| document.project(id));
        let file = document.map(|document| {
            document
                .path
                .clone()
                .map_or_else(|| FileKey::Document(id.clone()), FileKey::Path)
        });
        let Some(worker) = project
            .and_then(|project| self.projects.get(&project))
            .and_then(|state| state.worker.as_ref())
        else {
            return Requested::Unanswerable;
        };
        let token = RequestToken(self.next_request);
        self.next_request += 1;
        worker.send(Command::Request(token, file, query));
        Requested::Pending(token)
    }

    /// The project of the file at `path` by the rule of decision 0028 §1, with the name from its
    /// `project.bs` (the open document's text if it is open); `None` for a file in no project
    /// (decision 0028 §12).
    #[must_use]
    pub fn project_info(&self, path: &Path) -> Option<ProjectInfo> {
        ProjectInfo::of(path, |project_file| {
            self.open
                .iter()
                .find(|(_, document)| document.path.as_deref() == Some(project_file))
                .and_then(|(id, _)| self.documents.document(id).ok())
                .map_or_else(
                    || std::fs::read_to_string(project_file).ok(),
                    |document| Some(document.text().to_owned()),
                )
        })
    }

    /// Turns an event of a worker into outputs.
    ///
    /// A completed analysis that is still the newest of its project publishes the full set for
    /// every file of the project, with an empty list for each file that had diagnostics and
    /// has none now (an open document gets its syntax diagnostics instead); a canceled or
    /// superseded one publishes nothing. A panicked analysis is logged as an internal compiler
    /// error (`E0034`).
    pub fn handle(&mut self, event: Event) -> Vec<Output> {
        match event.0 {
            EventKind::Completed {
                project,
                analysis,
                publications,
                logs,
            } => self.completed(&project, analysis, publications, logs),
            EventKind::Failed {
                project,
                analysis,
                message,
            } => {
                if !self.is_current(&project, analysis) {
                    return Vec::new();
                }
                vec![Output::Log(format!(
                    "internal compiler error (E0034) in the analysis of {}: {message}",
                    describe(&project)
                ))]
            }
            EventKind::Answered { request, answer } => vec![Output::Answer { request, answer }],
        }
    }

    /// Whether `analysis` is the newest analysis of `project`, not canceled.
    fn is_current(&self, project: &ProjectId, analysis: u64) -> bool {
        self.projects
            .get(project)
            .is_some_and(|state| state.analysis == analysis && !state.flag.is_canceled())
    }

    /// The outputs of a completed analysis.
    fn completed(
        &mut self,
        project: &ProjectId,
        analysis: u64,
        publications: Vec<Publication>,
        logs: Vec<String>,
    ) -> Vec<Output> {
        if !self.is_current(project, analysis) {
            return Vec::new();
        }
        let files: BTreeSet<FileKey> = publications
            .iter()
            .filter_map(|publication| publication.file().key())
            .collect();
        let published: BTreeSet<FileKey> = publications
            .iter()
            .filter(|publication| !publication.diagnostics().is_empty())
            .filter_map(|publication| publication.file().key())
            .collect();
        let gone: Vec<FileKey> = self
            .projects
            .get(project)
            .map(|state| state.published.difference(&files).cloned().collect())
            .unwrap_or_default();
        let mut outputs: Vec<Output> = gone.into_iter().map(|key| self.clear(key)).collect();
        outputs.extend(publications.into_iter().map(Output::Publish));
        outputs.extend(logs.into_iter().map(Output::Log));
        if let Some(state) = self.projects.get_mut(project) {
            state.files = files;
            state.published = published;
        }
        outputs
    }

    /// The output that clears the diagnostics of an analysis from the file `key`: its syntax
    /// diagnostics if it is open, an empty list otherwise.
    fn clear(&self, key: FileKey) -> Output {
        let open = self.open.iter().find(|(id, document)| match &key {
            FileKey::Path(path) => document.path.as_ref() == Some(path),
            FileKey::Document(document_id) => *id == document_id,
        });
        if let Some((id, document)) = open {
            return Output::Publish(self.documents.document(id).map_or_else(
                |_| Publication::empty(FileName::new(document.path.clone(), Some(id.clone()))),
                |current| Publication::syntax(current, document.path.as_deref()),
            ));
        }
        let name = match key {
            FileKey::Path(path) => FileName::new(Some(path), None),
            FileKey::Document(id) => FileName::new(None, Some(id)),
        };
        Output::Publish(Publication::empty(name))
    }

    /// The analyzed projects that the document `id` is an input of: its own, and every one
    /// whose directory contains its file.
    fn affected(&self, id: &DocumentId) -> BTreeSet<ProjectId> {
        let Some(document) = self.open.get(id) else {
            return BTreeSet::new();
        };
        let mut affected: BTreeSet<ProjectId> = document.project(id).into_iter().collect();
        if let Some(path) = &document.path {
            for project in self.projects.keys() {
                if let ProjectId::Directory(directory) = project
                    && path.starts_with(directory)
                {
                    affected.insert(project.clone());
                }
            }
        }
        affected.retain(|project| self.projects.contains_key(project));
        affected
    }

    /// The publication of the syntax diagnostics of the open document `id`.
    fn syntax_publication(&self, id: &DocumentId) -> Output {
        let path = self.open.get(id).and_then(|open| open.path.clone());
        Output::Publish(self.documents.document(id).map_or_else(
            |_| Publication::empty(FileName::new(path.clone(), Some(id.clone()))),
            |document| Publication::syntax(document, path.as_deref()),
        ))
    }

    /// Finds and parses the modules of the analyzed project `project`, if it is a directory,
    /// again, the open documents' texts first and then the files on disk (decision 0033, §11;
    /// decision 0028, §2), and parses its open documents with the sets of their modules; a
    /// single file, with its own set.
    fn reload_syntax(&mut self, project: &ProjectId) {
        let ProjectId::Directory(directory) = project else {
            self.apply_operators(project);
            return;
        };
        if !self.projects.contains_key(project) {
            return;
        }
        let open: Vec<(PathBuf, String)> = self
            .open
            .iter()
            .filter_map(|(id, document)| {
                let path = document.path.clone()?;
                let text = self.documents.document(id).ok()?.text().to_owned();
                path.starts_with(directory).then_some((path, text))
            })
            .collect();
        let syntax = ProjectSyntax::load(directory, &open);
        if let Some(state) = self.projects.get_mut(project) {
            state.syntax = Some(syntax);
        }
        self.apply_operators(project);
    }

    /// Replaces the stage-1 parse of the open document `id` in the analyzed project `project`
    /// with its current text and parses the project's open documents with the new sets; finds
    /// the modules again if the document is no module of the project yet.
    fn update_syntax(&mut self, project: &ProjectId, id: &DocumentId) {
        let path = self.open.get(id).and_then(|document| document.path.clone());
        let text = self
            .documents
            .document(id)
            .map(|document| document.text().to_owned());
        let updated = match (path, text, self.projects.get_mut(project)) {
            (Some(path), Ok(text), Some(state)) => state
                .syntax
                .as_mut()
                .is_some_and(|syntax| syntax.update(&path, &text)),
            _ => false,
        };
        if updated {
            self.apply_operators(project);
        } else {
            self.reload_syntax(project);
        }
    }

    /// Parses every open document of `project` with the operator set of its module, or with
    /// its own set if it is no module of a project directory.
    fn apply_operators(&mut self, project: &ProjectId) {
        let Some(state) = self.projects.get(project) else {
            return;
        };
        let members: Vec<DocumentId> = state.members.iter().cloned().collect();
        for id in members {
            let operators = self.module_operators(&id);
            // Every member is open.
            let _ = self.documents.set_operators(&id, operators);
        }
    }

    /// The operator set of the module of the open document `id` in its project directory, or
    /// `None` if it is no module of one.
    fn module_operators(&self, id: &DocumentId) -> Option<OperatorEnvironment> {
        let document = self.open.get(id)?;
        let Membership::Project { directory } = &document.membership else {
            return None;
        };
        self.projects
            .get(&ProjectId::Directory(directory.clone()))?
            .syntax
            .as_ref()?
            .environment(document.path.as_deref()?)
            .cloned()
    }

    /// Adds the document `id` to `project`, starting the project's worker if it has none.
    fn join(&mut self, project: &ProjectId, id: &DocumentId, outputs: &mut Vec<Output>) {
        if !self.projects.contains_key(project) {
            let worker =
                match Worker::spawn(project.clone(), self.sender.clone(), self.hooks.clone()) {
                    Ok(worker) => Some(worker),
                    Err(error) => {
                        outputs.push(Output::Log(format!(
                            "cannot start the analysis of {}: {error}",
                            describe(project)
                        )));
                        None
                    }
                };
            self.projects.insert(
                project.clone(),
                ProjectState {
                    worker,
                    analysis: 0,
                    flag: CancellationFlag::default(),
                    members: BTreeSet::new(),
                    files: BTreeSet::new(),
                    published: BTreeSet::new(),
                    syntax: None,
                },
            );
        }
        if let Some(state) = self.projects.get_mut(project) {
            state.members.insert(id.clone());
        }
    }

    /// Removes the document `id` from `project`; stops the project if no document is left.
    /// Returns whether the project is still analyzed.
    fn leave(&mut self, project: &ProjectId, id: &DocumentId, outputs: &mut Vec<Output>) -> bool {
        let Some(state) = self.projects.get_mut(project) else {
            return false;
        };
        state.members.remove(id);
        if !state.members.is_empty() {
            return true;
        }
        if let Some(state) = self.projects.remove(project) {
            state.flag.cancel();
            if let Some(worker) = &state.worker {
                worker.send(Command::Stop);
            }
            for key in state.published {
                outputs.push(self.clear(key));
            }
        }
        false
    }

    /// Cancels the running analysis of each of `projects` and starts a new one.
    fn reanalyze(&mut self, projects: BTreeSet<ProjectId>) {
        for project in projects {
            let Some(input) = self.input(&project) else {
                continue;
            };
            let Some(state) = self.projects.get_mut(&project) else {
                continue;
            };
            state.flag.cancel();
            state.flag = CancellationFlag::default();
            state.analysis += 1;
            if let Some(worker) = &state.worker {
                worker.send(Command::Analyze(Snapshot {
                    analysis: state.analysis,
                    input,
                    flag: state.flag.clone(),
                }));
            }
        }
    }

    /// The inputs of the next analysis of `project`.
    fn input(&self, project: &ProjectId) -> Option<Input> {
        match project {
            ProjectId::Directory(directory) => Some(Input::Project {
                directory: directory.clone(),
                documents: self
                    .open
                    .iter()
                    .filter(|(_, document)| {
                        document
                            .path
                            .as_deref()
                            .is_some_and(|path| path.starts_with(directory))
                    })
                    .filter_map(|(id, document)| self.open_file(id, document))
                    .collect(),
            }),
            ProjectId::SingleFile(id) => {
                let document = self.open.get(id)?;
                self.open_file(id, document).map(Input::SingleFile)
            }
        }
    }

    /// The open document `id` for a snapshot.
    fn open_file(&self, id: &DocumentId, document: &OpenDocument) -> Option<OpenFile> {
        let current = self.documents.document(id).ok()?;
        Some(OpenFile {
            id: id.clone(),
            path: document.path.clone(),
            text: Arc::from(current.text()),
            version: current.version(),
        })
    }
}

/// Stops every worker: the main loop is gone, so nothing waits for them.
impl Drop for Workspace {
    fn drop(&mut self) {
        for state in self.projects.values() {
            state.flag.cancel();
            if let Some(worker) = &state.worker {
                worker.send(Command::Stop);
            }
        }
    }
}

/// How the log names `project`: its directory, or the document of a single file.
fn describe(project: &ProjectId) -> String {
    match project {
        ProjectId::Directory(directory) => format!("the project in {}", directory.display()),
        ProjectId::SingleFile(id) => format!("`{id}`"),
    }
}

#[cfg(test)]
mod tests;
