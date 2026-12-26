# 0538. The contracts' types follow one set of wire conventions, and the domain owns the unions it reads

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every frontend exchanges the types in `crates/kchess-contracts/src/types/mod.rs` and the area
files beside it with the core, as JSON. A frontend written against the wire schema has to be able
to predict a field's name and whether it is sent, without reading each Rust type. Some string
unions are read by chess and training rules in `kchess-domain`, which cannot depend on the
contracts.

## Decision
- Field names are camelCase on the wire (`#[serde(rename_all = "camelCase")]`). An `Option`
  field is omitted when absent unless the field's own serde attributes say otherwise.
- A string-literal union is a Rust enum made with `kchess_domain::union!`. `wire_enum!` also
  emits the array of its wire values under the given constant's name (`SPEEDS`, ...);
  `union!` does not.
- The unions domain rules read are declared in `kchess-domain` and re-exported by the contracts,
  so they have one definition.
- A type that extends a parent's fields holds the parent `#[serde(flatten)]`.
- The types live in one file per area, each re-exported from `types`, so a type's path is
  `types::Name` whichever file holds it. What every area shares (`Reply`, `ProfileArea`,
  `ProfileChange`, `AlertOwner`) stays in `types/mod.rs`.
- `union!` emits a union's own attributes after its `#[derive(...)]`, so a `#[serde(...)]` among
  them belongs to the serde derive.

## Consequences
A new wire type follows these attributes; a field that must be sent as `null` rather than
omitted, or read as absent, null or a value (`present_or_null`), says so with its own serde
attributes. Moving a type between area files changes no path a caller uses.

Moving the union's attributes above the derive would detach its serde attributes from the derive.

## Where
- `crates/kchess-contracts/src/types/mod.rs`: the module, `present_or_null`
- `crates/kchess-domain/src/wire.rs`: `union!`, `wire_enum!`
