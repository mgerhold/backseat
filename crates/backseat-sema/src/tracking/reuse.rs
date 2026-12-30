//! The required tests of reuse (decision
//! 0027-dependency-tracking-and-invalidation, §12): what an event discards
//! and what it keeps, observed through the counters of test builds.

use backseat_ast::{ClassId, ComptimeBlockId, DeclId, FieldId, FunctionId, MemberId, lower};
use backseat_base::{ModulePath, SourceMap};

use super::{Computed, Key};
use crate::evaluation::{CancelPoint, EvaluationSite};
use crate::{Canceled, Database, Definition, Project, ProjectModule};

/// A database whose input is the single file `text`.
fn database(text: &str) -> Database {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = backseat_syntax::parse(file, text).unwrap();
    assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
    Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
}

/// A database of the project with the modules `modules`, each a module path
/// written as `a::b` and its text.
fn project(modules: &[(&str, &str)]) -> Database {
    let mut sources = SourceMap::new();
    let mut parses = Vec::new();
    for &(path, text) in modules {
        let path = ModulePath::new(path.split("::"));
        let file = sources
            .add(format!("src/{}.bs", path.segments().join("/")), text)
            .unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
        parses.push((path, text, parse));
    }
    let ast =
        backseat_ast::lower_project(parses.iter().map(|(path, _, parse)| (path.clone(), parse)))
            .unwrap();
    let mut project = Project::new(ast);
    for (path, text, parse) in &parses {
        project = project.with_module(ProjectModule::new(
            path.clone(),
            parse.file(),
            *text,
            parse.diagnostics().clone(),
        ));
    }
    Database::from_project(project)
}

/// The function named `name` of the entry module as the program stands
/// now, without constructing it.
fn function(db: &Database, name: &str) -> FunctionId {
    match db.lookup_now(name) {
        Some(Definition::Function(id)) => id,
        other => panic!("`{name}` is not a function: {other:?}"),
    }
}

/// The class named `name` of the entry module as the program stands now.
fn class(db: &Database, name: &str) -> ClassId {
    match db.lookup_now(name) {
        Some(Definition::Class(id)) => id,
        other => panic!("`{name}` is not a class: {other:?}"),
    }
}

/// The first compile-time block of the input in the order of the
/// construction walk.
fn first_block(db: &Database) -> ComptimeBlockId {
    crate::scope::all_blocks(db.ast())[0]
}

/// Runs the construction up to the start of the first block, so that a test
/// can ask for results in the state before it (decision
/// 0027-dependency-tracking-and-invalidation, Examples).
fn stop_before_first_block(db: &Database) {
    db.cancel_at(CancelPoint::Block(first_block(db)));
    assert_eq!(db.program().map(|_| ()), Err(Canceled));
    db.execution_policy().cancellation.reset();
}

/// The first example of the record: `twice` and `base` are built before an
/// unrelated injection, `probe` needs the injected `answer`.
const REUSE: &str = "function main() ~> I32 { 0 }\n\
                     function base() ~> I32 { 1 }\n\
                     function twice() ~> I32 { base(); base() }\n\
                     function probe() ~> I32 { answer() }\n\
                     comptime {\n\
                     \x20   twice();\n\
                     \x20   inject(`{ function answer() ~> I32 { 42 } }`);\n\
                     \x20   probe();\n\
                     }\n\
                     comptime {\n\
                     \x20   twice();\n\
                     }\n";

#[test]
fn a_function_built_before_an_unrelated_injection_is_not_built_again() {
    let db = database(REUSE);
    assert_eq!(db.diagnostics().unwrap(), []);
    let counters = db.tracker().counters();
    let twice = function(&db, "twice");
    let base = function(&db, "base");
    // The second block reuses the BIR of `twice`, which read nothing that the
    // injection, the commit or the end of the first block changed.
    assert_eq!(counters.computations(Computed::Bir(twice, None)), 1);
    assert_eq!(counters.computations(Computed::Bir(base, None)), 1);
    assert_eq!(counters.discards(Computed::Bir(twice, None)), 0);

    // Conservative invalidation builds `twice` again for the second block,
    // with the same diagnostics.
    let mut conservative = database(REUSE);
    conservative.set_conservative_invalidation(true);
    assert_eq!(conservative.diagnostics().unwrap(), []);
    let twice = function(&conservative, "twice");
    assert_eq!(
        conservative
            .tracker()
            .counters()
            .computations(Computed::Bir(twice, None)),
        2
    );
}

#[test]
fn a_check_that_did_not_find_a_name_is_computed_again_after_its_injection() {
    let db = database(REUSE);
    stop_before_first_block(&db);
    let probe = function(&db, "probe");
    let decl = DeclId::Function(probe);
    // Asked before the run, the check of `probe` does not find `answer`: `E0005` (a
    // name that is not found), with the negative slot in its record.
    let module = db.entry_module().unwrap();
    let slot = Key::Name(module, "answer".into());
    assert_eq!(db.own_check_diagnostics(probe).len(), 1);
    let check = db.construction_check(decl).unwrap();
    assert!(check.record().has(&slot));

    db.program().unwrap();
    let counters = db.tracker().counters();
    // The injection changed the slot once and discarded the check; building `probe`
    // computed it again, and it found `answer`.
    assert_eq!(counters.invalidations(&slot), 1);
    assert_eq!(counters.computations(Computed::Check(decl, None)), 2);
    assert_eq!(counters.discards(Computed::Check(decl, None)), 1);
    assert_eq!(*db.construction_check(decl).unwrap().value, []);
    // The BIR of `twice` was built once, and the check of `twice` is not discarded.
    let twice = DeclId::Function(function(&db, "twice"));
    assert_eq!(counters.discards(Computed::Check(twice, None)), 0);
    assert_eq!(db.diagnostics().unwrap(), []);
}

#[test]
fn a_member_lookup_is_discarded_by_an_injection_of_its_member_only() {
    let db = database(
        "class Point {\n\
         \x20   function other() ~> I32 { 1 }\n\
         \x20   comptime { inject(`{ function seen() ~> I32 { 2 } }`); }\n\
         }\n\
         function uses_seen() ~> I32 { Point::seen() }\n\
         function uses_other() ~> I32 { Point::other() }\n\
         function main() ~> I32 { uses_seen() }\n",
    );
    stop_before_first_block(&db);
    let point = class(&db, "Point");
    let seen = DeclId::Function(function(&db, "uses_seen"));
    let other = DeclId::Function(function(&db, "uses_other"));
    // Before the block, `Point::seen` is not found; `Point::other` is.
    assert!(
        !db.own_check_diagnostics(function(&db, "uses_seen"))
            .is_empty()
    );
    assert_eq!(*db.own_check_diagnostics(function(&db, "uses_other")), []);
    assert!(
        db.construction_check(seen)
            .unwrap()
            .record()
            .has(&Key::Member(point, "seen".into()))
    );
    db.program().unwrap();
    let counters = db.tracker().counters();
    assert!(counters.invalidations(&Key::Member(point, "seen".into())) >= 1);
    assert_eq!(
        counters.invalidations(&Key::Member(point, "other".into())),
        0
    );
    assert!(db.construction_check(seen).is_none());
    assert!(db.construction_check(other).is_some());
    assert_eq!(db.diagnostics().unwrap(), []);
}

#[test]
fn a_site_that_reads_the_member_list_is_discarded_by_a_field_of_its_class_only() {
    let db = database(
        "class Other {\n\
         \x20   comptime { probe(); inject(`{ function f() ~> I32 { 1 } }`); probe(); }\n\
         }\n\
         class Point {\n\
         \x20   x: I32;\n\
         \x20   comptime { probe(); inject(`{ y: I32; }`); probe(); }\n\
         }\n\
         function probe() ~> I32 { comptime field_count(Point) }\n\
         function main() ~> I32 { probe() }\n",
    );
    assert_eq!(db.diagnostics().unwrap(), []);
    let probe = function(&db, "probe");
    let site = db.unit_sites(probe)[0];
    let point = class(&db, "Point");
    let other = class(&db, "Other");
    let counters = db.tracker().counters();
    // Computed for `Other`'s block, reused after its injection and in `Point`'s block,
    // computed again after the field `y` was injected into `Point`; the end of
    // `Point`'s block changed its member list once more.
    assert_eq!(counters.computations(Computed::Site(site, None)), 2);
    assert!(counters.discards(Computed::Site(site, None)) >= 1);
    assert!(counters.invalidations(&Key::Members(other)) >= 1);
    assert!(counters.invalidations(&Key::Members(point)) >= 1);
    assert!(matches!(site, EvaluationSite::Transfer(_)));
}

#[test]
fn a_commit_discards_nothing_and_a_rollback_only_the_dependents_of_its_edits() {
    let db = database(
        "function main() ~> I32 { 0 }\n\
         function base() ~> I32 { 1 }\n\
         function uses() ~> I32 { helper() }\n\
         comptime { base(); }\n\
         comptime {\n\
         \x20   base();\n\
         \x20   inject(`{ function helper() ~> I32 { base() } }`);\n\
         \x20   uses();\n\
         \x20   inject(`{ function helper() ~> I32 { 2 } }`);\n\
         }\n",
    );
    db.diagnostics().unwrap();
    let base = function(&db, "base");
    let uses = function(&db, "uses");
    let module = db.entry_module().unwrap();
    let counters = db.tracker().counters();
    // The first block's commit kept the BIR of `base`, and the rollback of the second
    // kept it too: it read nothing that the undone injection changed.
    assert_eq!(counters.computations(Computed::Bir(base, None)), 1);
    assert!(db.construction_evaluation().memoized_bir(base).is_some());
    // Undoing the injection of `helper` changed its slot again, which discarded the BIR
    // of `uses`, which had read it.
    assert_eq!(
        counters.invalidations(&Key::Name(module, "helper".into())),
        2
    );
    assert_eq!(counters.computations(Computed::Bir(uses, None)), 1);
    assert!(db.construction_evaluation().memoized_bir(uses).is_none());
}

#[test]
fn class_events_change_only_the_keys_of_their_class() {
    let db = database(
        "class A {\n\
         \x20   comptime { inject(`{ t: I32; }`); FieldType(A, 0); inject(`{ t: I32; }`); }\n\
         \x20   later: I32;\n\
         }\n\
         class B {\n\
         \x20   z: I32;\n\
         }\n\
         function main() ~> I32 { 0 }\n",
    );
    db.diagnostics().unwrap();
    let a = class(&db, "A");
    let b = class(&db, "B");
    let program = db.program().unwrap();
    let z: FieldId = program
        .class(b)
        .unwrap()
        .members()
        .iter()
        .find_map(|&member| match member {
            MemberId::Field(field) => Some(field),
            MemberId::Function(_) | MemberId::ComptimeBlock(_) => None,
        })
        .unwrap();
    let counters = db.tracker().counters();
    // The finished block of `A` revealed `later`; the event "class complete" of each
    // class changed its own completeness key once.
    assert!(counters.invalidations(&Key::Member(a, "later".into())) >= 1);
    assert!(counters.invalidations(&Key::Members(a)) >= 1);
    assert_eq!(counters.invalidations(&Key::Complete(a)), 1);
    assert_eq!(counters.invalidations(&Key::Complete(b)), 1);
    // Nothing of `A` changed a key of `B`: its member list and slots never changed,
    // and its field's record changed once, when it was fixed.
    assert_eq!(counters.invalidations(&Key::Members(b)), 0);
    assert_eq!(counters.invalidations(&Key::Member(b, "z".into())), 0);
    assert_eq!(counters.invalidations(&Key::Field(z)), 1);
    // The record of the injected `t`, fixed by `FieldType` and discarded by the
    // rollback, changed twice; `later` and `z` once each.
    assert_eq!(
        counters.invalidations_where(|key| matches!(key, Key::Field(_))),
        4
    );
}

#[test]
fn a_nested_construction_and_its_hook_runs_invalidate_nothing_of_the_requester() {
    // The block of `a` builds `probe`, requests `b`, whose construction injects, runs
    // a hook and finalizes `b` while the block's run is on the active stack, then
    // builds `probe` and `uses` again.
    let db = project(&[
        (
            "main",
            "import b::count;\n\
             function probe() ~> I32 { 1 }\n\
             function uses() ~> I32 { count() }\n\
             comptime { probe(); count(); uses(); probe(); }\n\
             function main() ~> I32 { 0 }\n",
        ),
        (
            "b",
            "function tag(T: Type) ~> Unit {\n\
             \x20   inject(`{ function tag() ~> I32 { 7 } }`);\n\
             }\n\
             comptime { on_class_complete(tag); }\n\
             class Tagged { x: I32; }\n\
             comptime { inject(`{ function extra() ~> I32 { 2 } }`); }\n\
             export function count() ~> I32 { 1 }\n",
        ),
    ]);
    assert_eq!(db.diagnostics().unwrap(), []);
    let main = db.entry_module().unwrap();
    let b = db.ast().modules().find(|&module| module != main).unwrap();
    let probe = match db.lookup_in(main, "probe").unwrap() {
        Some(Definition::Function(id)) => id,
        other => panic!("{other:?}"),
    };
    let uses = match db.lookup_in(main, "uses").unwrap() {
        Some(Definition::Function(id)) => id,
        other => panic!("{other:?}"),
    };
    let tagged = match db.lookup_in(b, "Tagged").unwrap() {
        Some(Definition::Class(id)) => id,
        other => panic!("{other:?}"),
    };
    let counters = db.tracker().counters();
    // The nested construction's events happened under the block's run: an injection,
    // the hook run's injection into `Tagged`, its completion and `b` becoming Finalized.
    assert_eq!(counters.invalidations(&Key::Name(b, "extra".into())), 1);
    assert!(counters.invalidations(&Key::Member(tagged, "tag".into())) >= 1);
    assert_eq!(counters.invalidations(&Key::Complete(tagged)), 1);
    assert_eq!(counters.invalidations(&Key::Lifecycle(b)), 1);
    // None of them invalidated what the requester had computed.
    assert_eq!(counters.computations(Computed::Bir(probe, None)), 1);
    assert_eq!(counters.discards(Computed::Bir(probe, None)), 0);
    // Reading the Finalized `b` recorded nothing: the check of `uses` holds no key of
    // `b`.
    let check = db.construction_check(DeclId::Function(uses)).unwrap();
    assert!(!check.record().has(&Key::Name(b, "count".into())));
    assert!(!check.record().has(&Key::Lifecycle(b)));
}

#[test]
fn kept_diagnostics_are_the_same_with_reuse_as_without() {
    // The second block reuses the BIR of `base` and keeps the `E0005` (a name that is
    // not found) of `broken`.
    let text = "function broken() ~> Unit { missing(); }\n\
                function base() ~> I32 { 1 }\n\
                comptime { base(); }\n\
                comptime { base(); broken(); }\n\
                function main() ~> I32 { 0 }\n";
    let kept = |db: &Database| -> Vec<Vec<backseat_diagnostics::Diagnostic>> {
        db.block_outcomes()
            .unwrap()
            .iter()
            .map(|outcome| outcome.kept_diagnostics().to_vec())
            .collect()
    };
    let db = database(text);
    let mut conservative = database(text);
    conservative.set_conservative_invalidation(true);
    let reused = kept(&db);
    assert_eq!(reused, kept(&conservative));
    assert_eq!(reused.iter().map(Vec::len).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(
        db.diagnostics().unwrap(),
        conservative.diagnostics().unwrap()
    );
    let base = function(&db, "base");
    assert_eq!(
        db.tracker()
            .counters()
            .computations(Computed::Bir(base, None)),
        1
    );
}

/// The factory of decision 0029-parameter-dependent-paths, whose field type looks up `Make`.
const WRAP: &str = "function Wrap(T: Type) ~> Type {\n    class { inner: T::Make(); }\n}\n";

/// The compile-time blocks of the class `class`, in source order.
fn blocks_of(db: &Database, class: ClassId) -> Vec<ComptimeBlockId> {
    crate::scope::class_blocks(db.ast(), class)
}

/// The dependency record of the only evaluation site of the function `name`.
fn site_record(db: &Database, name: &str) -> std::rc::Rc<super::Record> {
    let site = db.unit_sites(function(db, name))[0];
    db.construction_evaluation()
        .site_record(site)
        .expect("the site's result is memoized and valid")
}

/// The member slots with the name `name` that `record` holds.
fn member_slots(record: &super::Record, name: &str) -> Vec<ClassId> {
    record
        .keys()
        .filter_map(|key| match key {
            Key::Member(class, member) if &**member == name => Some(*class),
            Key::Name(..)
            | Key::Member(..)
            | Key::Members(_)
            | Key::Complete(_)
            | Key::Field(_)
            | Key::Lifecycle(_)
            | Key::Context(_)
            | Key::Everything => None,
        })
        .collect()
}

#[test]
fn a_lookup_records_its_member_slot_and_so_far_the_completeness_key() {
    // Decision 0029-parameter-dependent-paths, §10: while `P`'s first block runs, `Q` is
    // complete and has `Make`, `P` has no `Make` yet ("so far"). Each site's result records the
    // member slot that its lookup read, found or not; only the "so far" one reads `P`'s
    // completeness key.
    let db = database(&format!(
        "class Q {{\n\
         \x20   function Make() ~> Type {{ I32 }}\n\
         }}\n\
         class P {{\n\
         \x20   comptime {{ found(); missing(); }}\n\
         \x20   comptime {{ }}\n\
         \x20   function Make() ~> Type {{ I32 }}\n\
         }}\n\
         {WRAP}\
         function found() ~> I32 {{ comptime field_count(Wrap(Q)) }}\n\
         function missing() ~> I32 {{ comptime field_count(Wrap(P)) }}\n\
         function main() ~> I32 {{ 0 }}\n"
    ));
    let p = class(&db, "P");
    let q = class(&db, "Q");
    db.cancel_at(CancelPoint::Block(blocks_of(&db, p)[1]));
    assert_eq!(db.program().map(|_| ()), Err(Canceled));
    db.execution_policy().cancellation.reset();
    let found = site_record(&db, "found");
    assert_eq!(member_slots(&found, "Make"), [q]);
    assert!(!found.has(&Key::Complete(q)));
    let missing = site_record(&db, "missing");
    assert_eq!(member_slots(&missing, "Make"), [p]);
    assert!(missing.has(&Key::Complete(p)));
}

#[test]
fn lookups_on_created_types_record_nothing() {
    // `Point::Make()` creates a type whose own `Make` the lookup of `Wrap` finds. The site's
    // result, computed in `Point`'s block while the module is not Finalized, holds the slot of
    // `Point::Make`, which the static path read, and no slot of the created type's class.
    let db = database(&format!(
        "class Point {{\n\
         \x20   function Make() ~> Type {{\n\
         \x20       class {{ function Make() ~> Type {{ I32 }} }}\n\
         \x20   }}\n\
         \x20   comptime {{ created(); }}\n\
         }}\n\
         {WRAP}\
         function created() ~> I32 {{ comptime field_count(Wrap(Point::Make())) }}\n\
         function main() ~> I32 {{ created() }}\n"
    ));
    assert_eq!(db.diagnostics().unwrap(), []);
    let point = class(&db, "Point");
    let record = site_record(&db, "created");
    assert_eq!(member_slots(&record, "Make"), [point]);
    assert!(
        !record
            .keys()
            .any(|key| matches!(key, Key::Complete(_) | Key::Members(_)))
    );
}

#[test]
fn a_lookup_in_a_class_of_a_finalized_module_records_nothing() {
    // `main`'s block requests `shapes`, which is Finalized when the site of `probe` looks up
    // `Point::Make`: the record holds no key of `shapes`.
    let db = project(&[
        (
            "main",
            "import shapes::Point;\n\
             function Wrap(T: Type) ~> Type {\n    class { inner: T::Make(); }\n}\n\
             function probe() ~> I32 { comptime field_count(Wrap(Point)) }\n\
             comptime { probe(); }\n\
             function main() ~> I32 { probe() }\n",
        ),
        (
            "shapes",
            "export class Point {\n    function Make() ~> Type { I32 }\n}\n",
        ),
    ]);
    assert_eq!(db.diagnostics().unwrap(), []);
    let main = db.entry_module().unwrap();
    let shapes = db.ast().modules().find(|&module| module != main).unwrap();
    let record = site_record(&db, "probe");
    assert_eq!(member_slots(&record, "Make"), Vec::<ClassId>::new());
    assert!(!record.has(&Key::Lifecycle(shapes)));
}

#[test]
fn a_lookup_in_another_module_records_its_slot_until_that_module_is_finalized() {
    // The hook of `shapes` runs `derive::add_tag` for `Point` while `shapes` is being
    // constructed; the handler calls `probe`, whose site looks up `shapes::Point::Make`. The
    // lookup reads the slot of the class of the module that is not Finalized.
    let db = project(&[
        ("main", "function main() ~> I32 { 0 }\n"),
        (
            "derive",
            "import shapes::Point;\n\
             export function add_tag(T: Type) ~> Unit { probe(); }\n\
             function Wrap(T: Type) ~> Type {\n    class { inner: T::Make(); }\n}\n\
             function probe() ~> I32 { comptime field_count(Wrap(Point)) }\n",
        ),
        (
            "shapes",
            "import derive::add_tag;\n\
             init { on_class_complete(add_tag); }\n\
             export class Point {\n\
             \x20   function Make() ~> Type { I32 }\n\
             }\n",
        ),
    ]);
    let main = db.entry_module().unwrap();
    let modules: Vec<_> = db
        .ast()
        .modules()
        .filter(|&module| module != main)
        .collect();
    let point = modules
        .iter()
        .find_map(|&module| match db.lookup_in(module, "Point").unwrap() {
            Some(Definition::Class(class)) if db.ast().module_of(class) == Some(module) => {
                Some(class)
            }
            _ => None,
        })
        .unwrap();
    let probe = modules
        .iter()
        .find_map(|&module| match db.lookup_in(module, "probe").unwrap() {
            Some(Definition::Function(function)) => Some(function),
            _ => None,
        })
        .unwrap();
    assert_eq!(db.diagnostics().unwrap(), []);
    let counters = db.tracker().counters();
    // The site was computed during the hook run, with the slot of `Point::Make` in its record.
    assert!(counters.computations(Computed::Site(db.unit_sites(probe)[0], None)) >= 1);
    assert!(counters.invalidations(&Key::Complete(point)) >= 1);
    let site = db.unit_sites(probe)[0];
    let record = db
        .construction_evaluation()
        .site_record(site)
        .expect("the site's result is memoized and valid");
    assert_eq!(member_slots(&record, "Make"), [point]);
}

#[test]
fn injecting_the_looked_up_static_function_discards_the_failed_value() {
    // Decision 0029-parameter-dependent-paths, §15: asked before the construction, the site of
    // `missing` fails, since `P` has no `Make` yet; the unrelated injection into `Other` keeps
    // the failed value, `P`'s block injects `Make`, which discards it, and the constructed
    // program computes it again, with the class's one field.
    let text = format!(
        "class Other {{\n\
         \x20   comptime {{ inject(`{{ function unrelated() ~> I32 {{ 1 }} }}`); }}\n\
         }}\n\
         class P {{\n\
         \x20   comptime {{ inject(`{{ function Make() ~> Type {{ I32 }} }}`); }}\n\
         }}\n\
         {WRAP}\
         function missing() ~> I32 {{ comptime field_count(Wrap(P)) }}\n\
         function main() ~> I32 {{ missing() }}\n"
    );
    let db = database(&text);
    let p = class(&db, "P");
    let other = class(&db, "Other");
    stop_before_first_block(&db);
    let site = db.unit_sites(function(&db, "missing"))[0];
    assert!(matches!(
        crate::evaluation::evaluate_site(&db, site),
        Ok(Err(_))
    ));
    let record = db.construction_evaluation().site_record(site).unwrap();
    assert_eq!(member_slots(&record, "Make"), [p]);
    // Run the blocks one at a time: after `Other`'s block, the failed value is still valid.
    db.cancel_at(CancelPoint::Block(blocks_of(&db, p)[0]));
    assert_eq!(db.program().map(|_| ()), Err(Canceled));
    db.execution_policy().cancellation.reset();
    let counters = db.tracker().counters();
    assert!(counters.invalidations(&Key::Member(other, "unrelated".into())) >= 1);
    assert!(db.construction_evaluation().site_record(site).is_some());
    db.program().unwrap();
    assert!(counters.invalidations(&Key::Member(p, "Make".into())) >= 1);
    assert!(db.construction_evaluation().site_record(site).is_none());
    assert_eq!(db.diagnostics().unwrap(), []);
    assert_eq!(
        crate::evaluation::evaluate_site(&db, site),
        Ok(Ok(crate::Value::I32(1)))
    );
}

#[test]
fn a_marked_name_is_a_lookup_of_its_body() {
    // Decision 0035-hygiene-bound-names, §10: the marked path `#helper` is resolved when the
    // body of `probe` is checked, so its slot is in the check's record. Before the block, it
    // is not found (`E0005`, a name that is not found); the injection of `helper` discards
    // the check, which then finds it.
    let db = database(
        "function main() ~> I32 { 0 }\n\
         function probe() ~> TokenSequence { `{ #helper() }` }\n\
         comptime {\n\
         \x20   inject(`{ function helper() ~> I32 { 42 } }`);\n\
         \x20   probe();\n\
         }\n",
    );
    stop_before_first_block(&db);
    let probe = function(&db, "probe");
    let decl = DeclId::Function(probe);
    let module = db.entry_module().unwrap();
    let slot = Key::Name(module, "helper".into());
    assert_eq!(db.own_check_diagnostics(probe).len(), 1);
    assert!(db.construction_check(decl).unwrap().record().has(&slot));

    db.program().unwrap();
    let counters = db.tracker().counters();
    assert_eq!(counters.invalidations(&slot), 1);
    assert_eq!(counters.computations(Computed::Check(decl, None)), 2);
    assert_eq!(counters.discards(Computed::Check(decl, None)), 1);
    assert_eq!(*db.construction_check(decl).unwrap().value, []);
    assert_eq!(db.diagnostics().unwrap(), []);
}

#[test]
fn a_marked_name_is_not_discarded_by_an_unrelated_injection() {
    let db = database(
        "function main() ~> I32 { 0 }\n\
         function helper() ~> I32 { 42 }\n\
         function probe() ~> TokenSequence { `{ #helper() }` }\n\
         comptime {\n\
         \x20   probe();\n\
         \x20   inject(`{ function unrelated() ~> I32 { 1 } }`);\n\
         \x20   probe();\n\
         }\n",
    );
    assert_eq!(db.diagnostics().unwrap(), []);
    let decl = DeclId::Function(function(&db, "probe"));
    let counters = db.tracker().counters();
    assert_eq!(counters.computations(Computed::Check(decl, None)), 1);
    assert_eq!(counters.discards(Computed::Check(decl, None)), 0);
}
