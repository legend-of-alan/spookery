# Docs

Start with the [README](../README.md) to build and play. This page points at everything else.

| Doc | What it's for |
| --- | --- |
| [Engine guarantees](engine-guarantees.md) | What the engine promises. The feature files test it, and they win if the two disagree. |
| [Write your first pack](first-pack.md) | A walkthrough that starts from `spook new` and makes your first edits. |
| [Pack reference](pack-reference.md) | Every pack field, for people and agents writing packs. |
| [Expressions](spec.md) | The small number language pack fields use, like `2d6` or `self.might`. |
| [Protocol](protocol.md) | The protocol for player clients and GMs, including how to point a coding agent at the host. |
| [Game terms](GAME-TERMS.md) | Game terms for players and pack authors. |
| [Glossary](../GLOSSARY.md) | The one word each concept gets in code and docs, and the words not to substitute for it. |
| [Hosting](HOSTING.md) | Host options, the GM, and what a model GM is sent. |
| [Architecture](ARCHITECTURE.md) | Product principles, repo layout and crate boundaries. |
| [Engine architecture](ENGINE-ARCHITECTURE.md) | Engine layers and the invariants of a round. |
| [CONTRIBUTING](../CONTRIBUTING.md) | Issue rules, PR titles and CI. |
| [Agent evals](agent-evals.md) | Running and comparing agent evals of the model GM, and adding a case. |
| [Design principles](DESIGN-PRINCIPLES.md) | How Spookery should be built. |
| [Style guide](STYLE-GUIDE.md) | Naming, comments, logs and output. |
| [Testing principles](TESTING-PRINCIPLES.md) | What belongs in a test. |

The license split is in the [root README](../README.md#license). Do not restore `docs/legacy_architecture/` or `docs/adr/`.
