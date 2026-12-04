# 0001. Record architecture decisions

- Status: accepted
- Date: 2026-12-05

## Context
PureOrange is built incrementally by humans and agents across many sessions. Decisions get lost and are then re-litigated.

## Decision
Record each significant decision as a short ADR in `docs/adr/NNNN-title.md` with these sections: Context, Decision, Consequences, Evidence. ADRs are immutable once accepted. To change one, write a new ADR that supersedes it.

## Consequences
Small overhead per decision, plus a searchable history of why things are the way they are.
