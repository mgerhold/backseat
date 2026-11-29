# Decision records

This directory records significant decisions together with their rationale, as proposed in [development §9](../architecture/development.md#9-documentation-and-decision-records). Record a decision when it is made — for example a library substitution, a change with architectural impact, or a choice with significant maintenance cost.

## Naming

One Markdown file per decision, named `NNNN-short-title.md`, where `NNNN` is a four-digit sequence number (`0001`, `0002`, …) and `short-title` is a short kebab-case summary, e.g. `0001-use-rowan-for-cst.md`. Numbers are never reused.

## Required sections

Each record contains the following sections:

- **Status** — one of:
  - *Proposed*: under discussion, not yet binding.
  - *Accepted*: agreed and binding.
  - *Superseded*: replaced by a later record; link to the superseding record.
- **Context** — the problem and the forces that motivate the decision.
- **Decision** — what was decided.
- **Alternatives** — options considered and why they were not chosen.
- **Consequences** — resulting benefits, costs and follow-up work.

When a decision affects language semantics or the architecture, also update the [language design record](../language/language-design-decisions.md) or the [architecture document](../architecture/architecture.md) accordingly.
