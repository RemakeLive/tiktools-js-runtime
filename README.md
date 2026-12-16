# TikTools JS Runtime

QuickJS for JavaScript plugins and bounded automation scripts. Extracted from TikTools-app (d24aaff37) and tiktools-plugin-runtime (7347b0e). Rust consumers use the client and the serializable v1 protocol. The engine and the Node-API shim build only in this repository.

The host owns admission, event validation, public event projection, cancellation and all effect grants. Plugins keep one VM on their worker thread. Scripts start with a fresh VM. The FFI transport shares the address space with the caller and offers no process isolation.

Build with Rust 1.100.1 and a C compiler. On Windows use an MSVC developer shell. On Linux run:

```sh
cargo build --locked -p tiktools-js-ffi
JS_TEST_LIBRARY="$PWD/target/debug/libtiktools_js.so" cargo test --workspace --locked
```

The ABI exports a version function and a synchronous dispatch entry point. JSON frames have a 40 MiB transport ceiling. Both sides own their allocations, borrow input only for a call and copy the result through a synchronous sink. Host notifications use an opaque generation ID and a process-lifetime callback. Wake notifications can originate on native worker threads. The owner thread processes calls, pumps and teardown. A future IPC backend implements JsRuntime with the same messages.

## Consuming a prebuilt release

Enable the client feature `embedded`. The signed `crates/js-client/runtimes.lock` identifies the binary for each supported target. Its verification key is pinned in the same reviewed Git revision. Cargo checks the signature, downloads a missing asset using HTTPS and verifies the SHA-256 before embedding. A verified cache hit requires no network connection. Set `TIKTOOLS_JS_CACHE_DIR` to override the cache under Cargo home. For offline builds, provision the hash-named blob and set `CARGO_NET_OFFLINE=true`. Runtime startup never downloads code.

Use `JsClient::new(host)` for the signed image. Each plugin keeps its client on one thread through Create, Call, Pump and Destroy. Cancellation of a delegated script uses the synchronous Cancelled notification. The client drops late notifications after the owning instance exits. No JS value, Rust allocation or host pointer is stored by a plugin. Rust callers can inject another transport globally using `JsClient::install_backend` before startup or per instance using `JsClient::with_backend`.

## Release procedure

1. Build from one reviewed commit using the Runtime workflow and the separate Android ARM64 workflow. Check the architecture, engine tests, ABI roundtrip and native addon integration for each supported desktop target. Android cross-compilation additionally requires a Termux device test before claiming runtime compatibility.
2. Download the successful artifacts into a new directory with one folder per Rust target. Keep signing credentials outside the checkout. From a fresh output directory run `node /path/to/scripts/sign.mjs /private/key.pem /path/to/artifacts vX.Y.Z` with the maintainer Ed25519 key. Check runtime.pub against the existing trust anchor. Rotate it only after an independent review.
3. Publish the target-prefixed libraries, lock and signature in GitHub Releases against the exact build revision. Copy the reviewed lock and signature into the client. Verify the consumer with `cargo test --locked -p tiktools-js-client --features embedded --test embedded` from an empty cache and offline. Pin the same client commit in both downstream repositories.

Monitor each release run with `node scripts/watch.mjs RUN_ID` and an authenticated GitHub CLI. The monitor waits up to 15 minutes including queue time, limits each API call to 15 seconds and retries a failed read twice. Exit 124 leaves the remote run intact. Inspect the job logs before retrying any failed job. Only a successful run returns zero.
