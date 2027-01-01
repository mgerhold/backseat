//! The worker of a project (decision 0028-ide-semantic-services, §3, §4): a thread that analyzes
//! snapshots of the project's inputs, one at a time, keeps the database of the last completed
//! analysis and answers the project's semantic requests in order. It knows nothing about the
//! protocol.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use backseat_base::{FileId, SourceMap, TextRange, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_project::{LoadError, LoadedProject, Overlay, PROJECT_FILE_NAME, ProjectDirectory};
use backseat_sema::{CancellationFlag, Database, ExecutionPolicy, Frontend, Project};
use crossbeam_channel::{Receiver, Sender, TryRecvError};

use crate::document::{DocumentId, DocumentVersion};
use crate::library::core_file;
use crate::navigate::{self, Files, Hover, Location};
use crate::project::{Membership, ProjectId};
use crate::publish::{AnalyzedFile, FileKey, FileName, Publication, place, text_of};
use crate::quick_fix::{QuickFix, quick_fixes};
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) use crate::testing::{Hooks, PausePoint};

/// No hooks outside tests.
#[cfg(not(any(test, feature = "test-hooks")))]
#[derive(Clone, Debug, Default)]
pub(crate) struct Hooks;

/// The points of an analysis at which tests pause; nothing happens there outside tests.
#[cfg(not(any(test, feature = "test-hooks")))]
#[derive(Clone, Copy, Debug)]
pub(crate) enum PausePoint {
    /// After loading.
    AfterLoading,
    /// Before the analysis.
    BeforeAnalysis,
}

#[cfg(not(any(test, feature = "test-hooks")))]
impl Hooks {
    /// No hooks.
    pub(crate) const fn new() -> Self {
        Self
    }

    /// Does nothing: the hooks exist only in tests.
    #[expect(
        clippy::unused_self,
        reason = "the same call as with the hooks of tests"
    )]
    pub(crate) const fn reach(&self, _point: PausePoint) {}

    /// Does nothing: sema's hook inside evaluations exists only in tests.
    #[expect(
        clippy::unused_self,
        reason = "the same call as with the hooks of tests"
    )]
    pub(crate) const fn install(&self, _database: &mut Database) {}
}

/// A semantic request of a project, answered by its worker from the database of an analysis.
///
/// Positions are byte offsets in the text of the requested document. In tests, the module paths
/// of the analysis can be requested too.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Query {
    /// Hover at the offset (decision 0028 §8).
    Hover(TextSize),
    /// Go-to-definition at the offset (decision 0028 §9).
    Definition(TextSize),
    /// The quick fixes of the diagnostics whose primary label lies in the open `document` and
    /// intersects the byte range `range` of its text (decision 0028 §10).
    QuickFixes {
        /// The document.
        document: DocumentId,
        /// The byte range; an empty range at the cursor matches the diagnostics that touch it.
        range: TextRange,
    },
    /// The module paths of the analyzed project, in module-path order, without `core` (tests
    /// only).
    #[cfg(any(test, feature = "test-hooks"))]
    ModulePaths,
}

/// The answer to a [`Query`].
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Answer {
    /// The hover text.
    Hover(Hover),
    /// The location of the definition.
    Definition(Location),
    /// The quick fixes, one per distinct title and edits (owner answer 2 on #411).
    QuickFixes(Vec<QuickFix>),
    /// The module paths of the analyzed project (tests only).
    #[cfg(any(test, feature = "test-hooks"))]
    ModulePaths(Vec<String>),
}

/// Identifies a semantic request until it is answered.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct RequestToken(pub(crate) u64);

/// An open document in a snapshot.
#[derive(Clone, Debug)]
pub(crate) struct OpenFile {
    /// The document.
    pub(crate) id: DocumentId,
    /// The path of its file, if it has one.
    pub(crate) path: Option<PathBuf>,
    /// Its text.
    pub(crate) text: Arc<str>,
    /// Its version.
    pub(crate) version: DocumentVersion,
}

/// The inputs of an analysis, plain data that is `Send` (decision 0028 §3).
#[derive(Clone, Debug)]
pub(crate) enum Input {
    /// A project: its directory and the open documents below it.
    Project {
        /// The project directory.
        directory: PathBuf,
        /// The open documents below the directory, whose texts take the place of the files.
        documents: Vec<OpenFile>,
    },
    /// A single document, analyzed on its own.
    SingleFile(OpenFile),
}

/// A snapshot of a project's inputs for one analysis.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    /// The number of the analysis within its project.
    pub(crate) analysis: u64,
    /// The inputs.
    pub(crate) input: Input,
    /// The cancellation flag of the analysis, set by the main loop, never reset.
    pub(crate) flag: CancellationFlag,
}

/// A command from the main loop to a worker.
#[derive(Debug)]
pub(crate) enum Command {
    /// Analyze the snapshot, which supersedes every earlier one.
    Analyze(Snapshot),
    /// Answer the request about the file from the next completed analysis.
    Request(RequestToken, Option<FileKey>, Query),
    /// Answer the waiting requests with `None` and stop.
    Stop,
}

/// What a worker reports to the main loop.
#[derive(Debug)]
pub struct Event(pub(crate) EventKind);

/// The kinds of [`Event`].
#[derive(Debug)]
pub(crate) enum EventKind {
    /// An analysis completed.
    Completed {
        /// The project.
        project: ProjectId,
        /// The number of the analysis.
        analysis: u64,
        /// The full set of diagnostics for every file of the project.
        publications: Vec<Publication>,
        /// Problems that are not diagnostics of the program, for the client's log.
        logs: Vec<String>,
    },
    /// An analysis panicked (an internal compiler error, `E0034`).
    Failed {
        /// The project.
        project: ProjectId,
        /// The number of the analysis.
        analysis: u64,
        /// The panic's message.
        message: String,
    },
    /// A request was answered; `None` if it cannot be answered.
    Answered {
        /// The request.
        request: RequestToken,
        /// The answer.
        answer: Option<Answer>,
    },
}

/// The main loop's handle of a worker thread.
#[derive(Debug)]
pub(crate) struct Worker {
    /// The commands to the worker.
    commands: Sender<Command>,
}

impl Worker {
    /// Starts the worker of `project`, which reports to `events`.
    pub(crate) fn spawn(
        project: ProjectId,
        events: Sender<Event>,
        hooks: Hooks,
    ) -> std::io::Result<Self> {
        let (commands, inbox) = crossbeam_channel::unbounded();
        std::thread::Builder::new()
            .name(WORKER_THREAD_NAME.to_owned())
            .spawn(move || run(&project, &inbox, &events, &hooks))?;
        Ok(Self { commands })
    }

    /// Sends `command` to the worker; a worker that has stopped ignores it.
    pub(crate) fn send(&self, command: Command) {
        // The worker stops only after `Stop`, so the channel is open while the handle exists.
        let _ = self.commands.send(command);
    }
}

/// The name of every worker thread, by which the language server recognizes them.
pub const WORKER_THREAD_NAME: &str = "backseat-analysis";

/// A completed analysis, which answers the requests: its database and its files.
struct Analysis {
    /// The database.
    database: Database,
    /// The files of the analysis with their names, versions and texts.
    files: Vec<(FileId, AnalyzedFile)>,
    /// Whether the analysis is a project's, not a single file's.
    project: bool,
}

/// The result of one analysis.
enum Outcome {
    /// The analysis completed with its publications, logs and the analysis for requests.
    Completed {
        /// The diagnostics to publish.
        publications: Vec<Publication>,
        /// Problems for the client's log.
        logs: Vec<String>,
        /// The analysis, if the project could be loaded.
        analysis: Option<Box<Analysis>>,
    },
    /// The analysis was canceled; it publishes nothing.
    Canceled,
}

/// The worker's loop: analyzes the newest snapshot, answers waiting requests from the last
/// completed analysis and stops on `Stop` or when the main loop is gone.
fn run(project: &ProjectId, inbox: &Receiver<Command>, events: &Sender<Event>, hooks: &Hooks) {
    let mut next: Option<Snapshot> = None;
    let mut analysis: Option<Box<Analysis>> = None;
    let mut waiting: Vec<Request> = Vec::new();
    // Whether the last analysis that ended panicked.
    let mut failed = false;
    loop {
        let command = if next.is_some() {
            match inbox.try_recv() {
                Ok(command) => Some(command),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Command::Stop),
            }
        } else {
            Some(inbox.recv().unwrap_or(Command::Stop))
        };
        match command {
            Some(Command::Analyze(snapshot)) => {
                next = Some(snapshot);
                continue;
            }
            Some(Command::Request(token, file, query)) => {
                waiting.push((token, file, query));
                // Without a newer snapshot, the last analysis answers: from its database, or
                // with nothing if it panicked.
                if next.is_none() && (analysis.is_some() || failed) {
                    answer_all(&mut waiting, analysis.as_deref(), events);
                }
                continue;
            }
            Some(Command::Stop) => {
                answer_all(&mut waiting, None, events);
                return;
            }
            None => {}
        }
        let Some(snapshot) = next.take() else {
            continue;
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| analyze(&snapshot, hooks)));
        let event = match outcome {
            Ok(Outcome::Canceled) => continue,
            // An analysis that completed after its flag was set is canceled too: the main loop
            // has a newer snapshot for the worker.
            Ok(Outcome::Completed { .. }) if snapshot.flag.is_canceled() => continue,
            Ok(Outcome::Completed {
                publications,
                logs,
                analysis: analyzed,
            }) => {
                analysis = analyzed;
                EventKind::Completed {
                    project: project.clone(),
                    analysis: snapshot.analysis,
                    publications,
                    logs,
                }
            }
            Err(payload) => {
                analysis = None;
                EventKind::Failed {
                    project: project.clone(),
                    analysis: snapshot.analysis,
                    message: panic_message(payload.as_ref()),
                }
            }
        };
        failed = matches!(event, EventKind::Failed { .. });
        if events.send(Event(event)).is_err() {
            return;
        }
        answer_all(&mut waiting, analysis.as_deref(), events);
    }
}

/// A waiting request: its token, the file it is about and the query.
type Request = (RequestToken, Option<FileKey>, Query);

/// Answers every waiting request from `analysis`, or with `None` without one.
fn answer_all(waiting: &mut Vec<Request>, analysis: Option<&Analysis>, events: &Sender<Event>) {
    for (request, file, query) in waiting.drain(..) {
        let answer = analysis.and_then(|analysis| answer(analysis, file.as_ref(), query));
        // A main loop that is gone needs no answers.
        let _ = events.send(Event(EventKind::Answered { request, answer }));
    }
}

/// The answer to `query` about `file` from `analysis`; `None` if there is none, also if the
/// database was canceled since.
fn answer(analysis: &Analysis, file: Option<&FileKey>, query: Query) -> Option<Answer> {
    let database = &analysis.database;
    let files = Files::new(&analysis.files, analysis.project);
    let file = || {
        let file = file?;
        analysis
            .files
            .iter()
            .find_map(|(id, known)| (known.name.key().as_ref() == Some(file)).then_some(*id))
    };
    match query {
        Query::Hover(offset) => navigate::hover(database, &files, file()?, offset)
            .ok()
            .flatten()
            .map(Answer::Hover),
        Query::Definition(offset) => navigate::definition(database, &files, file()?, offset)
            .ok()
            .flatten()
            .map(Answer::Definition),
        // The analysis completed, so its diagnostics are computed; a canceled flag finds no
        // fixes.
        Query::QuickFixes { document, range } => Some(Answer::QuickFixes(
            database
                .diagnostics()
                .map(|diagnostics| quick_fixes(diagnostics, &analysis.files, &document, range))
                .unwrap_or_default(),
        )),
        #[cfg(any(test, feature = "test-hooks"))]
        // The program's modules, without the embedded `core` library.
        Query::ModulePaths => Some(Answer::ModulePaths(
            database
                .project()
                .modules()
                .iter()
                .filter(|module| Some(module.file()) != database.project().core_file())
                .map(|module| module.path().to_string())
                .collect(),
        )),
    }
}

/// The message of a panic's payload.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_else(|| "the analysis panicked".to_owned())
}

/// The database for `input` with the server's policy (decision 0028 §7): the CLI's default
/// budgets, no grants, the analysis's flag, sema's empty environment, and `E0045`'s note of the
/// language server. In tests, the worker's hooks can pause inside its evaluations.
fn configure(database: &mut Database, flag: &CancellationFlag, hooks: &Hooks) {
    database.set_execution_policy(ExecutionPolicy {
        cancellation: flag.clone(),
        ..ExecutionPolicy::default()
    });
    database.set_frontend(Frontend::LanguageServer);
    hooks.install(database);
}

/// Analyzes `snapshot` (decision 0028 §3, §4).
fn analyze(snapshot: &Snapshot, hooks: &Hooks) -> Outcome {
    match &snapshot.input {
        Input::Project {
            directory,
            documents,
        } => analyze_project(directory, documents, &snapshot.flag, hooks),
        Input::SingleFile(document) => analyze_single_file(document, &snapshot.flag, hooks),
    }
}

/// Analyzes the project in `directory` with the open `documents`.
fn analyze_project(
    directory: &Path,
    documents: &[OpenFile],
    flag: &CancellationFlag,
    hooks: &Hooks,
) -> Outcome {
    let overlay: Overlay = documents
        .iter()
        .filter_map(|document| Some((document.path.clone()?, document.text.to_string())))
        .collect();
    let open = |path: &Path| {
        documents
            .iter()
            .find(|document| document.path.as_deref() == Some(path))
    };
    let name = |path: PathBuf| {
        let document = open(&path).map(|document| document.id.clone());
        FileName::new(Some(path), document)
    };
    let project_path = directory.join(PROJECT_FILE_NAME);
    let loaded =
        match backseat_project::load_with(&ProjectDirectory::located(directory), &overlay, flag) {
            Err(_canceled) => return Outcome::Canceled,
            Ok(Err(error)) => {
                let text = open(&project_path).map_or_else(
                    || Arc::from(std::fs::read_to_string(&project_path).unwrap_or_default()),
                    |document| Arc::clone(&document.text),
                );
                let version = open(&project_path).map(|document| document.version);
                let subject = format!("the project in {}", directory.display());
                return load_failure(name(project_path), version, text, &error, &subject);
            }
            Ok(Ok(loaded)) => loaded,
        };
    hooks.reach(PausePoint::AfterLoading);
    if flag.is_canceled() {
        return Outcome::Canceled;
    }
    hooks.reach(PausePoint::BeforeAnalysis);
    let files = analyzed_files(directory, &loaded, |path| {
        let document = open(path);
        (
            name(path.to_owned()),
            document.map(|document| document.version),
        )
    });
    let fallback = loaded.files().project_file();
    let load_diagnostics = loaded.files().diagnostics().to_vec();
    let (input, _files) = loaded.into_parts();
    let mut database = Database::from_project(input);
    configure(&mut database, flag, hooks);
    let Ok(analyzed) = database.diagnostics() else {
        return Outcome::Canceled;
    };
    let diagnostics: Vec<Diagnostic> = load_diagnostics
        .into_iter()
        .chain(analyzed.iter().cloned())
        .collect();
    Outcome::Completed {
        publications: place(&files, fallback, &diagnostics),
        logs: Vec::new(),
        analysis: Some(Box::new(Analysis {
            database,
            files,
            project: true,
        })),
    }
}

/// The files of the loaded project in `directory`, each with its name and version from `open`
/// and whether it is the project's own.
fn analyzed_files(
    directory: &Path,
    loaded: &LoadedProject,
    open: impl Fn(&Path) -> (FileName, Option<DocumentVersion>),
) -> Vec<(FileId, AnalyzedFile)> {
    let files = loaded.files();
    let sources = files.sources();
    let own_project = Membership::Project {
        directory: directory.to_owned(),
    };
    let project_file = (files.project_file(), directory.join(files.project_path()));
    let modules = files
        .modules()
        .iter()
        .map(|module| (module.file(), directory.join(module.file_path())));
    // The embedded `core` library is the last file of the source map (decision
    // 0033-core-library-and-prelude, §13).
    let core = sources
        .iter()
        .find(|(_, file)| file.name() == backseat_library::CORE_SOURCE_NAME)
        .map(|(id, _)| core_file(id));
    std::iter::once(project_file)
        .chain(modules)
        .map(|(id, path)| {
            // A file of a nested project is published by that project only (owner review R2);
            // `project.bs` always belongs to this one.
            let own = id == files.project_file() || Membership::of(Some(&path)) == own_project;
            let (name, version) = open(&path);
            (
                id,
                AnalyzedFile {
                    name,
                    version,
                    text: text_of(sources, id),
                    display: sources
                        .get(id)
                        .map_or_else(String::new, |file| file.name().to_owned()),
                    own,
                },
            )
        })
        .chain(core)
        .collect()
}

/// The outcome of a project that cannot be loaded: the load error as a diagnostic without
/// location on `project.bs` (decision 0028 §6), and in the client's log (§12).
fn load_failure(
    file: FileName,
    version: Option<DocumentVersion>,
    text: Arc<str>,
    error: &LoadError,
    subject: &str,
) -> Outcome {
    let diagnostic = load_diagnostic(error);
    let mut sources = SourceMap::new();
    let publications = sources.add(PROJECT_FILE_NAME, "").map_or_else(
        |_| Vec::new(),
        |id| {
            let files = [(
                id,
                AnalyzedFile {
                    name: file,
                    version,
                    text,
                    display: PROJECT_FILE_NAME.to_owned(),
                    own: true,
                },
            )];
            place(&files, id, std::slice::from_ref(&diagnostic))
        },
    );
    Outcome::Completed {
        publications,
        logs: vec![format!(
            "cannot load {subject}: [{}] {error}",
            error.code().as_str()
        )],
        analysis: None,
    }
}

/// The diagnostic without location of a load error, with its code, note and help.
fn load_diagnostic(error: &LoadError) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(error.to_string()).with_code(error.code());
    if let Some(note) = error.note() {
        diagnostic = diagnostic.with_note(note);
    }
    if let Some(help) = error.help() {
        diagnostic = diagnostic.with_help(help);
    }
    diagnostic
}

/// Analyzes `document` on its own, as `backseat check <file>` does (decision 0028 §1).
fn analyze_single_file(document: &OpenFile, flag: &CancellationFlag, hooks: &Hooks) -> Outcome {
    // A file is named by its file name, a document without a path by its identifier (owner,
    // #409).
    let display = document
        .path
        .as_deref()
        .and_then(Path::file_name)
        .map_or_else(
            || document.id.as_str().to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    let file = FileName::new(document.path.clone(), Some(document.id.clone()));
    let mut sources = SourceMap::new();
    let loaded = sources
        .add(display.as_str(), &*document.text)
        .map_err(LoadError::from)
        .and_then(|id| {
            // The embedded `core` library follows the file (decision
            // 0033-core-library-and-prelude, §13).
            let core = backseat_library::add_core(&mut sources)?;
            Ok((
                id,
                core,
                backseat_project::parse_single_file(id, &document.text, core)?,
            ))
        })
        .and_then(|(id, core, (parse, diagnostics))| {
            Ok((id, core, backseat_ast::lower(&parse)?, diagnostics))
        });
    let (id, core, ast, syntax_diagnostics) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            return load_failure(
                file,
                Some(document.version),
                Arc::clone(&document.text),
                &error,
                &format!("the file {display}"),
            );
        }
    };
    hooks.reach(PausePoint::AfterLoading);
    if flag.is_canceled() {
        return Outcome::Canceled;
    }
    hooks.reach(PausePoint::BeforeAnalysis);
    let project = Project::single_file(&*document.text, ast, syntax_diagnostics)
        .with_core_file(core);
    let mut database = Database::from_project(project);
    configure(&mut database, flag, hooks);
    let Ok(diagnostics) = database.diagnostics() else {
        return Outcome::Canceled;
    };
    let files = [
        (
            id,
            AnalyzedFile {
                name: file,
                version: Some(document.version),
                text: Arc::clone(&document.text),
                display,
                own: true,
            },
        ),
        core_file(core),
    ];
    let publications = place(&files, id, diagnostics);
    Outcome::Completed {
        publications,
        logs: Vec::new(),
        analysis: Some(Box::new(Analysis {
            database,
            files: files.into(),
            project: false,
        })),
    }
}
