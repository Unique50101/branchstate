# ADR 0001: publish owned generations, do not overwrite source resources

An operation records intent in the metadata database before writing objects or materializing an isolated generation. Hashes are content-addressed and atomically installed. Each branch working generation is assembled and verified before publishing the pointer and completing the journal in one metadata transaction. A killed process can leave objects and a private staging directory, but it does not publish partial working paths. Do not advertise this as a distributed transaction, a host-security boundary, or backup against loss of the project disk.

The root CLI deliberately only knows adapters implemented against owned local paths. An eventual service adapter should run under an identity that cannot write into other branch services, disallow connection strings to non-owned services, verify its own version and record resource-specific consistency and health.
