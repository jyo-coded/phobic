# Unnamed local coding agent (working folder)

Private, early-stage project. There is no product name yet and no public repository.

**What it will be:** a desktop app and CLI coding agent for local open-weight models, with:

- **Hardware-aware onboarding:** asks what you'll use it for, scans the hardware with consent, and recommends and installs a model that runs well.
- **Behavior profiles:** builds a model-specific refusal-removal profile on the user's own machine.
- **A per-task toggle:** switches between the original model and the profile instantly, without reloading the model.
- **A protection layer:** watches and enforces what the agent does on the machine and the network, in every mode.

## Status

Phase 0 (foundations). Start with:

- [docs/assessment.md](docs/assessment.md): feasibility, closest existing work and risks.
- [docs/plan.md](docs/plan.md): phases, gates and next step.
- [docs/architecture.md](docs/architecture.md): target design and the honest list of visibility gaps.
- [docs/decisions.md](docs/decisions.md): decision log.
- [docs/licensing.md](docs/licensing.md): third-party register.
- [docs/benchmarks.md](docs/benchmarks.md): measurement protocol and results.
- [docs/old-attempt-review.md](docs/old-attempt-review.md): what the earlier attempt left behind.
- `reports/` and `research_notes/`: the sourced research behind the decisions.

## Ground rules

- Work happens only in this folder. `C:\JyoBuilds\Coding Agent` is read-only.
- Nothing is named or published until the owner decides.
- Every speed or quality claim needs a measured row in `docs/benchmarks.md`.
