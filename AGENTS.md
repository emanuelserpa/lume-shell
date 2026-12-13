# Lume Shell development

Keep changes within the request, preserve existing behavior and unrelated work,
and prefer existing services, components and backend interfaces over parallel
implementations.

## Find the relevant context

Find the task row in [the current-state map](docs/current-state.md) (use `rg` or
that section's line range), then read only its guide and applicable contracts.
Consult the [stability contract](docs/stability-contract.md) for behaviors the
change can affect; it is not required background for unrelated tasks.
Use [the component index](docs/component-index.md) before creating shared UI or
command behavior. Plans are optional context for work they cover; explicit user
requests define scope. `CLAUDE.md` points to these same instructions.

## Boundaries and safety

- Prefer native toolkit widgets, `Visuals`/`Theme` tokens, and the smallest
  working diff. Do not add custom UI wrappers, manual layout math, fallback
  derivation layers, or new modules/abstractions for fewer than three real
  uses; iterate visually before expanding scope.
- QML owns presentation and interaction; services coordinate shared state;
  scripts and `system/lumeshell-session` own system operations and persistence.
  Keep compositor commands in `scripts/compositor-dispatch.sh`.
- Preserve public contracts. Keep protected Wi-Fi secrets out of argv; pass
  them to `nmcli --ask` through stdin. Bound subprocesses, avoid forced polling
  or scans, and use XDG paths.
- Check `git status` and relevant diffs first. Preserve other work; stage only
  task files and review the staged diff.
- Add isolated regression tests for changed behavior and interfaces. Keep tests
  independent of live desktop state. Update the owning guide when its contract
  changes; keep the map as navigation rather than duplicating detail.

## Validation and delivery

Use the matching `scripts/validate.sh --scope <name>` while iterating. Full
offline validation remains required before integration and release; a scoped
run does not replace it. Report runtime or visual checks that were not done.
Keep delivery notes concise. Small changes do not need a plan.
