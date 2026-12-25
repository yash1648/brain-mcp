# Memory Lifecycle — `brain-mcp` Phase 5

## Candidate States

`Captured -> PendingVerification -> Verified -> Approved -> Promoted` (idempotent), with `Rejected`, `Duplicate`, `Conflict`, `Expired`, and `Archived` states enforced by `CandidateStatus::can_transition_to`.

## Freshness Policies

- `ProjectDecision`, `UserPreference`, `Incident`: remain `Fresh` (preserved as durable/historical evidence until explicitly superseded).
- `EnvironmentFact`, `ToolCapability`: transition to `NeedsVerification` after 30 days.
- `TemporaryObservation`: transitions to `Stale` after 7 days.
- Other categories: `Stale` after 90 days.
