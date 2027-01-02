# Salsa spikes for #501 (decision 0037)

Standalone crates against `salsa = "=0.29.0"`, each its own workspace with its
own `Cargo.lock`, not members of the Backseat workspace. This branch is kept as
evidence for decision 0037 and is never merged.

| Spike | Claim it checks |
| --- | --- |
| `write-in-query` | A query cannot write an input; a write from outside cancels the running query, which then runs again from the start. |
| `undo-write` | Undoing a write is another write; setters never compare values; backdating stops the cascade. |
| `tracked-struct-identity` | A tracked struct created again keeps its ID and updates its `#[tracked]` fields in place; with the members in its identity it gets a new ID and the old one is deleted; a struct cannot be held across a write. |
| `cycle-result` | A cycle panics by default; `cycle_result` gives every query of the cycle the fallback, calls it more than once per query, and rejects accumulated diagnostics. |
| `cancel-unwind` | Cancellation unwinds with `Cancelled`; a canceled query stores nothing; eviction executes a query again, so an external action repeats unless a log outside Salsa records it; values must be `Send + Sync`. |

Run every spike inside the pinned environment:

```sh
for spike in spikes/salsa/*/; do
    (cd "$spike" && cargo run --locked -q && cargo test --locked -q)
done
```

Each program asserts what it prints, so a run that ends with `ok` confirms the
claims for salsa 0.29.0.
