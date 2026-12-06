# Architecture and ownership

Follow one durable fact, policy, public type or lifecycle from creation through every writer, reader and release point. Identify the contract owner, who can create invalid states and where those states are rejected. For a migration or deletion, include stored older representations, public consumers, registrations and the replacement path.

- Trace imports through re-exports and initialization. Report a cycle with its complete path and the rule or initialization guarantee it breaks. Shared dependencies alone establish no cycle.
- Change one supported decision on paper. With independent authorities, trace the writer that can leave a reader seeing the previous rule. For a projection, trace every invalidation and rebuild, and who may write it. A read-only view refreshed from its owner on all relevant changes can clear the claim.
- Follow two instances or consecutive tests. Identify any mutable reference that survives disposal, its owner and which later instance can observe it. Check the isolation and release of intentionally shared services. An immutable shared definition can be sound.
- For a proposed API, flag or abstraction, name a real consumer and trace the closest existing capability. Compare authority, lifetime and postconditions. If the existing entry suffices, show the extra decision callers would maintain. A different required guarantee can justify the additional entry.

Base a design finding on an actual edge, reachable inconsistency or coordinated change. File placement and similar interface shapes are leads to inspect.
