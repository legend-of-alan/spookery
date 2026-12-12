# Design principles

How Spookery should be built, for design discussions, refactors and reviews. These principles state what we aim for.

## Code structure and style

- **Keep it simple.** The best fix is often deleting code. Before you write something new, check whether you can remove, reuse or derive what you need from what's already there. Build only as much as the job needs. Add a type, helper or flag only when more than one caller needs it. CI shows a `Net: +N production, +M tests` notice on its check run for the lines it adds or removes. If it grows the code, say why in the PR body. Simple means only the abstractions the job needs: split a growing or mixed-job file into focused submodules.
- **Deep modules, local behavior.** A module offers a small interface and does a lot of work behind it. The code for one behavior lives together, so a reader traces it in one place and a change touches few files. A module's parts nest under it, as `journal/line.rs` sits under `journal`. An abstraction earns its place when it gathers a behavior into one spot and makes it easier to follow or change. A wrapper that only passes a call through is not one.
- **Similar modules share a shape.** Sibling modules that do parallel jobs, such as the round stages in `round/stages/`, use the same file layout, the same entry point name and signature, and the same section order. Then learning one teaches the rest.
- **A file reads top-down.** Put the public entry point first and the helpers below it, in the order they're called. Group code by the job it does, with the structs and functions of one job together.
- **Use the words people already know.** Good code reads the way people expect, like WASD in a game. Names follow [Naming](STYLE-GUIDE.md#naming).
- **Errors and invariants.** Return a `Result` for anything a pack, save, player or GM can get wrong, and keep `expect` for broken internal invariants, which are bugs.
- **Fix the cause.** When something fails, find out why and fix that cause.

## Architecture and state

- **Layers.** Folders mirror the architecture. [Engine layers](ENGINE-ARCHITECTURE.md#engine-layers) has the rows. Review keeps this.
  - **Dependency direction.** A lower layer never imports a higher one. Upward edges and cycles are banned. `game/ecs/` and `game/pack_defs/` are leaves that do not import each other or their parent `game`, and `game/pack_defs/` may use protocol.
  - **Open and closed layers.** A closed layer can't be skipped. An open layer is one a caller above may pass through to reach the layer below it. The closed run chain goes through the next step only where it keeps a single writer: `round` through `session`, and storage through its owners. Storage is an owned service beside the chain. Open rows get facts as arguments and leave I/O to their owners.
  - **Calls and locks.** A read-only getter on a lower type counts as naming it, and a method that changes state or does I/O is a call. Entry points sit above the chain, writers take the `PackGuard`, and read-only ones take a read lock or none.
  - **Impls and re-exports.** An impl block belongs to the layer of its file. Put a trait impl next to the type's declaration by default, including impls of external traits such as `Display` or `Serialize`. If the trait lives in a higher layer than the type, or the type is external, put the impl next to the trait instead. A module never re-exports up, and only `lib.rs` re-exports, for the public API.
- **Say it once.** Each message, rule, check or format should live in one place. If you find the same thing in two places, merge them. When docs and code disagree, fix the one that is wrong in the same PR.
  - **World state and pack defs.** World state lives in the save, as ECS components in `game/ecs/`, and a pack def is a template: gameplay finds an entity in the world and reads its def through the entity's id, never by walking the defs.
  - **Start and shared fields.** Each def field is a start value, which spawn copies into the save and the save owns from then on, or a shared value, which is read through its id and never copied, never both ([Start and shared fields](pack-reference.md#start-and-shared-fields)).
- **Data-oriented.** Components in `game/ecs/` are laid out for cache coherence and data locality, stored together and iterated in order. **Say it once.** says where world state lives. Packs are data: loading compiles the pack into `PackDefs`, and spawn copies start values into the save.
- **Derive only what a use needs.** A type derives or implements a trait, such as `Clone`, `PartialEq`, `Default` or `Serialize`, only when a use needs it. Game-state and authority types, such as `World`, `Save`, `PackDefs` and their `undo::Store`s, have one owner and never implement `Clone`, derived or by hand. Move, borrow, share an immutable value through an `Arc`, or build a fresh one instead. Only small values, such as ids, components, one rule or an effect, may be `Clone`. Reviewers check this.
- **Libraries are for others too.** `protocol`, `agent`, `client-net` and `model` exist so other clients and GMs can be written. They stay their own crates even when this repository has only one consumer.

## Testing

- **Scenario first.** Write the BDD scenario that describes what a player, GM or pack author sees, then the code. Scenarios test behavior, so they stay green through a refactor.
- **Test it once.** Each behavior gets one test, at the layer where a player, GM or pack author sees it. [Testing](TESTING-PRINCIPLES.md) has the details.
- **Use the real path.** Tests should use the same code path as the real program. Fix the test or the design when a test wants a shorter path.

## Performance and builds

- **Fast by default.** App logic should run quickly and, when possible, in parallel. Parallel work keeps the same results, so the journal replays the same way every time.
- **Productive.** Changes should compile quickly. Keep the crate and feature split, and keep heavy dependencies behind the crate or feature that needs them, so a check compiles only what it needs.
