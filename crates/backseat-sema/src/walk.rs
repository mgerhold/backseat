//! The traversal of expression trees shared by the analyses of function
//! bodies: name resolution ([`BodyScopes`](crate::scope::BodyScopes)), type
//! inference and checking ([`typeck`](crate::typeck)) and the collection of
//! evaluation sites ([`Sites`](crate::evaluation::Sites)).
//!
//! [`ExprWalk`] is the only place in this crate that knows the children of
//! each kind of [`Expr`]; the analyses match on the kinds only for what they
//! do with an expression.

use backseat_ast::{Ast, Expr, ExprId, Stmt};

use crate::scope::{member_type_positions, type_position_expr};

/// An event of an [`ExprWalk`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WalkEvent {
    /// The walk reaches the expression, before any of its children.
    Enter(ExprId),
    /// The walk leaves the expression, after all of its children (or right
    /// after its [`Enter`](WalkEvent::Enter) event if it has none or they
    /// are [skipped](ExprWalk::skip_children)).
    Exit(ExprId),
}

/// A depth-first walk of the expression tree below a root expression, in
/// source order, as a sequence of [`WalkEvent`]s.
///
/// Every expression of the tree is entered once and exited once, and the
/// events of its subtree lie between its own: an expression is entered
/// before its children and exited after them. So the `Enter` events alone
/// are a pre-order walk and the `Exit` events alone a post-order walk. The
/// children of an expression are visited in source order: the callee of a
/// call, then its arguments; the operand of a `comptime` expression; the
/// expressions of the statements of an unsafe block, then its tail
/// (decision 0017-first-output-slice, §5); the expressions of the splices
/// of a token-sequence literal (decision 0021-reflection, §4); the
/// expressions of the member type positions of an anonymous class, in
/// member order (decision 0022-factories-and-identity, §3). A `comptime let` statement in an
/// unsafe block, which the parser rejects and lowering never produces, is
/// not visited. An ID
/// that does not denote an expression of the AST (from erroneous source) is
/// visited like an expression without children.
///
/// The walk keeps its pending events on an explicit stack instead of
/// recursing, so deeply nested expressions cannot overflow the call stack.
///
/// Right after an `Enter` event, [`ExprWalk::skip_children`] prunes the
/// subtree of the entered expression, so that its `Exit` event follows
/// next. A walk that does that iterates with `while let Some(event) =
/// walk.next()`, because a `for` loop borrows the walk.
#[derive(Clone, Debug)]
pub(crate) struct ExprWalk<'ast> {
    /// The AST that owns the expressions.
    ast: &'ast Ast,
    /// The pending events; the next one is on top.
    pending: Vec<WalkEvent>,
    /// The expression of the last `Enter` event if its children are not
    /// scheduled yet. They are scheduled lazily, by the next call of
    /// [`Iterator::next`], so that [`ExprWalk::skip_children`] can prune
    /// them before.
    entered: Option<ExprId>,
}

impl<'ast> ExprWalk<'ast> {
    /// A walk of the expression `root` of `ast` and its subexpressions.
    pub(crate) fn new(ast: &'ast Ast, root: ExprId) -> Self {
        Self {
            ast,
            pending: vec![WalkEvent::Enter(root)],
            entered: None,
        }
    }

    /// Skips the children of the expression that the walk has just entered:
    /// its `Exit` event comes next.
    ///
    /// Has no effect unless the last event was an `Enter` event.
    pub(crate) fn skip_children(&mut self) {
        if let Some(id) = self.entered.take() {
            self.pending.push(WalkEvent::Exit(id));
        }
    }
}

impl Iterator for ExprWalk<'_> {
    type Item = WalkEvent;

    fn next(&mut self) -> Option<WalkEvent> {
        if let Some(id) = self.entered.take() {
            self.pending.push(WalkEvent::Exit(id));
            // The children are pushed in reverse, so that they are entered
            // in source order.
            match self.ast.expr(id) {
                Some(Expr::Call { callee, args }) => {
                    self.pending
                        .extend(args.iter().rev().map(|&arg| WalkEvent::Enter(arg)));
                    self.pending.push(WalkEvent::Enter(*callee));
                }
                Some(Expr::Comptime { operand } | Expr::Group { inner: operand }) => {
                    self.pending.push(WalkEvent::Enter(*operand));
                }
                Some(Expr::Unsafe { body }) => {
                    if let Some(block) = self.ast.block(*body) {
                        let statements = block.statements().iter().filter_map(|&statement| {
                            match self.ast.stmt(statement) {
                                Some(Stmt::Expr { expr }) => Some(*expr),
                                Some(Stmt::ComptimeLet { .. }) | None => None,
                            }
                        });
                        let children: Vec<ExprId> = statements.chain(block.tail()).collect();
                        self.pending
                            .extend(children.iter().rev().map(|&child| WalkEvent::Enter(child)));
                    }
                }
                // The expressions of the splices of a literal, in source order
                // (decision 0021-reflection, §4); the splices of a nested
                // literal are tokens of this one.
                Some(Expr::TokenSequence(tokens)) => {
                    self.pending.extend(
                        tokens
                            .splices()
                            .iter()
                            .rev()
                            .map(|splice| WalkEvent::Enter(splice.expr())),
                    );
                }
                // The expressions of the type positions of the members of an
                // anonymous class, in member order: they are evaluated as
                // part of its creation (decision 0022-factories-and-identity,
                // §3). The bodies of its static functions are not.
                Some(Expr::Class(class)) => {
                    let children: Vec<ExprId> = member_type_positions(self.ast, *class)
                        .into_iter()
                        .filter_map(|(_, type_expr)| type_position_expr(self.ast, type_expr))
                        .collect();
                    self.pending
                        .extend(children.iter().rev().map(|&child| WalkEvent::Enter(child)));
                }
                // An expanded operator use stands for its expansion, a
                // detached subtree linked from it (decision 0034, §8); its
                // written operands are not analyzed.
                Some(Expr::Operator { .. }) if self.ast.expansion(id).is_some() => {
                    if let Some(root) = self.ast.expansion(id) {
                        self.pending.push(WalkEvent::Enter(root));
                    }
                }
                // The left side of a path is a type position, which the
                // scopes walk as an owner of its own. An operator use
                // without an expansion is an error node.
                Some(
                    Expr::IntLiteral(_)
                    | Expr::Name(_)
                    | Expr::Unit
                    | Expr::Path { .. }
                    | Expr::Operator { .. }
                    | Expr::Error,
                )
                | None => {}
            }
        }
        let event = self.pending.pop()?;
        if let WalkEvent::Enter(id) = event {
            self.entered = Some(id);
        }
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use crate::module::AllModules;
    use backseat_ast::{ArgumentList, Provenance, lower};
    use backseat_base::{SourceMap, Span, TextRange};

    use super::*;

    /// Parses and lowers `text`, a file with one function whose body has a
    /// tail expression, and returns the AST with that tail expression.
    fn parse_tail(text: &str) -> (Ast, ExprId) {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        assert!(parse.diagnostics().is_empty(), "{text}");
        let ast = lower(&parse).unwrap();
        let (_, function) = ast.all_functions().next().unwrap();
        let tail = ast.block(function.body()).unwrap().tail().unwrap();
        (ast, tail)
    }

    /// The events of a walk of the tail expression of the body `body`,
    /// each written as `>` (enter) or `<` (exit) and the source text of the
    /// expression. The children of each expression whose text satisfies
    /// `skip` are skipped.
    fn trace(body: &str, skip: impl Fn(&str) -> bool) -> Vec<String> {
        let text = format!("function main() ~> I32 {{ {body} }}");
        let (ast, tail) = parse_tail(&text);
        let source = |id: ExprId| {
            let span = ast.provenance(id).unwrap().span().unwrap();
            let range = span.range();
            text.get(usize::from(range.start())..usize::from(range.end()))
                .unwrap()
        };
        let mut events = Vec::new();
        let mut walk = ExprWalk::new(&ast, tail);
        while let Some(event) = walk.next() {
            match event {
                WalkEvent::Enter(id) => {
                    events.push(format!("> {}", source(id)));
                    if skip(source(id)) {
                        walk.skip_children();
                    }
                }
                WalkEvent::Exit(id) => events.push(format!("< {}", source(id))),
            }
        }
        events
    }

    #[test]
    fn a_walk_enters_and_exits_in_source_order() {
        assert_eq!(
            trace("f(g(1), comptime h(2), 3)", |_| false),
            [
                "> f(g(1), comptime h(2), 3)",
                "> f",
                "< f",
                "> g(1)",
                "> g",
                "< g",
                "> 1",
                "< 1",
                "< g(1)",
                "> comptime h(2)",
                "> h(2)",
                "> h",
                "< h",
                "> 2",
                "< 2",
                "< h(2)",
                "< comptime h(2)",
                "> 3",
                "< 3",
                "< f(g(1), comptime h(2), 3)",
            ]
        );
    }

    #[test]
    fn a_walk_visits_the_statements_and_the_tail_of_an_unsafe_block() {
        assert_eq!(
            trace("unsafe { f(1); unsafe { 2 }; 3 }", |_| false),
            [
                "> unsafe { f(1); unsafe { 2 }; 3 }",
                "> f(1)",
                "> f",
                "< f",
                "> 1",
                "< 1",
                "< f(1)",
                "> unsafe { 2 }",
                "> 2",
                "< 2",
                "< unsafe { 2 }",
                "> 3",
                "< 3",
                "< unsafe { f(1); unsafe { 2 }; 3 }",
            ]
        );
        // Without a tail, only the statements are visited.
        assert_eq!(
            trace("unsafe { 1; }", |_| false),
            ["> unsafe { 1; }", "> 1", "< 1", "< unsafe { 1; }"]
        );
    }

    #[test]
    fn a_walk_visits_the_splices_of_a_literal_but_not_those_of_a_nested_one() {
        assert_eq!(
            trace("`{ $(f(1)) `{ $(2) }` $(3) }`", |_| false),
            [
                "> `{ $(f(1)) `{ $(2) }` $(3) }`",
                "> f(1)",
                "> f",
                "< f",
                "> 1",
                "< 1",
                "< f(1)",
                "> 3",
                "< 3",
                "< `{ $(f(1)) `{ $(2) }` $(3) }`",
            ]
        );
    }

    #[test]
    fn a_walk_visits_the_callee_of_a_chained_call_first() {
        assert_eq!(
            trace("f(1)(2)", |_| false),
            [
                "> f(1)(2)",
                "> f(1)",
                "> f",
                "< f",
                "> 1",
                "< 1",
                "< f(1)",
                "> 2",
                "< 2",
                "< f(1)(2)",
            ]
        );
    }

    #[test]
    fn skipping_children_prunes_the_subtree_but_keeps_the_exit() {
        assert_eq!(
            trace("f(comptime g(1), h(2))", |text| text
                .starts_with("comptime")),
            [
                "> f(comptime g(1), h(2))",
                "> f",
                "< f",
                "> comptime g(1)",
                "< comptime g(1)",
                "> h(2)",
                "> h",
                "< h",
                "> 2",
                "< 2",
                "< h(2)",
                "< f(comptime g(1), h(2))",
            ]
        );
        // Skipping the root leaves only its own events.
        assert_eq!(trace("f(1)", |_| true), ["> f(1)", "< f(1)"]);
    }

    #[test]
    fn skipping_children_after_an_exit_has_no_effect() {
        let (ast, tail) = parse_tail("function main() ~> I32 { f(1) }");
        let mut walk = ExprWalk::new(&ast, tail);
        let mut events = Vec::new();
        while let Some(event) = walk.next() {
            if matches!(event, WalkEvent::Exit(_)) {
                walk.skip_children();
            }
            events.push(event);
        }
        // Enter and exit the call, its callee and its argument.
        assert_eq!(events.len(), 6);
        assert_eq!(events.first(), Some(&WalkEvent::Enter(tail)));
        assert_eq!(events.last(), Some(&WalkEvent::Exit(tail)));
    }

    #[test]
    fn an_unknown_expression_has_no_children() {
        let (_, tail) = parse_tail("function main() ~> I32 { f(1) }");
        let empty = Ast::new();
        let events: Vec<_> = ExprWalk::new(&empty, tail).collect();
        assert_eq!(events, [WalkEvent::Enter(tail), WalkEvent::Exit(tail)]);
    }

    #[test]
    fn deep_trees_do_not_overflow_the_stack() {
        // Far deeper than the parser accepts, and deep enough that a
        // recursive walk would overflow the stack of a test thread.
        const DEPTH: usize = 200_000;
        let mut sources = SourceMap::new();
        let file = sources.add("deep.bs", "").unwrap();
        let provenance = Provenance::Source(Span::new(file, TextRange::default()));
        let mut ast = Ast::new();
        let leaf = ast
            .alloc_expr(Expr::Name("f".to_owned()), provenance.clone())
            .unwrap();
        // Alternate calls (as the callee) and `comptime` expressions.
        let mut ids = vec![leaf];
        for level in 1..DEPTH {
            let inner = *ids.last().unwrap();
            let expr = if level % 2 == 0 {
                Expr::Comptime { operand: inner }
            } else {
                Expr::Call {
                    callee: inner,
                    args: ArgumentList::new(Vec::new(), provenance.clone()),
                }
            };
            ids.push(ast.alloc_expr(expr, provenance.clone()).unwrap());
        }
        let root = *ids.last().unwrap();
        let events: Vec<_> = ExprWalk::new(&ast, root).collect();
        // The root is entered first and the leaf last; then they are exited
        // in the opposite order.
        let expected: Vec<_> = ids
            .iter()
            .rev()
            .map(|&id| WalkEvent::Enter(id))
            .chain(ids.iter().map(|&id| WalkEvent::Exit(id)))
            .collect();
        assert_eq!(events, expected);
    }
}
