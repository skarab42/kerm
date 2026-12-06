# Performance and resources

Name the operation, realistic workload and independent variable (items, concurrent consumers, retries or duration). Count work along the full path. Follow batching, deduplication, pagination, cache state, shared serialization and hard bounds before attributing growth.

- Count both remote operations and local elements scanned, allocated or copied across all iterations. Copying a growing accumulator repeatedly may be superlinear even during one nominal pass. A fixed-size setup lookup and per-item remote reads have different growth.
- Follow each subscription, retained reference, connection or queued item to its release after success, failure, repeated entry and disposal. A reference retained by a longer-lived owner across complete cycles establishes retention. Check queue capacity, service rate, overflow behavior and which arrivals are bounded.
- Trace synchronous CPU work and I/O on the shared thread. Name the other task that loses progress. An async declaration may still perform all local work before yielding. A bounded input or an off-thread implementation can refute the scheduling claim.
- For timing, define the metric and compare representative input distributions, concurrency, runtime configuration, machine load and matching cold or warm cache states. Separate CPU execution from I/O wait. Read self time and inclusive time separately. A costly descendant can account for a wrapper's inclusive time. Repetition at the wrapper may establish a distinct call-count cost.

State structural results as counts or bounds. A numeric latency, CPU or memory impact needs representative measurement. When measurement is unavailable, record which workload and observation would resolve it.
