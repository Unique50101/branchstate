# Synthetic messaging app walkthrough

This example starts with a fictional SQLite conversation and a text attachment. It creates and modifies two independent branches, checks that both the rows and the attachment diverge, restores the original snapshot into a third branch, and verifies that the source did not change.

From the repository root:

```sh
npm --prefix packages/dashboard run build
cargo build --locked
python3 examples/messaging-branches/run.py target/debug/branchstate
```

Every resource is synthetic. The script uses a fresh temporary directory and removes only that directory when it exits. No account, real messages, running backend, cloud storage, or native service is required. The SQLite comparison checks changes by primary key without outputting the message text.
