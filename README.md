# TikTools JS Runtime

QuickJS for JavaScript plugins and bounded automation scripts. Extracted from TikTools-app (d24aaff37) and tiktools-plugin-runtime (7347b0e). Rust consumers use the client and the serializable v1 protocol. The engine and the Node-API shim build only in this repository.

The host owns admission, event validation, public event projection, cancellation and all effect grants. Plugins keep one VM on their worker thread. Scripts start with a fresh VM. The FFI transport shares the address space with the caller and offers no process isolation.

Build with Rust 1.100.1 and a C compiler. On Windows use an MSVC developer shell. On Linux run:

```sh
cargo build --locked -p tiktools-js-ffi
JS_TEST_LIBRARY="$PWD/target/debug/libtiktools_js.so" cargo test --workspace --locked
```

The ABI exports a version function and a synchronous dispatch entry point. JSON frames have a 40 MiB transport ceiling. Both sides own their allocations, borrow input only for a call and copy the result through a synchronous sink. Host notifications use an opaque generation ID and a process-lifetime callback. Wake notifications can originate on native worker threads. The owner thread processes calls, pumps and teardown. A future IPC backend implements JsRuntime with the same messages.
