# Testing principles

What belongs in a Spookery test, and what does not.

A test earns its place by failing when something a player, GM or pack author would notice changes. Check a new test against this list before you add it.

- **Extend, don't duplicate.** If a scenario already shows the behavior, extend or rename it instead of adding another. Don't add a wire-level scenario that repeats an end-to-end one, or the reverse. One scenario can cover several acceptance criteria, so you don't need one per item.
- **Don't guard the past.** Don't test that a removed flag, field or behavior stays gone, and don't re-run a fixed bug's old steps to prove it stays fixed. The scenario for the new behavior already fails if the old code comes back.
- **Leave other scenarios alone.** Don't add setup or checks to a scenario about something else just to re-test your change. Extend the scenario whose subject is your change.
- **Assert what people see.** Check output, refusals, the save or `spook verify`. Don't check journal keys, private fields, call counts or the order of internal steps when a visible outcome already shows the result. A refactor that keeps behavior should break no test.
- **Wait for events, not time.** A step waits for the reply, status or line of output it needs, never for a fixed time. Let time pass only when a timeout is what the scenario checks, and then write the check so it fails one way only. A timer never fires early, so check that a timeout happened by waiting well past it, and check that it hasn't happened yet with a timeout far longer than the scenario's waits. A scenario that checks two timers fired waits past the later one.
- **Unit tests only where no scenario can reach.** A parser edge case is a good one. A parser test for an argument that doesn't exist is not.
- **Name it for what the steps prove.** A scenario title says what its `Then` lines check. If they disagree, fix one of them.
