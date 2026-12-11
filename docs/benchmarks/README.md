# Reproducible benchmark evidence

The [December 8 Linux run](2026-12-08-linux-a06dd52.json) measured the optimized CLI at commit [`a06dd52`](https://github.com/uniqueopensource/branchstate/commit/a06dd52d7a90426e15fe79b9486c8407dc1a0349). This is a synthetic development fixture: 32 files totaling 4 MiB, 10,000 SQLite rows, 12 rounds, and warm caches. Times include starting a fresh CLI process for each operation.

| Operation | Median | Range |
|---|---:|---:|
| Create a snapshot | 29.490 ms | 24.901–31.192 ms |
| Create a branch from a snapshot | 18.568 ms | 16.299–61.946 ms |
| Restore a snapshot to a new branch | 18.388 ms | 16.380–129.642 ms |

The object store held 4,238,646 bytes against 58,519,566 referenced logical bytes, **92.76% fewer bytes**. The fixture changes one small file between captures and leaves most content identical, making it particularly favorable for deduplication. This measurement excludes working branch copies and metadata. There is no latency, storage, or scale guarantee for other datasets. The [earlier eight-round measurement](../benchmark-linux.json) used a different run and is not a controlled before/after comparison.

Reproduce the method from the corresponding source checkout on Linux:

```sh
cargo build --release --locked
python3 scripts/benchmark.py target/release/branchstate --rounds 12
```

The benchmark exercises local files and SQLite. The corresponding [three-platform build](https://github.com/uniqueopensource/branchstate/actions/runs/48058265965), [native-service fixture](https://github.com/uniqueopensource/branchstate/actions/runs/48058266219), and [container isolation fixture](https://github.com/uniqueopensource/branchstate/actions/runs/48058266224) are acceptance tests, not timing benchmarks.
